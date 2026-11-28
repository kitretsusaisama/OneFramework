//! Delta Transport & Distributed State Machine Tests (conformance/kdef-advanced-1000x-blueprint.md).
//!
//! Verifies:
//! - Domain 1 / KDEF-005: Bit-Flip Signature Verification Failure & Tamper Trapping
//! - Domain 4 / Delta Two-Phase Commit with Fleet Quorum
//! - Domain 9 / KDEF-142: Reconnect Stream Gap Full-Snapshot Recovery
//! - Domain 9 / KDEF-138: Power-Loss Simulation During Prepare-Commit Cycle
//! - B6: real Ed25519 signing + trust-root verification, fail-closed on untrusted
//!   keys, tampered payloads/signatures, revoked keys, and replayed change sets.

use control::activation::{
    DeltaTransportCoordinator, DeltaUpdateEnvelope, DurableIntentJournal, NodePreparedAck,
    SigningKey, TrustRoot,
};
use keel_integrity::signature::{BAD_SIGNATURE, MALFORMED, REVOKED_KEY, UNTRUSTED_KEY};

const KEY_ID: &str = "delta-test";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_seed(&[seed; 32]).expect("a fixed seed is a valid Ed25519 key")
}

fn trust_for(keys: &[(&str, &SigningKey)]) -> TrustRoot {
    let mut raw = String::new();
    for (id, signing) in keys {
        raw.push_str(&format!(
            "[[key]]\nid = \"{id}\"\npublic_key = \"{}\"\n",
            signing.public_key_hex()
        ));
    }
    TrustRoot::from_toml(&raw).expect("the fixture trust root parses")
}

fn ack(node: &str, change_set_id: &str, target_rev: u64) -> NodePreparedAck {
    NodePreparedAck {
        node_id: node.into(),
        change_set_id: change_set_id.into(),
        target_rev,
        checksum: [0u8; 32],
        prepared: true,
        error: None,
    }
}

/// KDEF-005: Bit-Flip Signature Verification Failure & Tamper Trapping.
/// Invariants:
/// 1. Tampering with a single bit in the payload digest fails integrity check with ERR_SIG_TAMPER.
/// 2. Ingest coordinator refuses proposal; 0 active requests or nodes interrupted.
#[test]
fn test_kdef_005_bit_flip_tamper_trapped() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let mut envelope = DeltaUpdateEnvelope::new(
        "changeset-2026-authz",
        100,
        101,
        vec!["route.payments.v2".into(), "policy.abac.gold".into()],
        &signing,
        KEY_ID,
    );

    // Initial envelope is pristine and verifies against the trust root.
    assert!(envelope.verify_integrity(&trust).is_ok());

    // Invert a single bit at index 0 of the SHA-256 digest.
    envelope.sha256_digest[0] ^= 0x01;

    // Must trap with ERR_SIG_TAMPER.
    let err = envelope.verify_integrity(&trust).unwrap_err();
    assert!(
        err.to_string().contains("ERR_SIG_TAMPER"),
        "Tampered envelope must fail with ERR_SIG_TAMPER"
    );

    // Coordinator must reject the tampered proposal.
    let mut coordinator = DeltaTransportCoordinator::new(
        100,
        vec!["node-1".into(), "node-2".into()],
        trust.clone(),
    );
    let prop_err = coordinator.propose(envelope).unwrap_err();
    assert!(prop_err.to_string().contains("ERR_SIG_TAMPER"));
}

/// KDEF-142: Reconnect Stream Gap Full-Snapshot Recovery.
#[test]
fn test_kdef_142_full_snapshot_heal() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let mut coordinator = DeltaTransportCoordinator::new(
        245,
        vec!["edge-node-alpha".into(), "edge-node-beta".into()],
        trust.clone(),
    );
    coordinator.set_compaction_watermark(220);

    // Edge node alpha was disconnected at revision 200 (< watermark 220).
    let resync_res = coordinator.handle_resync(200);
    assert!(resync_res.is_err());
    assert!(resync_res
        .unwrap_err()
        .to_string()
        .contains("ERR_DELTA_HISTORY_COMPACTED"));

    // Coordinator issues a signed full snapshot (0 -> 245).
    let snapshot_envelope = DeltaUpdateEnvelope::new_full_snapshot(
        "snapshot-full-245",
        245,
        vec!["config.global".into(), "routes.all".into()],
        &signing,
        KEY_ID,
    );
    assert!(snapshot_envelope.is_compacted_snapshot);
    assert_eq!(snapshot_envelope.base_rev, 0);
    assert_eq!(snapshot_envelope.target_rev, 245);
    assert!(snapshot_envelope.verify_integrity(&trust).is_ok());
}

