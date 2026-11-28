//! Database-backed KF18 cross-host serving activation qualification.
//!
//! Run after applying the KF05, KF17, KF18 and KF19 migrations:
//! `DATABASE_URL=... cargo test -p adapters --features postgres --test kf18_distributed_serving_tests -- --ignored`
//! `MYSQL_URL=... cargo test -p adapters --features mysql --test kf18_distributed_serving_tests -- --ignored`
//!
//! These tests exercise independent transactions against the real database.
//! They are ignored by default because they require migrated databases and the
//! platform service credentials/roles used by the runtime adapters.

use keel_contracts::{
    RuntimeActivationAuthority, RuntimeActivationIntent, RuntimeFleetMemberStatus,
    RuntimeFleetMembershipTransition, RuntimeGenerationRef, RuntimeServingAdmissionAuthority,
    RuntimeServingAdmissionLease, RuntimeServingFleetAuthority, RuntimeServingNodeIdentity,
    RuntimeServingNodeLedger, RuntimeServingNodeRecord, RuntimeServingNodeStatus,
    RuntimeServingNodeTransition, KF19_SERVING_PROTOCOL_VERSION,
};
use uuid::Uuid;

fn generation(number: u64, byte: char) -> RuntimeGenerationRef {
    RuntimeGenerationRef {
        generation: number,
        sha256: byte.to_string().repeat(64),
    }
}

async fn make_ready_node(
    ledger: &dyn RuntimeServingNodeLedger,
    identity: RuntimeServingNodeIdentity,
) -> RuntimeServingNodeRecord {
    let mut current: Option<RuntimeServingNodeRecord> = None;
    for (status, snapshot, executable, verification, readiness) in [
        (RuntimeServingNodeStatus::Observed, None, None, None, None),
        (RuntimeServingNodeStatus::Fetching, None, None, None, None),
        (
            RuntimeServingNodeStatus::Verified,
            None,
            Some("b".repeat(64)),
            Some("c".repeat(64)),
            None,
        ),
        (
            RuntimeServingNodeStatus::Materialized,
            Some("d".repeat(64)),
            Some("b".repeat(64)),
            Some("c".repeat(64)),
            None,
        ),
        (RuntimeServingNodeStatus::Published, None, None, None, None),
        (RuntimeServingNodeStatus::Probing, None, None, None, None),
        (
            RuntimeServingNodeStatus::Ready,
            None,
            None,
            None,
            Some("e".repeat(64)),
        ),
    ] {
        let transition = RuntimeServingNodeTransition {
            identity: identity.clone(),
            operation_id: Uuid::new_v4(),
            expected_state_sequence: current.as_ref().map(|record| record.state_sequence),
            next_status: status,
            runtime_snapshot_sha256: snapshot,
            executable_bundle_sha256: executable,
            verification_report_sha256: verification,
            readiness_report_sha256: readiness,
            failure_code: None,
        };
        current = Some(
            ledger
                .transition(transition)
                .await
                .expect("node state transition must commit"),
        );
    }
    current.expect("ready record must exist")
}

async fn enroll_fleet_member(
    fleet: &dyn RuntimeServingFleetAuthority,
    authority_key: &str,
    node_id: &str,
    incarnation: Uuid,
) -> u64 {
    let expected = fleet
        .transition(RuntimeFleetMembershipTransition {
            authority_key: authority_key.to_owned(),
            node_id: node_id.to_owned(),
            operation_id: Uuid::new_v4(),
            expected_membership_epoch: None,
            next_status: RuntimeFleetMemberStatus::Expected,
            node_incarnation_id: None,
            protocol_version: 0,
            capabilities_sha256: None,
            failure_code: None,
        })
        .await
        .expect("declare expected fleet member");
    let enrolled = fleet
        .transition(RuntimeFleetMembershipTransition {
            authority_key: authority_key.to_owned(),
            node_id: node_id.to_owned(),
            operation_id: Uuid::new_v4(),
            expected_membership_epoch: Some(expected.membership_epoch),
            next_status: RuntimeFleetMemberStatus::Enrolled,
            node_incarnation_id: Some(incarnation),
            protocol_version: KF19_SERVING_PROTOCOL_VERSION,
            capabilities_sha256: Some("f".repeat(64)),
            failure_code: None,
        })
        .await
        .expect("enroll exact process incarnation");
    enrolled.membership_epoch
}

