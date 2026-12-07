# ADR-P0-05 — Operation Runtime and Serving Runtime Authority

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Proposed decision

Distinguish operation execution from request serving. `platform/keel-engine` is the candidate operation execution engine. `crates/runtime` is the candidate serving/request/generation runtime. `keel-lifecycle` owns provider lifecycle. `keel-application-host` owns process-level boot. These roles may be separate crates, but no capability may have two independent state authorities.

## Acceptance

One operation execution contract; one serving request path; explicit generation pinning; one process lifecycle authority; source-level and runtime conformance proving the split.
