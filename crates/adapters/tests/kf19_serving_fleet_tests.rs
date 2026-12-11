//! Database-backed KF19 fleet membership, bridge retirement and cutover qualification.
//!
//! Run after KF05/KF17/KF18/KF19 migrations:
//!   DATABASE_URL=... cargo test -p adapters --features postgres --test kf19_serving_fleet_tests -- --ignored
//!   MYSQL_URL=... cargo test -p adapters --features mysql --test kf19_serving_fleet_tests -- --ignored
//!
//! These tests intentionally require isolated migrated databases and are ignored
//! by default. They prove database transaction behavior only on the selected DB.

use eghil_contracts::{
    fleet_inventory_sha256, RuntimeActivationAuthority, RuntimeActivationIntent,
    RuntimeFleetMemberRecord, RuntimeFleetMemberStatus, RuntimeFleetMembershipTransition,
    RuntimeGenerationRef, RuntimeServingAdmissionAuthority, RuntimeServingAdmissionLease,
    RuntimeServingFleetAuthority, RuntimeServingNodeIdentity, RuntimeServingNodeLedger,
    RuntimeServingNodeRecord, RuntimeServingNodeStatus, RuntimeServingNodeTransition,
    KF19_SERVING_PROTOCOL_VERSION,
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
        current = Some(
            ledger
                .transition(RuntimeServingNodeTransition {
                    identity: identity.clone(),
                    operation_id: Uuid::new_v4(),
                    expected_state_sequence: current.as_ref().map(|r| r.state_sequence),
                    next_status: status,
                    runtime_snapshot_sha256: snapshot,
                    executable_bundle_sha256: executable,
                    verification_report_sha256: verification,
                    readiness_report_sha256: readiness,
                    failure_code: None,
                })
                .await
                .unwrap(),
        );
    }
    current.unwrap()
}

