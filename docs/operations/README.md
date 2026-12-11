---
doc_id: EGHIL-OPS-001
title: Operations and SRE Index
document_type: index
domain: operations

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - operations
  - engineering
  - security

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/registry/runbooks.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Operations and SRE Index

How to deploy, run, observe and recover a EGHIL service â€” and what is honestly
not yet known about doing so.

## 1. The operator's starting position

| Requirement | State |
|---|---|
| Deployment procedure | Exists as narrative (`docs/handbook/14-operations-and-deployment.md`), pre-standard |
| Health and readiness endpoints | Present in `examples/eghil-host-demo` |
| SLOs / SLIs defined | **None recorded** |
| Monitoring configured | **None recorded** |
| Alerting rules | **None recorded** |
| Backup procedure | **None recorded** |
| Restore procedure tested | **No** |
| 18 operational runbooks | Present, all `owner: UNASSIGNED`, all `status: NOT_RUN` |

## 2. The runbook problem

`docs/registry/runbooks.json` lists 18 procedures covering outbox/inbox,
coordination, approvals, event waits, operator recovery, saga compensation,
timers, workflow dispatch, release signing, key rotation and TPM2 operation.

Every one carries:

- `owner: UNASSIGNED`
- `verified_commit: ""`
- `status: NOT_RUN`

A runbook nobody has executed is a **hypothesis about recovery**. The first
person to follow it during an incident is running an untested procedure on a
production system. That is the single most dangerous operational gap in this
project, and it is entirely closable: each procedure can be rehearsed against a
staging environment.

## 3. Deployment shape

From `Dockerfile`, `docker-compose.yml`, `docker-compose.test.yml` and
`install/`:

| Concern | Present |
|---|---|
| Container build | `Dockerfile` |
| Service composition | `docker-compose.yml` |
| Test dependency set | `docker-compose.test.yml` |
| Installer | `install/` with `install/tests/run.sh` |

`just dev` runs `docker compose up -d` then `cargo run -p eghil-host-demo`.

## 4. Health and readiness

The demo host serves health and readiness endpoints
(`examples/eghil-host-demo`). What an operator needs and what is not documented:

- What readiness actually checks â€” a process that answers `/health` while its
  database pool is exhausted reports healthy and is not.
- Whether readiness is removed from the load balancer **before** drain begins.
- Whether a draining process still answers readiness.

Getting the last two wrong produces 502s during every deployment.

## 5. Mandatory pre-production checks

These follow from the rest of this documentation set. Each is a statement that
the tree does not currently support:

1. **Authorize the first build.** No build has been recorded.
2. **Qualify the database.** Both engines are `NOT_RUN`; MySQL tenant coverage
   is 11 of 64 relations.
3. **Provision grants.** Authorization is default-deny; an empty grant table
   denies everything.
4. **Provision secrets.** A fresh clone has no app key.
5. **Use `sslmode=verify-full`.** Recorded as required for production database
   URLs.
6. **Confirm a fail-closed start.** Start once with a required key missing and
   observe the refusal.
7. **Rehearse one runbook.** Pick the highest-likelihood incident and run it in
   staging.

Until 1, 2 and 3 are done, a production deployment cannot be supported.

## 6. Failure modes an operator will actually meet

| Symptom | Likely cause | Runbook |
|---|---|---|
| Everything denied | Grants not provisioned (default-deny) | Provision grants |
| Process will not start | Missing secret or configuration key | Configuration Â§4 |
| Requests 501 | Trusted ingress has not supplied a verified tenant storage handle | `README.md` Â§KF10 |
| Worker does nothing | `JobClaimBroker` bootstrap not configured; worker fails closed | `docs/runbooks/KF06_WORKFLOW_JOB_WORKER.md` |
| Outbox backlog grows | Publisher stalled | `KF04_OUTBOX_INBOX_OPERATIONS` |
| Workflow stuck | Approval, timer or event-wait pending | `KF06_*` runbooks |

The "requests 501" row is worth internalising: it is a designed fail-closed
behaviour, not a bug. A deployment missing trusted ingress is supposed to return
501 rather than serve unscoped tenant data.

## 7. Observability

`eghil-logging`, `eghil-metrics`, `eghil-tracing`, `eghil-telemetry` and
`eghil-audit` exist. `crates/application/src/lifecycle/contract.rs` names the
drain ceiling.

**Not established:** what is actually emitted, in what format, at which level,
and whether lifecycle transitions produce an event an operator can alert on.

## 8. Disaster recovery

No backup procedure, restore procedure, RPO or RTO is recorded anywhere in this
tree. For a platform claiming enterprise positioning, that is a gap that should
be closed before any production use â€” and it cannot be closed by documentation
alone, because a restore procedure is only real once it has been executed.

## 9. Known limitations

1. No SLOs, SLIs or error budgets.
2. No monitoring or alerting configuration.
3. No backup or restore procedure.
4. 18 runbooks, zero executed, zero owned.
5. `docs/operations/KF18â€“KF22` documents exist but predate the standard and
   record qualification matrices that were not run.

## 10. Open risks

| Risk | Severity |
|---|---|
| No tested recovery procedure | **Critical** |
| No backup or restore | **Critical** |
| No SLOs, so "is it healthy" has no definition | High |
| No owner for any runbook | High |

## 11. Pages in this directory

| Page | Status |
|---|---|
| This index | authored |
| Deployment guide | gap â€” see `docs/handbook/14-operations-and-deployment.md` (pre-standard) |
| SLO and capacity planning | gap |
| Backup and restore | gap |
| Incident management | gap |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Index authored at `7bf91e3`; 18 runbooks registered as NOT_RUN |
