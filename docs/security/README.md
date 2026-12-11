---
doc_id: EGHIL-SEC-001
title: Security Documentation Index and Trust Boundaries
document_type: security
domain: security

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - security
  - engineering
  - architecture
  - auditor

classification: confidential

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0029
  - ADR-0034
  - ADR-0039
related_specs: []
related_packages:
  - eghil-identity
  - eghil-policies
  - eghil-integrity
  - eghil-elevation
related_requirements:
  - REQ-0006
related_tests: []
related_evidence:
  - claims.toml
  - conformance/unsafe-inventory.toml
  - docs/architecture/foundation/v1/CONTEXT_TRUST_BOUNDARY.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Security Documentation Index and Trust Boundaries

What this security documentation set covers, what it deliberately does not
claim, and where authority actually lives in the tree.

**Implementation status: `SOURCE_PRESENT`.** Every security control described
here exists as source. None has a recorded verification run.

## 1. The rule for every page in this directory

> All security claims require an identifiable technical control **and**
> verification evidence.

A control with no evidence is a design intention. This directory tags each one
so a reader can tell the difference. On this tree, almost everything is
`SOURCE_PRESENT`.

## 2. Trust boundaries

```mermaid
flowchart TB
    subgraph untrusted [Untrusted]
        C[HTTP client]
        G[WASM guest module]
        AI[AI / MCP tool output]
    end
    subgraph boundary [Boundary — validate here]
        B1[Request admission<br/>identity, scope, tenant]
        B2[Module load<br/>manifest drift guard]
        B3[Tool execution<br/>reuses normal authorization]
    end
    subgraph trusted [Trusted compute base]
        K[Kernel and engine]
        DB[(Database<br/>RLS or schema routing)]
        R[Release and integrity<br/>signature verification]
    end
    C --> B1 --> K
    G --> B2 --> K
    AI --> B3 --> K
    K --> DB
    R -.verifies.-> K
    W[wasmtime runtime] --- G
    W -.is inside the TCB.-> G
```

| Boundary | What crosses it | Control | State |
|---|---|---|---|
| Client → admission | Request, credentials | Identity resolution, scope check, tenant binding | `SOURCE_PRESENT` |
| Guest module → host | Handlers, manifest | Sidecar drift guard (`WasmError::Drift`) | `SOURCE_PRESENT` |
| AI output → execution | Proposed actions | Reuses normal authorization; framework decides, not author | `SOURCE_PRESENT` |
| Host → database | Queries | RLS (PostgreSQL) / schema routing (MySQL) | `SOURCE_PRESENT`, unqualified |
| Release → runtime | Artifact, provenance | Signature and SBOM verification | `SOURCE_PRESENT` |
| **wasmtime itself** | The sandbox | The pin `=36.0.19` | Trust placed here |

The last row is the one most often forgotten: a WASM sandbox is only as strong
as its runtime. `Cargo.toml` pins wasmtime exactly because "a range would let
`cargo update` move runtime code inside the TCB without a review."

## 3. Controls that exist as enforcement

These are in `claims.toml`, each naming the check that enforces it:

| Claim | Control | Enforced by |
|---|---|---|
| `no-cross-tenant-tautology` | Read without tenant scope refuses | `SQL-TAUTOLOGY` |
| `unsafe-surface-is-a-frozen-register` | New unsafe site fails the build | `UNSAFE-SITE-UNREVIEWED` |
| `unsafe-is-forbidden-unless-reviewed-by-hand` | `unsafe` requires a reviewed level | `UNSAFE-LINT-WIRING` |
| `index-paths-cannot-leave-the-workspace` | Path traversal refused | `REGISTRY-PATH-ESCAPES-ROOT` |
| `junction-escape-is-tested-on-a-real-filesystem` | Link escape refused | test |
| `attestation-signature-verification` | Provenance signed and verified | test |

`claims.toml` carries 25 claims in total. The gate refuses an `enforced` claim
whose named check is not emitted in source — which is a genuinely good design.

**What it does not prove:** that the check *passes* at this commit. Green
requires the CI run that executes the check **and** this gate at the same
commit. No such run is recorded.

## 4. Controls that are claimed but not evidenced

| Subject | Claim | Reality |
|---|---|---|
| HIPAA technical safeguards | "implemented" | `claims.toml` names a test; the test has not run |
| GDPR data-subject rights | "implemented" | Same |
| DPDP data-principal rights | "implemented" | Same |

These three cite tests (`test_audit_chain_fail_closed_read_access`,
`mnc_023_...`, `mnc_022_...`). The tests exist. Whether they pass, and whether a
passing unit test constitutes an implemented regulated control, are separate
questions — and the second answer is generally no.

## 5. Unsafe code

`Cargo.toml`: `[workspace.lints.rust] unsafe_code = "forbid"`. Only a crate with
reviewed `unsafe` sites may declare `allow`, and the manifest wiring must agree
with what the scan found.

`conformance/unsafe-inventory.toml` is the reviewed register.

This is one of the strongest parts of the codebase's posture: the default is
forbidden, exceptions are enumerated, and a mismatch fails the build.

## 6. Cryptography and supply chain

| Area | State |
|---|---|
| Ed25519 attestation | Direct dependency on `ring` (`ADR-0034`); pin recorded |
| Release provenance | Signed; verification implemented (`claims.toml`) |
| SBOM | Digest derived from shipped bytes, never trusted from caller |
| TPM2 root of trust | KF22 work; hardware qualification `NOT_RUN` |
| HPKE / key agent | `KF23-HPKE-KEY-AGENT-PROTOCOL.md`; concrete provider recorded as missing |
| Key rotation | Runbook exists (`OPS-0015`); `NOT_RUN` |

## 7. Known gaps, stated by the project itself

From `README.md`, which is more candid than most security pages:

1. "KF09 remains `NOT_ACCEPTED_BLOCKED` pending secure bootstrap/enrollment,
   delegated effect fencing, credential-reset concurrency, complete federation
   wiring, live Redis/PostgreSQL/MySQL qualification."
2. The principal/membership check "is not yet atomically fenced with each
   protected side effect."
3. "Key rotation/overlap and independent trust-root distribution are not
   implemented."
4. No live PostgreSQL/MySQL adversarial qualification completed.
5. KF23 lacks a concrete RFC 9180 HPKE provider and protected HSM/TEE key
   custody.

## 8. Open risks

| Risk | Severity |
|---|---|
| Tenant isolation unproven on either engine | **Critical** |
| Principal check not atomically fenced with effects | High |
| All security controls `SOURCE_PRESENT`, none executed | High |
| No owner for any security package | High |
| Sandbox escape untested; wasmtime in TCB | High |

## 9. Pages in this directory

| Page | Status |
|---|---|
| This index and trust boundaries | authored |
| Threat model | gap — see `documentation-gap-register.csv` |
| Control catalogue | gap |
| Cryptography standard | gap |
| Incident response | gap |

## 10. What an auditor should do

1. Read `claims.toml` — it is the honest list of what is enforced.
2. For each claim, find the CI run at the commit under audit that executes its
   check. If there is none, the claim is `SOURCE_PRESENT`.
3. Treat every `PASSED` in `conformance/acceptance-matrix.csv` as `NOT_RUN`
   until that file carries evidence.
4. Do not accept a unit test as evidence of a regulated control.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Index and trust-boundary register at `7bf91e3` |
