# Security operations

Keys, trust roots, grants and audits — the operator's security surface.

## Trust roots

A release, a signed host context and a worker token are all verified against a
**trust root**: a set of trusted public keys identified by key id. Rotating a
key means adding the new key to the trust root before anything signs with it,
then retiring the old one after every signer has moved.

| Artifact | Verified against |
|---|---|
| Release manifest | Release-role keys (`install/verify-release-signature.py`) |
| Signed host context | The host's Ed25519 trust root |
| Worker token | The worker's Ed25519 trust root |

A key that is not in the trust root is **unknown** and its signature is
rejected — there is no "trust on first use".

## Provisioning per-tenant grants

The most common operational task. Grants live in `capability_grants`, keyed to a
membership. To activate a module for a tenant:

1. Ensure the principal has an **active membership** for the tenant — the
   snapshot requires it.
2. Grant the module's capability `module.<name>`.
3. Grant the specific capabilities the module's operations require.
4. Rehydrate the snapshot (or wait for the hydrator to refresh it).

Until step 3, tenant-plane calls are denied. That is the secure default, not a
misconfiguration.

## The `module.<name>` convention

| Grant | Effect |
|---|---|
| `module.appointments` | The appointments module is activated for the tenant |
| `appointments.book` | The tenant may execute `appointments.book` |

Both are required: the module gate runs **before** the capability check in the
policy conjunction. Grant the module and the capabilities, not one or the other.

Absence of `module.<name>` is a **403 with a coded body**, not a 500 — a
deactivated module is a policy outcome.

## Elevation

Cross-plane access (a platform operation touching a customer resource) is an
**elevation lease**:

- explicit (a stated reason),
- time-bounded (it expires),
- audited (it appears in the audit stream).

An operator cannot mint one inside a handler. If an operation appears to need
one, the design is wrong — use a scoped platform operation instead.

## Session and credential hygiene

- Sessions enforce idle **and** absolute TTLs (`platform/keel-sessions`).
- Identity is re-resolved per request, so revocation is immediate.
- Credentials are hashed (argon2); OTP is supported.
- Tokens (API/reset/verify) are single-use, hashed, and TTL-bounded
  (`platform/keel-tokens`).

## Auditing

- Audit is declared per operation in the plan (`audit.required`).
- Records are hash-chained; verification produces a report.
- A failed mutation is still audited — attempts are evidence.

## What "secure by default" means here

| Default | Why |
|---|---|
| Absent snapshot ⇒ deny | A misconfigured tenant must not be open |
| Absent module grant ⇒ deny | Deactivation is meaningful |
| Unset activation ⇒ deny tenant-plane | Silence is not consent |
| Unknown key ⇒ reject | No TOFU |
| No provenance ⇒ refuse install (HTTPS) | Supply chain is part of trust |

## Key rotation runbook

1. Generate the new key; add its public half to the trust root under a new key
   id. Both keys are now trusted.
2. Point the signer at the new key.
3. Verify new artifacts carry the new key id.
4. After the retention window, remove the old key id.

Never remove a key id while an artifact signed by it may still be verified — the
trust root must cover everything in flight.
