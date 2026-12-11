# KF19 Distributed Failure Qualification Matrix

**Classification:** Qualification plan and acceptance criteria. This document is not evidence that the scenarios have already executed.

## Mandatory fault matrix

| ID | Injected failure / race | Expected result | Evidence required |
|---|---|---|---|
| F19-01 | Node crashes after KF18 lease commit but before fleet Serving acknowledgement | Lease expires; fleet remains Enrolled; no new traffic after local deadline | DB row timestamps, node restart log, request gate trace |
| F19-02 | Fleet transition commits but response is dropped | Retry with same operation ID and identical payload has no second effect | One event row; stable projection; retry result |
| F19-03 | Same operation ID reused with a different payload | Conflict; no projection/event mutation | Conflict response and unchanged DB rows |
| F19-04 | Member projection is manually corrupted in an isolated test DB | Read, seal and reconciliation fail closed against latest immutable event | Integrity failure and no lease admission |
| F19-05 | Delete/update attempted against append-only event tables | Database rejects mutation | SQL error from immutability trigger |
| F19-06 | Process starts with wrong incarnation for an existing stable node | Enrollment and admission refused | Exact-incarnation mismatch evidence |
| F19-07 | Serving node transitions to Draining while renewal races | DB lock ordering produces either a pre-drain renewal followed by drain, or a rejected renewal; no post-drain renewal | Concurrent transaction trace |
| F19-08 | Drained process restarts without explicit re-enrollment | It remains non-serving | Gate remains blocked; membership epoch unchanged |
| F19-09 | A new expected node is added after seal | Inventory becomes incomplete; acquire/renew and activation commit reject | Digest mismatch and conflict traces |
| F19-10 | New member is enrolled and roster re-attested | Inventory becomes complete; legacy seal stays true; eligible KF19 nodes may acquire leases | `inventory_attested` event + admission evidence |
| F19-11 | KF17 commit races a member transition | Fleet-head row lock serializes the operations; no unsafe cutover | Concurrent transaction test with both commit orders |
| F19-12 | KF17 commit while any incumbent lease is live | Commit refuses, regardless of fleet status | Lease count and rejected commit |
| F19-13 | Host process is SIGKILLed while serving | DB lease remains until expiry; no new renewal; host cannot serve after local deadline on restart | SIGKILL orchestration test |
| F19-14 | Host is paused/suspended beyond lease deadline then resumed | Serving ingress is closed before resumed requests are admitted | Suspend/resume request test |
| F19-15 | DB unavailable during renewal | Existing process uses only its previously granted bounded local deadline; no new lease is inferred | Network fault trace and request rejection |
| F19-16 | DB primary failover / stale replica read | All lease/head/fleet reads remain on authoritative primary semantics; no stale replica used for admission | Failover test and SQL routing trace |
| F19-17 | DB clock moves or skew exceeds configured maximum | Qualification fails; serving deployment remains disabled | Time source measurement and fault injection |
| F19-18 | Legacy binary restarts from stale deployment template after seal | External deployment control detects and blocks it; KF19 does not silently claim fleet completeness | Host image/build audit, orchestrator evidence |
| F19-19 | Roster omits an actual host | Seal must be rejected by external inventory reconciliation before the DB call | Reconciliation report; DB alone cannot detect an unregistered host |
| F19-20 | Membership history has a gap, duplicate epoch or projection/event mismatch | Read and inventory seal fail closed | Corrupt isolated DB fixture and integrity error |

## Automated test commands

From the workspace root after installing the pinned Rust toolchain:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test -p eghil-contracts
cargo test -p eghil-runtime-control --features serving-bridge
cargo test -p eghil-runtime-control --features legacy-serving-bridge
cargo test -p adapters --features postgres --test kf19_serving_fleet_tests -- --ignored
cargo test -p adapters --features mysql --test kf19_serving_fleet_tests -- --ignored
python scripts/kf18_source_guard.py
python scripts/kf19_source_guard.py
```

The DB integration tests require isolated, migrated PostgreSQL/MySQL databases with the configured platform service account. They must not run against production data.

## Acceptance gates

KF19 may be considered source-integrated when:

- contract and adapter static guards pass;
- the workspace compiles with default features and with the explicit legacy test feature;
- PostgreSQL and MySQL migrations apply and rollback in isolated databases;
- both adapters pass the same state-machine and idempotency test matrix;
- all F19-01 through F19-17 tests pass on both supported database adapters;
- the external control plane supplies trustworthy inventory evidence for F19-18 and F19-19;
- an operations owner signs off the migration/rollback policy.

Do not call KF19 production-qualified while any mandatory scenario is unexecuted. The source code cannot prove the completeness of an external fleet inventory or stop an unmanaged machine from running an old binary outside the declared control plane.
