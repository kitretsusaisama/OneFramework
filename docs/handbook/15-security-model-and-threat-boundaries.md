# 15. Security model and trust boundaries

## 15.1 Security objectives

KELSON's security objective is to ensure that every sensitive operation is performed by an authenticated principal/agent, inside the correct tenant and resource scope, under current policy and runtime authority, through a bounded and auditable path. Infrastructure components must not broaden that authority or let stale processes continue after revocation/fencing.

Security is layered. No single signature, token, RLS policy, WASM sandbox, TPM measurement or network ACL is sufficient alone.

## 15.2 Trust boundaries

| Boundary | Untrusted input | Trusted result must come from | Primary controls |
|---|---|---|---|
| HTTP client → API | Headers, body, path, cookies | Credential verifier + request validator | TLS, limits, authentication, CSRF, validation, safe errors |
| Principal → tenant | Tenant ID parameter/header | Verified credential and durable membership | Context minting, tenant middleware, RLS/principal binding |
| Application → data | IDs, filters, query expressions | Policy + tenant-bound repository | Typed contracts, scoped query, DB role, RLS, constraints |
| Worker → job | Queue payload / job ID | Durable claim broker | Authenticated claim, lease, fencing, idempotency |
| Module → host | WASM arguments/import requests | Host capability dispatcher | ABI validation, manifest, import allowlist, fuel/memory limits |
| Agent → tool | Model-generated tool calls | Authenticated caller + operation policy | ToolSpec, schema, scope, rate limit, approval, audit |
| CI → release | Build outputs and metadata | Signer/provenance/trust verifier | Digest, signature, SBOM, provenance, compatibility gate |
| Control plane → node | Activation command | Durable activation/fence authority | Signed state, monotonic epoch, node admission/acknowledgement |
| Provider → fleet trust | Native identity evidence | Native verifier/broker | Challenge binding, provider proof, receipt provenance, freshness |
| Release → encrypted artifact | Ciphertext and wrapped key metadata | Key-agent authorization + protected key provider | AEAD/AAD, signed grant, mTLS peer, replay ledger, key custody |

## 15.3 Fail-closed behavior

Fail closed when authority is missing, stale, ambiguous or unverifiable. Examples:

- no verified tenant context → reject;
- stale or revoked certificate → reject;
- unknown manifest/import → reject;
- unapproved dependency edge → architecture gate fails;
- invalid or expired signed grant → no key release;
- duplicate grant/challenge/JTI → reject replay;
- missing DB role/RLS binding → reject;
- stale fencing token → no protected commit;
- unsupported encrypted artifact or invalid tag → no plaintext fallback;
- missing provider/HSM implementation → protected operation remains disabled.

Degraded operation should be explicit and limited to non-sensitive capabilities; it must not silently replace a protected control with a process-local bypass.

## 15.4 Authentication, authorization and object-level access

Authentication proves a principal identity. Authorization answers whether that principal can perform a specific operation on a specific resource under a specific tenant and policy revision. Protect against BOLA (broken object-level authorization) by resolving resource IDs inside the authorized tenant and checking ownership/scope. Protect against BFLA (broken function-level authorization) by applying capability requirements to every operation, including admin/worker/MCP paths.

## 15.5 Database privileges

The PostgreSQL role split in `database/roles.sql` is part of the security model. Runtime roles must not own schema objects or bypass RLS. Key agent and trust verifier credentials are isolated from ordinary app runtime credentials. MySQL requires a separately tested tenant principal/schema isolation model.

## 15.6 Secrets and cryptographic material

Never commit production credentials, signing keys, HSM PINs, TLS private keys, TPM secrets or DEKs. Example TOML under `trust/` is configuration scaffolding only. A production provider must expose narrowly scoped cryptographic operations rather than exporting private key bytes. Secret leases should be bounded, revocable, renewable and cleaned up on invalid/expired provider response.

Use authenticated encryption and bind metadata into AAD so ciphertext cannot be transplanted into another tenant/artifact/release/runtime context. Keep key encryption and content encryption separate. Use approved algorithms and known-answer tests; do not invent custom crypto constructions.

## 15.7 Network security

Explicitly define:

- TLS termination points and whether service-to-service traffic is mTLS;
- certificate issuer/subject/SAN policy and revocation checking;
- trusted proxy chain and forwarded header policy;
- outbound egress allowlists and SSRF defenses;
- DNS/service discovery trust and name-to-identity binding;
- private control-plane paths and tenant data-plane access;
- connection, request, stream, body and idle timeouts;
- network segmentation around databases, HSMs and key-agent listeners.

The KF23 key-agent listener source requires TLS 1.3 and client certificate verification when enabled, but this does not prove a production CA lifecycle, HSM-backed server TLS key or edge HTTP/2/HTTP/3 integration.

## 15.8 Audit and telemetry

Audit records should be immutable or tamper-evident, with secret-free event payloads, stable correlation IDs, actor/tenant/operation identity and a verifier/retention policy. Telemetry is operational; audit is accountability evidence. Do not make a lossy metrics/logging pipeline the only record of an authorization or key-release state transition.

For sensitive events, ensure the durable state transition and required audit append commit atomically. If the audit append fails, withhold the protected result or roll back the state transition according to the contract.

## 15.9 Threat-model minimums

For each exposed operation, analyze spoofing, tampering, repudiation, information disclosure, denial of service and privilege escalation. Add abuse cases for:

- tenant identifier substitution;
- replayed/duplicated messages and grants;
- stale membership, policy epoch, generation or lease;
- TOCTOU between authorization and side effect;
- transaction commit ambiguity;
- malicious module/manifest/import;
- prompt injection and agent tool escalation;
- compromised build, signing key or trust root;
- host identity rebind, TPM replay and stale attestation;
- database role confusion and pool reuse across tenant identities;
- log/telemetry secret disclosure;
- resource exhaustion via unbounded body, concurrency, parser, queue or workflow fan-out.

## 15.10 Production security gate

No subsystem should be marked production-ready without independent threat review, tested fail-closed behavior, live service integration, concurrency/crash testing, key lifecycle procedures, operational monitoring, recovery exercises and retained evidence. The [qualification guide](16-testing-and-qualification.md) sets the evidence vocabulary.
