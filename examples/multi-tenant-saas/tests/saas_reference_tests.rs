//! Multi-Tenant SaaS Reference Application Tests (P7.3).
//!
//! Verifies:
//! - Multi-tenant isolation and RLS boundaries (SDK-003).
//! - Role-based authorization and state machine transitions (Scheduled -> Confirmed -> Completed).
//! - Pennant feature flag overrides per clinic.
//! - Realtime WebSocket broadcasting of updates (eghil-realtime).
//! - Embedded AI scheduling assistant within tenant boundaries (SDK-008).

use eghil_framework::TenantId;
use multi_tenant_saas::{AiSchedulingAssistant, AppointmentState, ClinicRole, ClinicService};
use time::OffsetDateTime;

#[tokio::test]
async fn test_saas_reference_app_full_workflow() {
    let service = ClinicService::new();

    // 1. Onboard two distinct clinic tenants
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    let doctor_a = service.register_user(
        tenant_a,
        "Dr. Alice Smith",
        "alice@eastside.clinic",
        ClinicRole::Doctor,
    );
    let patient_a =
        service.register_user(tenant_a, "John Doe", "john@gmail.com", ClinicRole::Patient);

    let _doctor_b = service.register_user(
        tenant_b,
        "Dr. Bob Jones",
        "bob@westside.clinic",
        ClinicRole::Doctor,
    );

    // 2. Setup Realtime subscription on Tenant A's channel
    let channel_a = format!("tenant:{tenant_a}:appointments");
    let mut receiver_a = service.realtime.subscribe(&channel_a);

    // 3. Feature Flag Evaluation: initially disabled
    assert!(!service.is_telehealth_enabled(tenant_a));
    assert!(!service.is_telehealth_enabled(tenant_b));

    // Enable feature flag override for Tenant A
    service.enable_telehealth_for_tenant(tenant_a);
    assert!(service.is_telehealth_enabled(tenant_a));
    assert!(
        !service.is_telehealth_enabled(tenant_b),
        "Tenant B must remain disabled"
    );

    // 4. Book Appointment for Tenant A
    let scheduled_time = OffsetDateTime::now_utc() + time::Duration::days(2);
    let appt = service
        .book_appointment(
            tenant_a,
            patient_a.id,
            &patient_a.name,
            doctor_a.id,
            "Cardiology Checkup",
            "Patient reports occasional palpitations",
            scheduled_time,
        )
        .expect("Appointment booking must succeed");

    assert_eq!(appt.state, AppointmentState::Scheduled);
    assert_eq!(appt.tenant_id, tenant_a);
    assert_eq!(service.db.outbox_count(), 1, "Must queue outbox record");

    // Realtime broadcast received
    let event = receiver_a
        .recv()
        .await
        .expect("Must receive realtime event");
    assert_eq!(event.event, "appointment.created");
    assert_eq!(event.payload["state"], "Scheduled");

    // 5. State Machine: Confirm Appointment
    let confirmed_appt = service
        .confirm_appointment(tenant_a, appt.id)
        .expect("Confirming appointment must succeed");
    assert_eq!(confirmed_appt.state, AppointmentState::Confirmed);

    let confirm_event = receiver_a.recv().await.expect("Must receive confirm event");
    assert_eq!(confirm_event.event, "appointment.confirmed");

    // 6. State Machine: Complete Appointment
    let completed_appt = service
        .complete_appointment(tenant_a, appt.id)
        .expect("Completing appointment must succeed");
    assert_eq!(completed_appt.state, AppointmentState::Completed);

    let complete_event = receiver_a
        .recv()
        .await
        .expect("Must receive complete event");
    assert_eq!(complete_event.event, "appointment.completed");

    // 7. Invalid state transition rejection
    let err_reconfirm = service.confirm_appointment(tenant_a, appt.id);
    assert!(
        err_reconfirm.is_err(),
        "Cannot confirm already completed appointment"
    );

    // 8. Multi-Tenant Isolation & Search
    // Tenant B attempts to read Tenant A's appointment -> Denied by RLS
    let err_cross_read = service.db.get_appointment(tenant_b, appt.id);
    assert!(err_cross_read.is_err());
    let err_msg = err_cross_read.unwrap_err().message;
    assert!(err_msg.contains("RLS Violation"));

    // Tenant A searches for "palpitations"
    let search_hits_a = service.db.search(tenant_a, "palpitations");
    assert_eq!(search_hits_a.len(), 1);
    assert_eq!(search_hits_a[0].id, appt.id);

    // Tenant B searches for "palpitations" -> 0 hits (no cross-tenant leakage)
    let search_hits_b = service.db.search(tenant_b, "palpitations");
    assert_eq!(search_hits_b.len(), 0);
}