/// KDEF-138: Power-Loss Simulation During Prepare-Commit Cycle.
#[test]
fn test_kdef_138_power_loss_recovery() {
    let mut journal = DurableIntentJournal::new(100);
    let fake_digest = [0xabu8; 32];

    journal
        .record_intent("tx-candidate-101", 101, fake_digest)
        .expect("Intent recorded");

    let recovered_epoch = journal.recover_boot_state();
    assert_eq!(
        recovered_epoch, 100,
        "Boot recovery must preserve verified baseline epoch 100"
    );
    assert!(journal.uncommitted_intent.is_none());

    journal
        .record_intent("tx-candidate-101-retry", 101, fake_digest)
        .expect("Intent recorded");
    journal
        .mark_committed("tx-candidate-101-retry")
        .expect("Commit succeeded");

    assert_eq!(journal.recover_boot_state(), 101);
}

/// Distributed Two-Phase Preparation & Quorum Commit.
#[test]
fn test_delta_two_phase_commit_quorum() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let mut coordinator = DeltaTransportCoordinator::new(
        10,
        vec!["node-1".into(), "node-2".into(), "node-3".into()],
        trust,
    );

    let envelope = DeltaUpdateEnvelope::new(
        "cs-11",
        10,
        11,
        vec!["route.orders".into()],
        &signing,
        KEY_ID,
    );
    coordinator.propose(envelope).expect("Proposal accepted");

    let quorum_1 = coordinator
        .receive_ack(ack("node-1", "cs-11", 11))
        .expect("Ack processed");
    assert!(!quorum_1);

    let quorum_2 = coordinator
        .receive_ack(ack("node-2", "cs-11", 11))
        .expect("Ack processed");
    assert!(quorum_2);

    let commit = coordinator.issue_commit(998877).expect("Commit issued");
    assert_eq!(commit.change_set_id, "cs-11");
    assert_eq!(commit.epoch, 11);
    assert_eq!(commit.fence_token, 998877);
    assert_eq!(coordinator.current_epoch, 11);
}

// ------------------------------------------------------------------ B6 security

/// A signer whose key id is absent from the trust root is refused fail-closed.
#[test]
fn test_b6_untrusted_key_id_refused() {
    let trusted = key(7);
    let stranger = key(9);
    let trust = trust_for(&[(KEY_ID, &trusted)]);

    let envelope = DeltaUpdateEnvelope::new(
        "cs-untrusted",
        1,
        2,
        vec!["route.a".into()],
        &stranger,
        "stranger-key",
    );
    let err = envelope.verify_integrity(&trust).unwrap_err();
    assert!(
        err.to_string().contains(UNTRUSTED_KEY),
        "an untrusted signer must be refused: {err}"
    );
}

/// A signature produced by a different secret key cannot verify against the trusted
/// public key, even when it claims the trusted key id. This is the regression that
/// proves the signature is real asymmetric Ed25519, not the old digest copy (which
/// would have "verified" regardless of any key).
#[test]
fn test_b6_wrong_key_for_trusted_id_refused() {
    let trusted = key(7);
    let impostor = key(9);
    let trust = trust_for(&[(KEY_ID, &trusted)]);

    let forged = DeltaUpdateEnvelope::new(
        "cs-impostor",
        1,
        2,
        vec!["route.a".into()],
        &impostor,
        KEY_ID,
    );
    let err = forged.verify_integrity(&trust).unwrap_err();
    assert!(
        err.to_string().contains(BAD_SIGNATURE),
        "a signature from the wrong key must fail Ed25519 verification: {err}"
    );
}

/// Tampering with the payload after signing is trapped.
#[test]
fn test_b6_tampered_payload_trapped() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let mut envelope = DeltaUpdateEnvelope::new(
        "cs-tamper",
        5,
        6,
        vec!["route.a".into()],
        &signing,
        KEY_ID,
    );
    assert!(envelope.verify_integrity(&trust).is_ok());

    envelope.resources.push("route.evil".into());
    let err = envelope.verify_integrity(&trust).unwrap_err();
    assert!(err.to_string().contains("ERR_SIG_TAMPER"), "{err}");

    // Flipping the compaction flag is also covered by the canonical bytes.
    let mut snapshot = DeltaUpdateEnvelope::new_full_snapshot(
        "cs-snap",
        6,
        vec!["route.a".into()],
        &signing,
        KEY_ID,
    );
    assert!(snapshot.verify_integrity(&trust).is_ok());
    snapshot.is_compacted_snapshot = false;
    assert!(snapshot.verify_integrity(&trust).is_err());
}

