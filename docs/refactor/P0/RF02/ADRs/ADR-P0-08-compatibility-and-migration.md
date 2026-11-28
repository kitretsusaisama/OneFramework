# ADR-P0-08 — Compatibility and Controlled Migration

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Proposed decision

Refactor in-place using canonical contracts and compatibility bridges. Do not rewrite working KF13–KF23 implementations merely to fit a new directory layout. Every migration preserves externally observable behavior, durable state semantics, audit evidence, cryptographic verification, tenant isolation and recovery guarantees.

## Acceptance

Old/new conformance fixtures pass; schema migrations are reversible or have a documented forward-recovery plan; no old implementation is removed before all consumers and supported upgrade paths pass.