async fn mark_fleet_serving(
    fleet: &dyn RuntimeServingFleetAuthority,
    authority_key: &str,
    node_id: &str,
    incarnation: Uuid,
    expected_epoch: u64,
) {
    fleet
        .transition(RuntimeFleetMembershipTransition {
            authority_key: authority_key.to_owned(),
            node_id: node_id.to_owned(),
            operation_id: Uuid::new_v4(),
            expected_membership_epoch: Some(expected_epoch),
            next_status: RuntimeFleetMemberStatus::Serving,
            node_incarnation_id: Some(incarnation),
            protocol_version: KF19_SERVING_PROTOCOL_VERSION,
            capabilities_sha256: Some("f".repeat(64)),
            failure_code: None,
        })
        .await
        .expect("mark KF19 member serving only after durable KF18 lease");
}

#[cfg(feature = "postgres")]
mod postgres_tests {
    use super::*;
    use adapters::coordination::{CoordinationScope, FencingTokenAuthority};
    use adapters::database::postgres::{
        PgFencingAuthority, PgPoolOptions, PgRuntimeActivationAuthority,
        PgRuntimeServingAdmissionAuthority, PgRuntimeServingFleetAuthority,
        PgRuntimeServingNodeLedger,
    };
    use std::time::Duration;

    async fn token(
        fencing: &PgFencingAuthority,
        authority_key: &str,
    ) -> adapters::coordination::FencingToken {
        let lock = PgRuntimeActivationAuthority::fencing_lock_id(authority_key).unwrap();
        fencing
            .allocate(&CoordinationScope::Platform, &lock, Duration::from_secs(30))
            .await
            .unwrap()
            .expect("unique test authority must not have another leader")
    }

