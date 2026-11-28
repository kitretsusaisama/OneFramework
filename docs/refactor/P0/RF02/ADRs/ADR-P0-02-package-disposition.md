# ADR-P0-02 — Package Disposition and Retirement

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Proposed decision

Every workspace member receives exactly one disposition from the existing v2 vocabulary. Proposed dispositions are tracked separately from approvals. A package can be deleted or merged only after source consumers, feature gates, public exports, runtime wiring, schema/data ownership, tests, performance and rollback have been reviewed.

## Migration protocol

Freeze source identity → inventory consumers → choose canonical owner → define compatibility bridge → migrate one consumer group → run conformance and failure tests → update dependency/API registries → deprecate → remove only after expiry and evidence.

## Consequences

No package is removed in this P0 increment. The proposal CSV is not an approval register.
