# 18. Engineering milestones KF00–KF23

This map explains the engineering workstream labels referenced by the repository. It is a navigation summary, not an acceptance certificate. Status can change; consult the linked current report and test evidence before relying on any milestone.

| Milestone | Workstream area | Principal current references | Status/evidence caution |
|---|---|---|---|
| KF00 | Repository integrity and evidence reset | `docs/engineering/KF00-REPOSITORY-INTEGRITY.md`, `scripts/kf00_repo_audit.py` | Current checkout preflight passed; Cargo/Git missing in this environment |
| KF01 | Architecture governance and dependency policy | `docs/engineering/KF01-ARCHITECTURE-GOVERNANCE.md`, `deps-policy.toml`, `automation/eghil-analyzer` | Current preflight blocked; ownership/canonicality and dependency dispositions remain open |
| KF02 | Durable job claims and fenced execution | `docs/engineering/KF02-JOB-CLAIM-FENCING.md` and continuations | Review current worker bootstrap and durable claim evidence; do not infer production worker readiness |
| KF03 | Durable job lease renewal and heartbeat | `docs/engineering/KF03_DURABLE_JOB_LEASE_RENEWAL.md` and CONT records | Source includes renewal/lease work; live DB/concurrency/worker qualification required |
| KF04 | Transactional outbox relay and inbox correctness | `docs/engineering/KF04_CONT02_OUTBOX_CORRECTNESS.md`, `KF04_FINAL_ACCEPTANCE.md`, runbooks | Verify delivery certainty, inbox idempotency and actual database/broker tests |
| KF05 | Distributed coordination and fenced locks | `docs/engineering/KF05_DISTRIBUTED_COORDINATION.md` | Review fencing semantics, Redis/DB adapter behavior and failover qualification |
| KF06 | Durable workflow runtime and saga orchestration | `docs/engineering/KF06_DURABLE_WORKFLOW_RUNTIME.md`, CONT runbooks | Significant source path exists; recovery/compensation/worker integration needs full acceptance evidence |
| KF07 | KF20 implementation master plan / cross-system hardening | `docs/engineering/KF07_KF20_IMPLEMENTATION_MASTER_PLAN.md` | Planning and cross-phase roadmap; not a single independent feature acceptance |
| KF08 | Persistence, dialects, migrations, query engine and ORM | `docs/engineering/KF08_REPAIR_AND_CLOSURE_2026-11-22.md`, `BACKLOG.md` | Backlog still records work to acceptance; verify current DB drivers and migration evidence |
| KF09 | Identity, authentication, sessions and delegated authority | `docs/engineering/KF09_IDENTITY_AUTH_DELEGATION_CLOSURE.md` | Source hardening exists; verify production IdP, session/revocation and delegated grant paths |
| KF10 | Tenant authority, isolation and lifecycle | `docs/engineering/KF10_TENANT_AUTHORITY_ISOLATION_LIFECYCLE.md`, README, increment reports | Explicitly not accepted; MySQL consumer migration and production worker bootstrap gaps remain |
| KF11 | HTTP/API ingress and transactional idempotency | `docs/engineering/KF11_HTTP_API_INGRESS_IMPLEMENTATION.md`, migrations | Source exists; full API governance/BOLA-BFLA coverage remains called out under KF23.16 |
| KF12 | Infrastructure capability contracts and adapter ecosystem | `docs/engineering/KF12_INFRASTRUCTURE_CAPABILITY_CONTRACTS.md`, backlog | Contracts and adapters are not equal to provider qualification |
| KF13 | Durable events, jobs, scheduler, workflows and sagas | `docs/engineering/KF13_FULL_13_01_TO_13_07_IMPLEMENTATION.md`, continuation reports | Implementation source exists; Rust/DB runtime qualification must be checked |
| KF14 | AI agents, tool governance, retrieval and model execution | KF07/KF20 master plan §KF14; `platform/eghil-agents`, `eghil-tools`, `eghil-client`, `eghil-mcp` | Execution status JSON says `NOT_ACCEPTED`; local single-flight hardening is not durable cross-process governance |
| KF15 | Release trust, installation and channel governance | `docs/engineering/KF15_RELEASE_TRUST_INSTALLATION_IMPLEMENTATION.md`, `runbooks/release/` | Source candidate exists; release/install signatures, host execution and rollback need qualification |
| KF16 | Control plane, fleet governance and infrastructure orchestration | KF07/KF20 master plan §KF16; `crates/control`, `platform/eghil-runtime-control` | Execution status JSON says `NOT_ACCEPTED`; multi-node reconciliation, fencing, DR and rollout proof remain |
| KF17 | Durable runtime activation authority | `docs/KF17-DURABLE-RUNTIME-ACTIVATION-AUTHORITY.md` | Architectural/source increment; use current KF18+ dependency and qualification reports |
| KF18 | Distributed serving activation | `docs/architecture/KF18-DISTRIBUTED-SERVING-ACTIVATION.md`, `docs/operations/KF18-*` | Source increment, not production-qualified per architecture record |
| KF19 | Fleet membership and legacy retirement | `docs/architecture/KF19-FLEET-MEMBERSHIP-AND-LEGACY-RETIREMENT.md`, `docs/operations/KF19-*` | Source increment; distributed failure qualification outstanding in report |
| KF20 | Production qualification and fleet trust enforcement | `docs/architecture/KF20-PRODUCTION-QUALIFICATION-AND-FLEET-TRUST.md`, `docs/operations/KF20-*` | Trust source exists; provider-specific and production host trust evidence has explicit gaps |
| KF21 | Native evidence broker and provenance | `docs/architecture/KF21-NATIVE-EVIDENCE-BROKER-AND-PROVENANCE.md`, `docs/operations/KF21-*` | Generic broker/provenance source; native provider verifiers and KMS/HSM integration remain external qualification work |
| KF22 | TPM 2.0 hardware root of trust | `docs/architecture/KF22-TPM2-HARDWARE-ROOT-OF-TRUST.md`, `docs/operations/KF22-*` | TPM verifier/qualification scripts exist; physical TPM fleet and approved hardware evidence required |
| KF23 | Encrypted artifacts, release-key authorization and key-agent | `KF23-IMPLEMENTATION-STATUS.md`, `KF23-HPKE-KEY-AGENT-PROTOCOL.md`, `21-kf23-encrypted-artifacts.md` | Partial source candidate; HPKE provider/HSM, loader/hot activation, database and adversarial qualification remain incomplete |

## 18.1 How milestones relate

The milestones are not independent vertical features. Durable jobs depend on execution, identity, coordination, persistence and adapters. Workflows depend on durable jobs, events, locks/fencing and recovery. Tenant isolation affects every data path, worker and cache. Runtime activation depends on release trust, fleet membership, attestation and observed-state reconciliation. KF23 encrypted runtime artifacts depend on KF20/KF21/KF22 trust evidence and the activation/runtime generation model.

## 18.2 Do not infer acceptance from a milestone number

A milestone number, implementation report or “all” checklist does not imply acceptance. Acceptance requires the defined invariants, implementation in the current tree, test execution on supported environments, operator runbooks, security review and retained evidence. The current `BACKLOG.md` and phase-specific reports remain authoritative for unfinished work.