/// A corrupted signature is refused even when the payload digest still matches.
#[test]
fn test_b6_tampered_signature_trapped() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let mut envelope = DeltaUpdateEnvelope::new(
        "cs-sig",
        5,
        6,
        vec!["route.a".into()],
        &signing,
        KEY_ID,
    );

    // Replace the real signature with an all-zero forgery (valid hex, wrong bytes).
    envelope.signature.sig = "00".repeat(64);
    let err = envelope.verify_integrity(&trust).unwrap_err();
    assert!(
        err.to_string().contains(BAD_SIGNATURE),
        "a forged signature must fail verification: {err}"
    );
}

/// A missing or malformed signature fails closed (never silently accepted).
#[test]
fn test_b6_missing_or_malformed_signature_refused() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let mut envelope = DeltaUpdateEnvelope::new(
        "cs-malformed",
        5,
        6,
        vec!["route.a".into()],
        &signing,
        KEY_ID,
    );

    envelope.signature.sig = String::new();
    assert!(envelope
        .verify_integrity(&trust)
        .unwrap_err()
        .to_string()
        .contains(MALFORMED));

    envelope.signature.sig = "not-hex-zz".into();
    assert!(envelope
        .verify_integrity(&trust)
        .unwrap_err()
        .to_string()
        .contains(MALFORMED));

    envelope.signature.alg = "rs256".into();
    assert!(envelope
        .verify_integrity(&trust)
        .unwrap_err()
        .to_string()
        .contains(MALFORMED));
}

/// A revoked key is refused even though it is present in the trust root.
#[test]
fn test_b6_revoked_key_refused() {
    let signing = key(7);
    let toml = format!(
        "[policy]\nrevoked_keys = [\"{KEY_ID}\"]\n\n[[key]]\nid = \"{KEY_ID}\"\npublic_key = \"{}\"\n",
        signing.public_key_hex()
    );
    let trust = TrustRoot::from_toml(&toml).expect("trust root with revocation parses");

    let envelope = DeltaUpdateEnvelope::new(
        "cs-revoked",
        1,
        2,
        vec!["route.a".into()],
        &signing,
        KEY_ID,
    );
    let err = envelope.verify_integrity(&trust).unwrap_err();
    assert!(
        err.to_string().contains(REVOKED_KEY),
        "a revoked signer must be refused: {err}"
    );
}

/// A change set that has already been committed cannot be proposed again (replay).
#[test]
fn test_b6_replay_rejected_after_commit() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let mut coordinator = DeltaTransportCoordinator::new(
        10,
        vec!["node-1".into(), "node-2".into(), "node-3".into()],
        trust,
    );

    let envelope = DeltaUpdateEnvelope::new(
        "cs-replay",
        10,
        11,
        vec!["route.orders".into()],
        &signing,
        KEY_ID,
    );
    coordinator
        .propose(envelope.clone())
        .expect("first proposal accepted");
    coordinator
        .receive_ack(ack("node-1", "cs-replay", 11))
        .unwrap();
    coordinator
        .receive_ack(ack("node-2", "cs-replay", 11))
        .unwrap();
    coordinator.issue_commit(1).expect("committed");

    // Replaying the identical, validly-signed committed change set is refused.
    let err = coordinator.propose(envelope).unwrap_err();
    assert!(
        err.to_string().contains("ERR_DELTA_REPLAY"),
        "a committed change set must not be replayable: {err}"
    );
}

/// The signed envelope survives a wire roundtrip and still verifies.
#[test]
fn test_b6_signature_survives_serialization() {
    let signing = key(7);
    let trust = trust_for(&[(KEY_ID, &signing)]);
    let envelope = DeltaUpdateEnvelope::new(
        "cs-wire",
        3,
        4,
        vec!["route.a".into(), "policy.b".into()],
        &signing,
        KEY_ID,
    );

    let json = serde_json::to_string(&envelope).expect("envelope serializes");
    let back: DeltaUpdateEnvelope = serde_json::from_str(&json).expect("envelope deserializes");
    assert_eq!(back, envelope);
    assert!(back.verify_integrity(&trust).is_ok());
}