    #[tokio::test]
    #[ignore = "requires migrated PostgreSQL and kelson_platform role"]
    async fn postgres_commit_waits_for_exact_incumbent_node_admission_lease() {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required");
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        let fencing = PgFencingAuthority::new(pool.clone());
        let authority = PgRuntimeActivationAuthority::new(pool.clone());
        let nodes = PgRuntimeServingNodeLedger::new(pool.clone());
        let admission = PgRuntimeServingAdmissionAuthority::new(pool.clone());
        let fleet = PgRuntimeServingFleetAuthority::new(pool.clone());
        let authority_key = format!("kf18-pg:{}", Uuid::new_v4());
        let lock = PgRuntimeActivationAuthority::fencing_lock_id(&authority_key).unwrap();

        let first_token = token(&fencing, &authority_key).await;
        let first_activation = Uuid::new_v4();
        let first_generation = generation(1, 'a');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id: first_activation,
                fencing_epoch: first_token.epoch(),
                target: first_generation.clone(),
                expected_active: None,
            })
            .await
            .unwrap();
        let active = authority
            .commit(&authority_key, first_activation, first_token.epoch())
            .await
            .unwrap();
        assert!(fencing
            .release(&CoordinationScope::Platform, &lock, first_token)
            .await
            .unwrap());

        let identity = RuntimeServingNodeIdentity {
            authority_key: authority_key.clone(),
            node_id: "node-a".into(),
            node_incarnation_id: Uuid::new_v4(),
            activation_id: first_activation,
            authority_event_sequence: active.event_sequence,
            fencing_epoch: active.fencing_epoch,
            generation: first_generation.clone(),
        };
        let ready = make_ready_node(&nodes, identity.clone()).await;
        assert_eq!(ready.status, RuntimeServingNodeStatus::Ready);
        let _serving_node = nodes
            .transition(RuntimeServingNodeTransition {
                identity: identity.clone(),
                operation_id: Uuid::new_v4(),
                expected_state_sequence: Some(ready.state_sequence),
                next_status: RuntimeServingNodeStatus::Serving,
                runtime_snapshot_sha256: ready.runtime_snapshot_sha256.clone(),
                executable_bundle_sha256: ready.executable_bundle_sha256.clone(),
                verification_report_sha256: ready.verification_report_sha256.clone(),
                readiness_report_sha256: ready.readiness_report_sha256.clone(),
                failure_code: None,
            })
            .await
            .unwrap();
        let enrolled_epoch = enroll_fleet_member(
            &fleet,
            &authority_key,
            "node-a",
            identity.node_incarnation_id,
        )
        .await;
        let lease = RuntimeServingAdmissionLease {
            identity: identity.clone(),
            lease_id: Uuid::new_v4(),
            ttl_millis: 30_000,
        };
        admission.acquire(lease.clone()).await.unwrap();
        mark_fleet_serving(
            &fleet,
            &authority_key,
            "node-a",
            identity.node_incarnation_id,
            enrolled_epoch,
        )
        .await;
        // Same lease identity retries idempotently and refreshes using DB time.
        admission.acquire(lease.clone()).await.unwrap();

        let mut restarted_identity = identity.clone();
        restarted_identity.node_incarnation_id = Uuid::new_v4();
        let overlapping_incarnation = RuntimeServingNodeTransition {
            identity: restarted_identity,
            operation_id: Uuid::new_v4(),
            expected_state_sequence: Some(ready.state_sequence),
            next_status: RuntimeServingNodeStatus::Observed,
            runtime_snapshot_sha256: None,
            executable_bundle_sha256: None,
            verification_report_sha256: None,
            readiness_report_sha256: None,
            failure_code: None,
        };
        assert!(nodes.transition(overlapping_incarnation).await.is_err(),
            "a restarted process must not take over the stable node id while the prior incarnation lease is live");

        let next_token = token(&fencing, &authority_key).await;
        let next_activation = Uuid::new_v4();
        let next_generation = generation(2, 'b');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id: next_activation,
                fencing_epoch: next_token.epoch(),
                target: next_generation.clone(),
                expected_active: Some(first_generation),
            })
            .await
            .unwrap();
        assert!(
            authority
                .commit(&authority_key, next_activation, next_token.epoch())
                .await
                .is_err(),
            "KF17 must not commit while the incumbent DB admission lease is live"
        );
        assert!(
            admission.renew(lease.clone()).await.is_err(),
            "lease renewal must stop after a new activation intent is prepared"
        );
        assert!(admission
            .release(
                &authority_key,
                "node-a",
                identity.node_incarnation_id,
                lease.lease_id
            )
            .await
            .unwrap());
        let committed = authority
            .commit(&authority_key, next_activation, next_token.epoch())
            .await
            .unwrap();
        assert_eq!(committed.active, Some(next_generation));
        assert!(fencing
            .release(&CoordinationScope::Platform, &lock, next_token)
            .await
            .unwrap());
    }
}

#[cfg(feature = "mysql")]
mod mysql_tests {
    use super::*;
    use adapters::coordination::{CoordinationScope, FencingTokenAuthority};
    use adapters::database::mysql::{
        MySqlFencingAuthority, MySqlPoolOptions, MySqlRuntimeActivationAuthority,
        MySqlRuntimeServingAdmissionAuthority, MySqlRuntimeServingFleetAuthority,
        MySqlRuntimeServingNodeLedger,
    };
    use std::time::Duration;

    async fn token(
        fencing: &MySqlFencingAuthority,
        authority_key: &str,
    ) -> adapters::coordination::FencingToken {
        let lock = MySqlRuntimeActivationAuthority::fencing_lock_id(authority_key).unwrap();
        fencing
            .allocate(&CoordinationScope::Platform, &lock, Duration::from_secs(30))
            .await
            .unwrap()
            .expect("unique test authority must not have another leader")
    }