#[test]
fn test_saas_reference_app_ai_agent_scheduling() {
    let service = ClinicService::new();
    let assistant = AiSchedulingAssistant::new(service.clone());

    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    let doctor_a = service.register_user(
        tenant_a,
        "Dr. Clara Oswald",
        "clara@eastside.clinic",
        ClinicRole::Doctor,
    );
    let patient_a =
        service.register_user(tenant_a, "Amy Pond", "amy@gmail.com", ClinicRole::Patient);

    let doctor_b = service.register_user(
        tenant_b,
        "Dr. Rory Williams",
        "rory@westside.clinic",
        ClinicRole::Doctor,
    );

    // 1. Authorized scheduling within Tenant A succeeds
    let appt = assistant
        .process_scheduling_intent(
            tenant_a,
            &patient_a,
            &doctor_a,
            "General Consultation",
            "Routine checkup scheduled by AI Assistant",
        )
        .expect("AI agent scheduling within tenant must succeed");

    assert_eq!(appt.tenant_id, tenant_a);
    assert_eq!(appt.state, AppointmentState::Scheduled);
    assert_eq!(appt.patient_name, "Amy Pond");

    // 2. Cross-tenant scheduling attempt (Doctor from Tenant B) is blocked by boundary check
    let err_cross = assistant.process_scheduling_intent(
        tenant_a,
        &patient_a,
        &doctor_b,
        "Cross Tenant Exam",
        "Unauthorized scheduling across clinics",
    );

    assert!(err_cross.is_err());
    let err_msg = err_cross.unwrap_err().message;
    assert!(
        err_msg.contains("AI Agent Boundary Violation"),
        "Must block cross-tenant scheduling: {err_msg}"
    );
}