fn member_transition(
    authority: &str,
    node: &str,
    epoch: Option<u64>,
    status: RuntimeFleetMemberStatus,
    incarnation: Option<Uuid>,
) -> RuntimeFleetMembershipTransition {
    let enrolled = matches!(
        status,
        RuntimeFleetMemberStatus::Enrolled
            | RuntimeFleetMemberStatus::Serving
            | RuntimeFleetMemberStatus::Draining
            | RuntimeFleetMemberStatus::Drained
    );
    RuntimeFleetMembershipTransition {
        authority_key: authority.into(),
        node_id: node.into(),
        operation_id: Uuid::new_v4(),
        expected_membership_epoch: epoch,
        next_status: status,
        node_incarnation_id: incarnation,
        protocol_version: if enrolled
            || matches!(
                status,
                RuntimeFleetMemberStatus::Draining | RuntimeFleetMemberStatus::Drained
            ) {
            KF19_SERVING_PROTOCOL_VERSION
        } else {
            0
        },
        capabilities_sha256: if enrolled
            || matches!(
                status,
                RuntimeFleetMemberStatus::Draining | RuntimeFleetMemberStatus::Drained
            ) {
            Some("f".repeat(64))
        } else {
            None
        },
        failure_code: None,
    }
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
    async fn token(f: &PgFencingAuthority, a: &str) -> adapters::coordination::FencingToken {
        let lock = PgRuntimeActivationAuthority::fencing_lock_id(a).unwrap();
        f.allocate(&CoordinationScope::Platform, &lock, Duration::from_secs(30))
            .await
            .unwrap()
            .expect("test authority fencing lease")
    }

    #[tokio::test]
    #[ignore = "requires migrated PostgreSQL, isolated authority and eghil_platform role"]
    async fn postgres_kf19_inventory_seal_drain_and_commit_barrier() {
        let url = std::env::var("DATABASE_URL").unwrap();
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
        let key = format!("kf19-pg:{}", Uuid::new_v4());
        let lock = PgRuntimeActivationAuthority::fencing_lock_id(&key).unwrap();
        let t = token(&fencing, &key).await;
        let activation = Uuid::new_v4();
        let gen = generation(1, 'a');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: key.clone(),
                activation_id: activation,
                fencing_epoch: t.epoch(),
                target: gen.clone(),
                expected_active: None,
            })
            .await
            .unwrap();
        let active = authority.commit(&key, activation, t.epoch()).await.unwrap();
        fencing
            .release(&CoordinationScope::Platform, &lock, t)
            .await
            .unwrap();
        let incarnation = Uuid::new_v4();
        let node = "edge-01";
        let identity = RuntimeServingNodeIdentity {
            authority_key: key.clone(),
            node_id: node.into(),
            node_incarnation_id: incarnation,
            activation_id: activation,
            authority_event_sequence: active.event_sequence,
            fencing_epoch: active.fencing_epoch,
            generation: gen.clone(),
        };
        let ready = make_ready_node(&nodes, identity.clone()).await;
        let serving = nodes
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
        fleet
            .transition(member_transition(
                &key,
                node,
                None,
                RuntimeFleetMemberStatus::Expected,
                None,
            ))
            .await
            .unwrap();
        let enrolled = fleet
            .transition(member_transition(
                &key,
                node,
                Some(1),
                RuntimeFleetMemberStatus::Enrolled,
                Some(incarnation),
            ))
            .await
            .unwrap();
        let lease = RuntimeServingAdmissionLease {
            identity: identity.clone(),
            lease_id: Uuid::new_v4(),
            ttl_millis: 30_000,
        };
        admission.acquire(lease.clone()).await.unwrap();
        fleet
            .transition(member_transition(
                &key,
                node,
                Some(enrolled.membership_epoch),
                RuntimeFleetMemberStatus::Serving,
                Some(incarnation),
            ))
            .await
            .unwrap();
        let before = fleet.read_status(&key).await.unwrap().unwrap();
        let expected = fleet_inventory_sha256(&[RuntimeFleetMemberRecord {
            authority_key: key.clone(),
            node_id: node.into(),
            status: RuntimeFleetMemberStatus::Serving,
            membership_epoch: 3,
            node_incarnation_id: Some(incarnation),
            protocol_version: 19,
            capabilities_sha256: Some("f".repeat(64)),
            failure_code: None,
        }])
        .unwrap();
        assert_eq!(before.inventory_sha256, expected);
        let sealed = fleet
            .seal_legacy_bridge(&key, before.membership_epoch, &before.inventory_sha256)
            .await
            .unwrap();
        assert!(sealed.legacy_bridge_sealed && sealed.inventory_complete);
        // Adding a node after the irreversible seal invalidates the roster
        // attestation. Existing leases may run only to their bounded expiry;
        // acquire/renew is blocked until the new inventory is re-attested.
        let second_incarnation = Uuid::new_v4();
        fleet
            .transition(member_transition(
                &key,
                "edge-02",
                None,
                RuntimeFleetMemberStatus::Expected,
                None,
            ))
            .await
            .unwrap();
        fleet
            .transition(member_transition(
                &key,
                "edge-02",
                Some(1),
                RuntimeFleetMemberStatus::Enrolled,
                Some(second_incarnation),
            ))
            .await
            .unwrap();
        let changed = fleet.read_status(&key).await.unwrap().unwrap();
        assert!(!changed.inventory_complete);
        assert!(
            admission.renew(lease.clone()).await.is_err(),
            "stale sealed inventory must block lease renewal"
        );
        let reattested = fleet
            .seal_legacy_bridge(&key, changed.membership_epoch, &changed.inventory_sha256)
            .await
            .unwrap();
        assert!(reattested.legacy_bridge_sealed && reattested.inventory_complete);
        let attestation_events:i64=sqlx::query_scalar("SELECT COUNT(*) FROM eghil_runtime_fleet_head_events WHERE authority_key=$1 AND event_kind='inventory_attested'")
            .bind(&key).fetch_one(&pool).await.unwrap();
        assert_eq!(attestation_events, 1);
        admission.renew(lease.clone()).await.unwrap();
        let t2 = token(&fencing, &key).await;
        let activation2 = Uuid::new_v4();
        let gen2 = generation(2, 'b');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: key.clone(),
                activation_id: activation2,
                fencing_epoch: t2.epoch(),
                target: gen2.clone(),
                expected_active: Some(gen.clone()),
            })
            .await
            .unwrap();
        assert!(
            authority
                .commit(&key, activation2, t2.epoch())
                .await
                .is_err(),
            "live KF18 lease and serving member must block cutover"
        );
        let draining = fleet
            .transition(member_transition(
                &key,
                node,
                Some(3),
                RuntimeFleetMemberStatus::Draining,
                Some(incarnation),
            ))
            .await
            .unwrap();
        assert!(
            admission.renew(lease.clone()).await.is_err(),
            "draining member must not renew after legacy bridge seal"
        );
        admission
            .release(&key, node, incarnation, lease.lease_id)
            .await
            .unwrap();
        fleet
            .transition(member_transition(
                &key,
                node,
                Some(draining.membership_epoch),
                RuntimeFleetMemberStatus::Drained,
                Some(incarnation),
            ))
            .await
            .unwrap();
        let committed = authority
            .commit(&key, activation2, t2.epoch())
            .await
            .unwrap();
        assert_eq!(committed.active, Some(gen2));
        fencing
            .release(&CoordinationScope::Platform, &lock, t2)
            .await
            .unwrap();
        let _ = serving;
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
    async fn token(f: &MySqlFencingAuthority, a: &str) -> adapters::coordination::FencingToken {
        let lock = MySqlRuntimeActivationAuthority::fencing_lock_id(a).unwrap();
        f.allocate(&CoordinationScope::Platform, &lock, Duration::from_secs(30))
            .await
            .unwrap()
            .expect("test authority fencing lease")
    }

    #[tokio::test]
    #[ignore = "requires migrated MySQL and isolated platform service database"]
    async fn mysql_kf19_inventory_seal_drain_and_commit_barrier() {
        let url = std::env::var("MYSQL_URL").unwrap();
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
        let key = format!("kf19-mysql:{}", Uuid::new_v4());
        let lock = MySqlRuntimeActivationAuthority::fencing_lock_id(&key).unwrap();
        let t = token(&fencing, &key).await;
        let activation = Uuid::new_v4();
        let gen = generation(1, 'a');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: key.clone(),
                activation_id: activation,
                fencing_epoch: t.epoch(),
                target: gen.clone(),
                expected_active: None,
            })
            .await
            .unwrap();
        let active = authority.commit(&key, activation, t.epoch()).await.unwrap();
        fencing
            .release(&CoordinationScope::Platform, &lock, t)
            .await
            .unwrap();
        let incarnation = Uuid::new_v4();
        let node = "edge-01";
        let identity = RuntimeServingNodeIdentity {
            authority_key: key.clone(),
            node_id: node.into(),
            node_incarnation_id: incarnation,
            activation_id: activation,
            authority_event_sequence: active.event_sequence,
            fencing_epoch: active.fencing_epoch,
            generation: gen.clone(),
        };
        let ready = make_ready_node(&nodes, identity.clone()).await;
        nodes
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
        fleet
            .transition(member_transition(
                &key,
                node,
                None,
                RuntimeFleetMemberStatus::Expected,
                None,
            ))
            .await
            .unwrap();
        let enrolled = fleet
            .transition(member_transition(
                &key,
                node,
                Some(1),
                RuntimeFleetMemberStatus::Enrolled,
                Some(incarnation),
            ))
            .await
            .unwrap();
        let lease = RuntimeServingAdmissionLease {
            identity: identity.clone(),
            lease_id: Uuid::new_v4(),
            ttl_millis: 30_000,
        };
        admission.acquire(lease.clone()).await.unwrap();
        fleet
            .transition(member_transition(
                &key,
                node,
                Some(enrolled.membership_epoch),
                RuntimeFleetMemberStatus::Serving,
                Some(incarnation),
            ))
            .await
            .unwrap();
        let before = fleet.read_status(&key).await.unwrap().unwrap();
        assert!(before.member_count == 1 && before.serving_count == 1);
        let sealed = fleet
            .seal_legacy_bridge(&key, before.membership_epoch, &before.inventory_sha256)
            .await
            .unwrap();
        assert!(sealed.legacy_bridge_sealed && sealed.inventory_complete);
        let second_incarnation = Uuid::new_v4();
        fleet
            .transition(member_transition(
                &key,
                "edge-02",
                None,
                RuntimeFleetMemberStatus::Expected,
                None,
            ))
            .await
            .unwrap();
        fleet
            .transition(member_transition(
                &key,
                "edge-02",
                Some(1),
                RuntimeFleetMemberStatus::Enrolled,
                Some(second_incarnation),
            ))
            .await
            .unwrap();
        let changed = fleet.read_status(&key).await.unwrap().unwrap();
        assert!(!changed.inventory_complete);
        assert!(
            admission.renew(lease.clone()).await.is_err(),
            "stale sealed inventory must block lease renewal"
        );
        let reattested = fleet
            .seal_legacy_bridge(&key, changed.membership_epoch, &changed.inventory_sha256)
            .await
            .unwrap();
        assert!(reattested.legacy_bridge_sealed && reattested.inventory_complete);
        let attestation_events:i64=sqlx::query_scalar("SELECT COUNT(*) FROM eghil_runtime_fleet_head_events WHERE authority_key=? AND event_kind='inventory_attested'")
            .bind(&key).fetch_one(&pool).await.unwrap();
        assert_eq!(attestation_events, 1);
        admission.renew(lease.clone()).await.unwrap();
        let t2 = token(&fencing, &key).await;
        let activation2 = Uuid::new_v4();
        let gen2 = generation(2, 'b');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: key.clone(),
                activation_id: activation2,
                fencing_epoch: t2.epoch(),
                target: gen2.clone(),
                expected_active: Some(gen.clone()),
            })
            .await
            .unwrap();
        assert!(
            authority
                .commit(&key, activation2, t2.epoch())
                .await
                .is_err(),
            "live KF18 lease must block cutover"
        );
        let draining = fleet
            .transition(member_transition(
                &key,
                node,
                Some(3),
                RuntimeFleetMemberStatus::Draining,
                Some(incarnation),
            ))
            .await
            .unwrap();
        assert!(admission.renew(lease.clone()).await.is_err());
        admission
            .release(&key, node, incarnation, lease.lease_id)
            .await
            .unwrap();
        fleet
            .transition(member_transition(
                &key,
                node,
                Some(draining.membership_epoch),
                RuntimeFleetMemberStatus::Drained,
                Some(incarnation),
            ))
            .await
            .unwrap();
        let committed = authority
            .commit(&key, activation2, t2.epoch())
            .await
            .unwrap();
        assert_eq!(committed.active, Some(gen2));
        fencing
            .release(&CoordinationScope::Platform, &lock, t2)
            .await
            .unwrap();
    }
}