    #[tokio::test]
    #[ignore = "requires migrated MySQL and platform service credentials"]
    async fn mysql_commit_waits_for_exact_incumbent_node_admission_lease() {
        let url = std::env::var("MYSQL_URL").expect("MYSQL_URL is required");
        let pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        let fencing = MySqlFencingAuthority::new(pool.clone());
        let authority = MySqlRuntimeActivationAuthority::new(pool.clone());
        let nodes = MySqlRuntimeServingNodeLedger::new(pool.clone());
        let admission = MySqlRuntimeServingAdmissionAuthority::new(pool.clone());
        let fleet = MySqlRuntimeServingFleetAuthority::new(pool.clone());
        let authority_key = format!("kf18-mysql:{}", Uuid::new_v4());
        let lock = MySqlRuntimeActivationAuthority::fencing_lock_id(&authority_key).unwrap();

        let first_token = token(&fencing, &authority_key).await;
        let first_activation = Uuid::new_v4();
        let first_generation = generation(1, 'a');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id: first_activation,
                fencing_epoch: first_token.epoch(),
                target: first_generation.clone(),
                expected_active: None,
            })
            .await
            .unwrap();
        let active = authority
            .commit(&authority_key, first_activation, first_token.epoch())
            .await
            .unwrap();
        assert!(fencing
            .release(&CoordinationScope::Platform, &lock, first_token)
            .await
            .unwrap());

        let identity = RuntimeServingNodeIdentity {
            authority_key: authority_key.clone(),
            node_id: "node-a".into(),
            node_incarnation_id: Uuid::new_v4(),
            activation_id: first_activation,
            authority_event_sequence: active.event_sequence,
            fencing_epoch: active.fencing_epoch,
            generation: first_generation.clone(),
        };
        let ready = make_ready_node(&nodes, identity.clone()).await;
        assert_eq!(ready.status, RuntimeServingNodeStatus::Ready);
        let _serving_node = nodes
            .transition(RuntimeServingNodeTransition {
                identity: identity.clone(),
                operation_id: Uuid::new_v4(),
                expected_state_sequence: Some(ready.state_sequence),
                next_status: RuntimeServingNodeStatus::Serving,
                runtime_snapshot_sha256: ready.runtime_snapshot_sha256.clone(),
                executable_bundle_sha256: ready.executable_bundle_sha256.clone(),
                verification_report_sha256: ready.verification_report_sha256.clone(),
                readiness_report_sha256: ready.readiness_report_sha256.clone(),
                failure_code: None,
            })
            .await
            .unwrap();
        let enrolled_epoch = enroll_fleet_member(
            &fleet,
            &authority_key,
            "node-a",
            identity.node_incarnation_id,
        )
        .await;
        let lease = RuntimeServingAdmissionLease {
            identity: identity.clone(),
            lease_id: Uuid::new_v4(),
            ttl_millis: 30_000,
        };
        admission.acquire(lease.clone()).await.unwrap();
        mark_fleet_serving(
            &fleet,
            &authority_key,
            "node-a",
            identity.node_incarnation_id,
            enrolled_epoch,
        )
        .await;
        admission.acquire(lease.clone()).await.unwrap();

        let mut restarted_identity = identity.clone();
        restarted_identity.node_incarnation_id = Uuid::new_v4();
        let overlapping_incarnation = RuntimeServingNodeTransition {
            identity: restarted_identity,
            operation_id: Uuid::new_v4(),
            expected_state_sequence: Some(ready.state_sequence),
            next_status: RuntimeServingNodeStatus::Observed,
            runtime_snapshot_sha256: None,
            executable_bundle_sha256: None,
            verification_report_sha256: None,
            readiness_report_sha256: None,
            failure_code: None,
        };
        assert!(nodes.transition(overlapping_incarnation).await.is_err(),
            "a restarted process must not take over the stable node id while the prior incarnation lease is live");

        let next_token = token(&fencing, &authority_key).await;
        let next_activation = Uuid::new_v4();
        let next_generation = generation(2, 'b');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id: next_activation,
                fencing_epoch: next_token.epoch(),
                target: next_generation.clone(),
                expected_active: Some(first_generation),
            })
            .await
            .unwrap();
        assert!(
            authority
                .commit(&authority_key, next_activation, next_token.epoch())
                .await
                .is_err(),
            "KF17 must not commit while the incumbent DB admission lease is live"
        );
        assert!(
            admission.renew(lease.clone()).await.is_err(),
            "lease renewal must stop after a new activation intent is prepared"
        );
        assert!(admission
            .release(
                &authority_key,
                "node-a",
                identity.node_incarnation_id,
                lease.lease_id
            )
            .await
            .unwrap());
        let committed = authority
            .commit(&authority_key, next_activation, next_token.epoch())
            .await
            .unwrap();
        assert_eq!(committed.active, Some(next_generation));
        assert!(fencing
            .release(&CoordinationScope::Platform, &lock, next_token)
            .await
            .unwrap());
    }
}