#[tokio::test]
async fn test_p3_cross_presentation_equivalence() {
    let service = ClinicService::new();
    let tenant_id = TenantId::new();

    let doctor = service.register_user(
        tenant_id,
        "Dr. Gregory House",
        "house@princeton.edu",
        ClinicRole::Doctor,
    );
    let patient = service.register_user(
        tenant_id,
        "James Wilson",
        "wilson@princeton.edu",
        ClinicRole::Patient,
    );

    let channel = format!("tenant:{tenant_id}:appointments");
    let mut rx = service.realtime.subscribe(&channel);

    // 1. Presentation Layer 1: MVC (AppointmentController)
    let mvc = multi_tenant_saas::AppointmentController::new(service.clone());
    let mut form = std::collections::HashMap::new();
    form.insert("patient_name".to_string(), patient.name.clone());
    form.insert("doctor_id".to_string(), doctor.id.to_string());
    form.insert("service".to_string(), "Diagnostic Oncology".to_string());
    form.insert("notes".to_string(), "Initial consult".to_string());

    let mvc_html = mvc
        .submit_form(tenant_id, patient.id, form)
        .expect("MVC form submission must succeed");
    assert!(mvc_html.contains("Diagnostic Oncology"));
    assert!(mvc_html.contains("Scheduled"));
    let mvc_event = rx.recv().await.expect("MVC realtime event");
    assert_eq!(mvc_event.event, "appointment.created");

    // 2. Presentation Layer 2: MVVC (AppointmentScheduleViewModel + ActionRegistry)
    let action_registry = multi_tenant_saas::create_appointment_action_registry(service.clone());
    let mut vm_state = serde_json::json!({
        "tenant_id": tenant_id.to_string(),
        "total_appointments": 1,
        "last_booked_service": "Diagnostic Oncology",
        "revision": 1
    });

    let action = multi_tenant_saas::MvvcAction {
        action_id: "act-101".to_string(),
        view_model: "AppointmentScheduleViewModel".to_string(),
        action_name: "book_appointment".to_string(),
        expected_revision: 1,
        payload: serde_json::json!({
            "actor_id": patient.id.to_string(),
            "doctor_id": doctor.id.to_string(),
            "patient_name": patient.name,
            "service": "Nephrology Followup",
            "notes": "Post-treatment review"
        }),
    };

    let mut capabilities = std::collections::BTreeSet::new();
    capabilities.insert("appointment:book".to_string());

    let action_result = action_registry
        .dispatch(&action, 1, &mut vm_state, &capabilities)
        .expect("Authorized MVVC action dispatch must succeed");

    assert_eq!(action_result.previous_revision, 1);
    assert_eq!(action_result.new_revision, 2);
    assert_eq!(vm_state["total_appointments"], 2);
    assert_eq!(vm_state["last_booked_service"], "Nephrology Followup");
    let mvvc_event = rx.recv().await.expect("MVVC realtime event");
    assert_eq!(mvvc_event.event, "appointment.created");

    // 3. Presentation Layer 3: API Endpoint (AppointmentApiEndpoint)
    let api = multi_tenant_saas::AppointmentApiEndpoint::new(service.clone());
    let api_req = multi_tenant_saas::BookAppointmentApiRequest {
        actor_id: Some(patient.id),
        patient_id: Some(patient.id),
        patient_name: Some(patient.name.clone()),
        doctor_id: Some(doctor.id),
        service: Some("Cardiology Consult".to_string()),
        notes: Some("Routine ECG".to_string()),
    };

    let api_resp = api
        .handle_post(tenant_id, api_req)
        .expect("API endpoint handling must succeed");
    assert_eq!(api_resp["status"], "success");
    assert_eq!(api_resp["appointment"]["service"], "Cardiology Consult");
    let api_event = rx.recv().await.expect("API realtime event");
    assert_eq!(api_event.event, "appointment.created");

    // Verify all 3 appointments exist in DB and Outbox
    let appointments = service.db.list_appointments(tenant_id);
    assert_eq!(appointments.len(), 3);
    assert_eq!(service.db.outbox_count(), 3);
}

#[tokio::test]
async fn test_p3_concurrent_revocation_race() {
    let service = std::sync::Arc::new(ClinicService::new());
    let tenant_id = TenantId::new();

    let doctor = service.register_user(
        tenant_id,
        "Dr. Eric Foreman",
        "foreman@princeton.edu",
        ClinicRole::Doctor,
    );
    let patient = service.register_user(
        tenant_id,
        "Robert Chase",
        "chase@princeton.edu",
        ClinicRole::Patient,
    );

    // Initial booking succeeds before revocation
    let initial_cmd = multi_tenant_saas::BookAppointmentCommand {
        tenant_id,
        actor_id: patient.id,
        patient_id: patient.id,
        patient_name: patient.name.clone(),
        doctor_id: doctor.id,
        service: "Initial Checkup".to_string(),
        notes: "Healthy".to_string(),
        scheduled_at: OffsetDateTime::now_utc() + time::Duration::days(1),
    };
    assert!(multi_tenant_saas::BookAppointmentUseCase::execute(&service, initial_cmd).is_ok());

    // Revoke patient membership in tenant
    service.db.revoke_membership(tenant_id, patient.id);
    assert!(service.db.is_revoked(tenant_id, patient.id));

    // Concurrently spawn 20 tasks attempting to book appointments for the revoked patient
    let mut handles = Vec::new();
    for i in 0..20 {
        let svc = service.clone();
        let p_name = patient.name.clone();
        let doc_id = doctor.id;
        let p_id = patient.id;

        handles.push(tokio::spawn(async move {
            let cmd = multi_tenant_saas::BookAppointmentCommand {
                tenant_id,
                actor_id: p_id,
                patient_id: p_id,
                patient_name: p_name,
                doctor_id: doc_id,
                service: format!("Concurrent Service #{i}"),
                notes: "Should fail closed".to_string(),
                scheduled_at: OffsetDateTime::now_utc() + time::Duration::days(1),
            };
            multi_tenant_saas::BookAppointmentUseCase::execute(&svc, cmd)
        }));
    }

    // Every single concurrent request MUST fail closed with AppError::denied
    for handle in handles {
        let res = handle.await.expect("Task must join cleanly");
        assert!(res.is_err(), "Must be rejected after revocation");
        let err = res.unwrap_err();
        assert!(err.message.contains("Membership revoked"));
    }

    // Appointment count remains exactly 1 (the initial one)
    let appts = service.db.list_appointments(tenant_id);
    assert_eq!(appts.len(), 1, "Zero appointments booked after revocation");
}

