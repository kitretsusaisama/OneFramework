# KF23 key lifecycle and signing-trust rotation runbook

Status: implementation contract and operator procedure for the KF23 source candidate. This is not evidence of a production-qualified key agent. The repository still lacks a concrete mTLS HTTP listener and a qualified RFC 9180/HSM provider.

## 1. Credential lifecycle model

KF23 tracks two host-bound credential classes:

- `peer_certificate`: the client certificate digest accepted for key-agent mTLS identity.
- `recipient_key`: the enrolled HPKE public-key identity and digest used to select the protected recipient private key.

Both classes use host-scoped monotonic epochs and immutable credential material. Lifecycle commands support `Enroll`, `Rotate`, and `Revoke`. Each command carries a stable `correlation_id`, operator/actor identifier, machine-readable reason code, and the expected current epoch where a mutation acts on an existing credential.

An adapter lifecycle transaction must:

1. Validate the command fields and validity window.
2. Lock the owning KF20 expected-host identity row.
3. Resolve an existing lifecycle receipt for the correlation ID. The same command returns its original receipt; a different command with the same ID fails.
4. Check the current credential and expected epoch.
5. Insert the new immutable credential or perform the allowed one-way status transition.
6. Append the immutable lifecycle event in the same transaction.
7. Commit the transaction before returning the receipt.

The event uniqueness key is `(authority_key, node_id, credential_kind, epoch, action)`. This allows the rotation event and a subsequent revocation event to refer to the same newly issued epoch while preventing duplicate action/epoch receipts. The global unique correlation ID prevents command rebinding.

## 2. Certificate and recipient-key rotation

For a certificate or recipient key, rotation retires the old active credential and inserts the replacement at the next host-scoped epoch in one transaction. There is no period in which both old and new rows are considered current as a result of this transaction; use an explicitly designed overlap window only if the authorization policy intentionally permits multiple active credentials.

The adapter checks the submitted `expected_epoch` and current credential identifier before transition. A stale epoch, mismatched identifier, changed host identity, duplicate correlation ID with different intent, or failed lifecycle-event insert aborts the transaction.

Revocation transitions an active credential to `revoked`, stamps `revoked_at`, and writes an immutable event. In this source version, a credential already marked `retired` cannot be changed to `revoked`; it is already excluded from active authorization. An operational requirement to distinguish later compromise of retired credentials would need an explicitly designed `retired -> revoked` state transition and migration/test update.

## 3. MySQL privilege requirement

Older KF20 MySQL bootstrap versions granted table-wide `UPDATE` on peer-certificate and recipient-key tables. MySQL privileges are additive, so adding a column-scoped grant does not narrow a prior table-level grant.

The revised KF20 trust-verifier bootstrap and KF23 key-agent provisioning explicitly revoke `SELECT, INSERT, UPDATE` table grants on those two credential tables, then re-grant `SELECT, INSERT` and `UPDATE(status, revoked_at)` only. Do not restore broad table-level `UPDATE` in another provisioning script. Digests, key IDs, host identity, epochs and validity windows must remain immutable to the trust-verifier principal.

The MySQL epoch triggers use the separate `eghil_runtime_hpke_credential_epoch_counters` table, not a `SELECT` against the same credential table being inserted. Apply migrations with a controlled migration/trigger definer whose privileges remain valid for the trigger lifetime. Verify trigger definer and grants in the deployment environment.

PostgreSQL trigger functions run with invoker privileges; the trust-verifier therefore has the counter-table `SELECT`, `INSERT`, and `UPDATE` rights needed for the transactional counter update. On the credential tables, PostgreSQL grants the verifier `SELECT, INSERT` plus column-scoped `UPDATE(status, revoked_at)`; the key-agent retains only its separate lock-only `UPDATE(certificate_epoch)` privilege. Tenant and platform roles do not receive counter-table access.

## 4. Signing trust-root rotation

The key-agent trust root has a monotonically increasing document `epoch`. The service rejects a trust-root reload unless:

