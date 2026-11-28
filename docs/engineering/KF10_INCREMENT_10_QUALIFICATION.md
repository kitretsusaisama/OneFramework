# KF10.10 — Qualification summary

**Disposition: implementation candidate; KF10 remains NOT_ACCEPTED.**

## Source-level verification

| Check | Result | Status |
|---|---:|---|
| KF10.10 trusted-ingress guard | 18/18 | PASS |
| Legacy KF10 tenant guard | 80/80 | PASS |
| Python regression suite | 169 passed, 0 failed | PASS |
| TOML manifests | 6/6 | PASS |
| Python `compileall` | completed | PASS |
| KF00 repository audit | 4 blockers, 3 warnings | BLOCKED |
| KF01 architecture audit | 2 blockers, 181 warnings | BLOCKED |

KF00/KF01 are blocked by the missing `crates/build` package and its workspace/dependency references. KF01 ownership/canonicality review warnings remain open.

## Implemented in this increment

- Host-owned Ed25519 context issuer and pinned verifier.
- Production-only protected signing-key and replay-database secret loading.
- Dedicated PostgreSQL replay pool requiring `session_user = current_user = kelson_platform` and a writable primary.
- Startup qualification of replay insert, expired-nonce conflict update and delete under the expected RLS permissions, inside a rolled-back transaction.
- Cluster-wide atomic replay reservation.
- A `JoinSet`-owned cleanup supervisor. The worker prunes at 30-second intervals, caps each pass at 100,000 rows, and restarts after unexpected exit with backoff capped at 30 seconds. Host shutdown aborts and joins the supervisor.
- Final DispatchBus principal/membership revalidation, context signing, verifier/replay check and verified handler dispatch.
- Graph HTTP, console and shell identity-bound ingress checks.
- Worker remains fail-closed until authenticated worker broker bootstrap exists.

## Not run / not implemented

Rust compilation, tests, formatting and Clippy were not run because Cargo/Rust tools are unavailable. Live PostgreSQL/MySQL migration and RLS testing, TLS/role qualification, and multi-host replay contention testing were not run because database clients/endpoints are unavailable.

Key overlap rotation and independently distributed trust roots are not implemented. Principal/membership validation is not yet transactionally fenced with protected side effects; KF05 remains a dependency. Several tenant data-plane consumers remain unmigrated, and tenant uploads/downloads/multipart intentionally remain HTTP 501.

See `KF10_INCREMENT_10_TRUSTED_EXECUTION_INGRESS.md` for the detailed trust-chain contract and operational constraints. Machine-readable evidence is in `KF10_INCREMENT_10_QUALIFICATION.json`.