#[test]
fn test_p3_mvvc_action_security_and_cas() {
    let service = ClinicService::new();
    let tenant_id = TenantId::new();
    let doctor = service.register_user(
        tenant_id,
        "Dr. Allison Cameron",
        "cameron@princeton.edu",
        ClinicRole::Doctor,
    );
    let patient = service.register_user(
        tenant_id,
        "Amber Volakis",
        "amber@princeton.edu",
        ClinicRole::Patient,
    );

    let action_registry = multi_tenant_saas::create_appointment_action_registry(service);
    let mut vm_state = serde_json::json!({
        "tenant_id": tenant_id.to_string(),
        "total_appointments": 0,
        "last_booked_service": "",
        "revision": 5
    });

    // 1. Unregistered Action rejected
    let unregistered_action = multi_tenant_saas::MvvcAction {
        action_id: "act-unreg".to_string(),
        view_model: "AppointmentScheduleViewModel".to_string(),
        action_name: "delete_database".to_string(),
        expected_revision: 5,
        payload: serde_json::json!({}),
    };
    let mut caps = std::collections::BTreeSet::new();
    caps.insert("appointment:book".to_string());
    let err_unreg = action_registry.dispatch(&unregistered_action, 5, &mut vm_state, &caps);
    assert!(err_unreg.is_err());
    assert_eq!(err_unreg.unwrap_err().code, eghil_views::ACTION_UNREGISTERED);

    // 2. Missing Capability rejected
    let book_action = multi_tenant_saas::MvvcAction {
        action_id: "act-auth".to_string(),
        view_model: "AppointmentScheduleViewModel".to_string(),
        action_name: "book_appointment".to_string(),
        expected_revision: 5,
        payload: serde_json::json!({
            "actor_id": patient.id.to_string(),
            "doctor_id": doctor.id.to_string(),
            "patient_name": "Amber",
            "service": "Immunology",
            "notes": ""
        }),
    };
    let empty_caps = std::collections::BTreeSet::new();
    let err_auth = action_registry.dispatch(&book_action, 5, &mut vm_state, &empty_caps);
    assert!(err_auth.is_err());
    assert_eq!(err_auth.unwrap_err().code, eghil_views::ACTION_UNAUTHORIZED);

    // 3. Stale Revision CAS rejected
    let err_cas = action_registry.dispatch(&book_action, 4, &mut vm_state, &caps);
    assert!(err_cas.is_err());
    assert_eq!(err_cas.unwrap_err().code, eghil_views::ACTION_STALE_REVISION);
}

