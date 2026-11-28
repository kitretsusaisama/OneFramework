# ADR-P0-04 — Application Composition and Host Lifecycle

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Proposed decision

`framework/keel` is the public builder/facade. `keel-registry` owns manifest discovery, graph validation and canonical plan derivation. `keel-application-host` is the single public process-level host boot wrapper. `keel-lifecycle` owns provider lifecycle ordering and transitions. The facade must not maintain a parallel provider lifecycle.

`crates/application` remains REVIEW_REQUIRED until its application-domain builder/lifecycle is separated from host-process lifecycle or migrated with consumer evidence.

## Acceptance

One supported bootstrap path; manifest discovery is consumed by `prepare()`; malformed or conflicting declarations refuse startup; plan hash and readiness endpoints match; provider rollback and shutdown tests pass.