- policy mode remains `enforce`;
- the required artifact-key-release role still has a usable active key;
- the incoming epoch is strictly greater;
- previously revoked key IDs remain revoked;
- an existing key ID is not rebound to different public-key material;
- an old role key is not silently removed (it must be explicitly revoked).

Use staged rotation:

1. **Overlap root:** publish a higher-epoch root containing the old and new signing public keys, with both authorized for the release role.
2. **Signer switch:** switch the issuer to sign new capabilities with the new key ID; keep the old verifier key present during the planned overlap.
3. **Retirement root:** publish another higher-epoch root that explicitly revokes the old key ID while retaining the new active key.
4. **Readiness check:** verify the key-agent reports the expected trust-root epoch and can verify a capability signed by the new key. Verify an old-key capability is rejected after the retirement root is installed.

Never roll the trust-root epoch backward or reuse an existing key ID for different public-key material. Distribution/authentication of the root document itself remains a deployment trust responsibility; the current `reload_trust_root` method validates successor semantics but is not a remote root-distribution protocol.

## 5. Revocation versus an in-flight key release

The key-agent consumes a grant and appends `AuthorizationConsumed` atomically before calling the protected HPKE provider. After HPKE opening, the PostgreSQL and MySQL adapters run `record_success_if_current`:

- revalidate current host identity, certificate, recipient key, attestation, trust-policy epoch, active runtime generation and fencing token;
- lock the same expected-host identity row used by lifecycle mutations;
- append `DecryptionSucceeded` in that transaction;
- commit before the service returns the zeroizing DEK buffer.

The shared host-row lock establishes the serialization point. If the lifecycle mutation commits first, final success validation fails and the service withholds the DEK. If the final success audit commits first, the release is ordered before the later revocation. If the terminal audit fails or its COMMIT result is ambiguous, the service withholds the DEK.

The default `ArtifactKeyAgentAudit::record_success_if_current` implementation fails closed. A production adapter must explicitly implement the live revalidation and transactional audit contract; delegating to an ordinary audit insert is not sufficient.

## 6. Response loss and retry semantics

The current protocol is **at-most-once per grant**, not exactly-once network delivery. The grant is irreversibly consumed before HPKE opening. No code path may re-open the same grant or recover the DEK from an audit record after a response is lost.

Failure/recovery handling:

- **Crash after authorization consumption, before HPKE open:** grant remains consumed; no DEK is returned. Obtain a fresh challenge and fresh grant after current authority is revalidated.
- **Crash during HPKE open:** process-held zeroizing key material is lost with the process; grant remains consumed. Obtain a fresh challenge and fresh grant.
- **Crash after HPKE open, before successful terminal audit commit:** no success response is permitted; grant remains consumed. Obtain a fresh challenge and fresh grant.
- **Terminal audit COMMIT acknowledgement lost:** treat the outcome as unknown and withhold the DEK. Do not retry the same grant. Reconcile audit state operationally, then obtain a fresh challenge/grant if release is still authorized.
- **HTTP response lost after service success:** a fresh challenge/grant is required. The same grant cannot be replayed to reproduce the response.

Exactly-once delivery cannot be guaranteed by the current process/database boundary: the key-agent cannot atomically commit a database transaction and prove that a remote peer received all 32 response bytes. A future receipt/acknowledgement protocol would need its own threat model and must not persist plaintext DEKs as a recovery shortcut.

## 7. Qualification gates still open

The SQL integration cases in `crates/adapters/tests/kf20_fleet_trust_tests.rs` are authored but ignored unless run with isolated database credentials. Before production use, execute them against real PostgreSQL 16 and MySQL 8 deployments, including two-session rotation/revocation races, process termination around commit boundaries, database restart/failover, trigger-definer verification, and migration up/down tests.

Also outstanding: actual mTLS HTTP listener and peer-certificate extraction, real RFC 9180 known-answer tests, HSM/TEE/TPM-backed recipient key provider, root-distribution trust, transport-response delivery qualification, load/chaos/security tests and startup/hot-activation end-to-end qualification.