#[test]
fn test_p3_rfc6901_validation_error_pointers() {
    let service = ClinicService::new();
    let tenant_id = TenantId::new();
    let api = multi_tenant_saas::AppointmentApiEndpoint::new(service);

    // Missing actor_id -> pointer /actor_id
    let req1 = multi_tenant_saas::BookAppointmentApiRequest {
        actor_id: None,
        patient_id: None,
        patient_name: Some("Patient".to_string()),
        doctor_id: Some(uuid::Uuid::new_v4()),
        service: Some("Service".to_string()),
        notes: None,
    };
    let err1 = api.handle_post(tenant_id, req1).unwrap_err();
    assert_eq!(err1.details.unwrap()["pointer"], "/actor_id");

    // Missing doctor_id -> pointer /doctor_id
    let req2 = multi_tenant_saas::BookAppointmentApiRequest {
        actor_id: Some(uuid::Uuid::new_v4()),
        patient_id: None,
        patient_name: Some("Patient".to_string()),
        doctor_id: None,
        service: Some("Service".to_string()),
        notes: None,
    };
    let err2 = api.handle_post(tenant_id, req2).unwrap_err();
    assert_eq!(err2.details.unwrap()["pointer"], "/doctor_id");

    // Empty service -> pointer /service
    let req3 = multi_tenant_saas::BookAppointmentApiRequest {
        actor_id: Some(uuid::Uuid::new_v4()),
        patient_id: None,
        patient_name: Some("Patient".to_string()),
        doctor_id: Some(uuid::Uuid::new_v4()),
        service: Some("   ".to_string()),
        notes: None,
    };
    let err3 = api.handle_post(tenant_id, req3).unwrap_err();
    assert_eq!(err3.details.unwrap()["pointer"], "/service");
}

#[tokio::test]
async fn test_p4_vertical_slice_aggregate_uow_outbox_and_inbox() {
    let service = ClinicService::new();
    let tenant_id = TenantId::new();
    let doctor = service.register_user(
        tenant_id,
        "Dr. Evans",
        "evans@clinic.com",
        multi_tenant_saas::ClinicRole::Doctor,
    );
    let patient = service.register_user(
        tenant_id,
        "Grace",
        "grace@test.com",
        multi_tenant_saas::ClinicRole::Patient,
    );

    let scheduled_at = time::OffsetDateTime::now_utc() + time::Duration::days(2);
    let appt = service
        .book_appointment(
            tenant_id,
            patient.id,
            &patient.name,
            doctor.id,
            "Cardiology Consultation",
            "Routine checkup",
            scheduled_at,
        )
        .expect("Booking appointment must succeed");

    // 1. Verify aggregate state persisted
    let fetched = service
        .db
        .get_appointment(tenant_id, appt.id)
        .unwrap()
        .unwrap();
    assert_eq!(fetched.service, "Cardiology Consultation");
    assert_eq!(
        fetched.state,
        multi_tenant_saas::AppointmentState::Scheduled
    );

    // 2. Verify durable transactional outbox record enqueued
    assert_eq!(
        service.db.outbox_count(),
        1,
        "Database outbox record enqueued"
    );

    // 3. Pump outbox with worker-1 under lease fencing
    let now_ms = time::OffsetDateTime::now_utc().unix_timestamp() as u64 * 1000 + 100;
    let processed = service
        .pump_and_dispatch_outbox("relay-worker-1", 10, now_ms)
        .await
        .expect("Outbox pump must succeed");
    assert_eq!(processed, 1, "1 event processed");

    // 4. Verify consumer inbox executed side effect and recorded audit log
    assert_eq!(
        service.db.audit_log_count(),
        1,
        "Audit log must have 1 entry"
    );
    let logs = service.db.audit_logs();
    assert_eq!(logs[0].1, "appointment.booked");
}

#[tokio::test]
async fn test_p4_lease_fencing_stale_worker_fails_closed() {
    let service = ClinicService::new();
    let tenant_id = TenantId::new();
    let doctor = service.register_user(
        tenant_id,
        "Dr. Ray",
        "ray@clinic.com",
        multi_tenant_saas::ClinicRole::Doctor,
    );
    let patient = service.register_user(
        tenant_id,
        "Marcus",
        "marcus@test.com",
        multi_tenant_saas::ClinicRole::Patient,
    );

    let scheduled_at = time::OffsetDateTime::now_utc() + time::Duration::days(1);
    service
        .book_appointment(
            tenant_id,
            patient.id,
            &patient.name,
            doctor.id,
            "Neurology",
            "",
            scheduled_at,
        )
        .unwrap();

    let now_ms = time::OffsetDateTime::now_utc().unix_timestamp() as u64 * 1000 + 100;

    // Worker A claims batch with 5,000ms lease
    let batch_a = service
        .db
        .outbox_store
        .claim_batch("worker-A", 5_000, 10, None, now_ms)
        .unwrap();
    assert_eq!(batch_a.len(), 1);
    let record_id = batch_a[0].id;
    let token_a = batch_a[0].lease_token.unwrap();

    // Advance time past lease expiry (+6,000ms)
    let expired_ms = now_ms + 6_000;

    // Worker B claims the expired lease, acquiring a new token
    let batch_b = service
        .db
        .outbox_store
        .claim_batch("worker-B", 5_000, 10, None, expired_ms)
        .unwrap();
    assert_eq!(batch_b.len(), 1);
    let token_b = batch_b[0].lease_token.unwrap();
    assert_ne!(token_a, token_b, "Monotonic lease token must advance");

    // Stale Worker A attempts to mark published with old token -> Fails closed
    let stale_res = service
        .db
        .outbox_store
        .mark_published_fenced(record_id, "worker-A", token_a, expired_ms);
    assert!(
        stale_res.is_err(),
        "Stale worker completion must fail closed"
    );

    // Active Worker B marks published with valid token -> Succeeds
    let valid_res = service
        .db
        .outbox_store
        .mark_published_fenced(record_id, "worker-B", token_b, expired_ms);
    assert!(valid_res.is_ok(), "Active leased worker must succeed");
}

#[tokio::test]
async fn test_p4_consumer_inbox_deduplication_and_safe_replay() {
    let service = ClinicService::new();
    let event_id = uuid::Uuid::new_v4();

    // First delivery: executed and committed
    let outcome1 = service
        .db
        .inbox
        .execute_idempotent("billing_consumer", event_id, || async {
            service
                .db
                .record_audit_log(event_id, "invoice.generated", "amount: $150");
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(
        outcome1,
        platform_services::events::ConsumerOutcome::Processed
    );
    assert_eq!(service.db.audit_log_count(), 1);

    // Replay / redelivery of the same event: skipped safely without duplicating side effect
    let outcome2 = service
        .db
        .inbox
        .execute_idempotent("billing_consumer", event_id, || async {
            service
                .db
                .record_audit_log(event_id, "invoice.generated", "amount: $150");
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(
        outcome2,
        platform_services::events::ConsumerOutcome::SkippedDuplicate
    );
    assert_eq!(
        service.db.audit_log_count(),
        1,
        "Side effect must not be duplicated"
    );

    // External provider idempotency token derivation
    let ext_token =
        platform_services::events::ConsumerInbox::external_idempotency_token("stripe", event_id);
    assert_eq!(ext_token, format!("ext:stripe:{event_id}"));
}

#[tokio::test]
async fn test_p5_no_rebuild_runtime_evolution_and_request_pinning() {
    let service = ClinicService::new();
    let tenant = TenantId::new();

    let doctor = service.register_user(
        tenant,
        "Dr. Evolution",
        "doctor@clinic.org",
        ClinicRole::Doctor,
    );
    let patient = service.register_user(
        tenant,
        "Jane Patient",
        "jane@clinic.org",
        ClinicRole::Patient,
    );

    // Initial generation is sequence 1
    assert_eq!(service.generation_registry.current_sequence(), 1);

    // 1. Book an appointment under G1
    let appt1 = service
        .book_appointment(
            tenant,
            patient.id,
            &patient.name,
            doctor.id,
            "General Consultation",
            "Routine checkup",
            OffsetDateTime::now_utc(),
        )
        .expect("Appointment booking under G1 must succeed");
    assert_eq!(
        appt1.generation_seq, 1,
        "Appointment booked under G1 must be pinned to generation 1"
    );

    // 2. Simulate an in-flight long-running request holding a lease on G1
    let in_flight_lease = service.generation_registry.acquire_lease();
    assert_eq!(in_flight_lease.sequence(), 1);

    // 3. Evolve runtime without rebuild by adding a D0 dynamic route manifest
    let telehealth_route = kernel::lifecycle::DynamicResourceEnvelope::new(
        "telehealth_consultation_route",
        kernel::lifecycle::DynamicResourceKind::RouteManifest,
        kernel::lifecycle::TrustTier::D0TypedData,
        kernel::lifecycle::ResourceScope::Platform,
        kernel::version::SemVer::new(1, 1, 0),
        1,
        kernel::digest::ContentDigest::of_bytes(b"route:appointments:telehealth"),
        kernel::identity::ActorId::new(),
    )
    .with_dependency(kernel::lifecycle::ResourceDependency {
        name: "clinic_config".to_string(),
        kind: kernel::lifecycle::DynamicResourceKind::Configuration,
        version_req: ">=1.0.0".to_string(),
        required: true,
    });

    let plan = service
        .evolve_runtime(telehealth_route)
        .expect("Runtime evolution without rebuild must succeed");

    // Assert Delta plan properties
    assert!(
        plan.is_zero_rebuild,
        "D0 Route Manifest must be classified as zero-rebuild"
    );
    assert!(plan
        .diff
        .added
        .contains(&"telehealth_consultation_route".to_string()));
    assert!(plan
        .invalidated
        .contains(&"telehealth_consultation_route".to_string()));
    assert!(plan.reusable.contains("clinic_config"));

    // Active generation has seamlessly moved to sequence 2
    assert_eq!(service.generation_registry.current_sequence(), 2);

    // 4. In-flight request continues strictly against G1 (zero mixed execution)
    assert_eq!(
        in_flight_lease.sequence(),
        1,
        "In-flight request lease must remain pinned to generation 1"
    );

    // 5. New incoming request is pinned to G2
    let appt2 = service
        .book_appointment(
            tenant,
            patient.id,
            &patient.name,
            doctor.id,
            "Telehealth Consultation",
            "Virtual video consultation",
            OffsetDateTime::now_utc(),
        )
        .expect("Appointment booking under G2 must succeed");
    assert_eq!(
        appt2.generation_seq, 2,
        "New appointment booking must be pinned to generation 2"
    );

    // 6. Verify Draining Lifecycle: G1 is retained while lease is active
    let draining = service.generation_registry.draining();
    assert_eq!(
        draining,
        vec![1],
        "G1 must be retained in draining state while lease is held"
    );
    let early_pruned = service.generation_registry.prune_drained();
    assert_eq!(
        early_pruned, 0,
        "No generations should be pruned while lease is active"
    );

    // Drop in-flight lease
    drop(in_flight_lease);

    // Now G1 is drained and can be safely pruned
    let pruned = service.generation_registry.prune_drained();
    assert_eq!(pruned, 1, "Drained generation 1 must be pruned");
    assert!(
        service.generation_registry.draining().is_empty(),
        "No generations should be draining after pruning"
    );

    // 7. Verify Monotonicity Fencing & Anti-Regression:
    // Stale generation candidate (sequence <= active) must be rejected
    let stale_gen = runtime::generation::Generation::new(2, "stale-candidate");
    let stale_res = service.generation_registry.promote_generation(stale_gen);
    assert!(
        stale_res.is_err(),
        "Promoting stale generation sequence <= 2 must fail"
    );
    let err_msg = stale_res.unwrap_err().to_string();
    assert!(
        err_msg.contains("ERR_STALE_GENERATION"),
        "Error message must indicate stale generation rejection: {err_msg}"
    );
}
