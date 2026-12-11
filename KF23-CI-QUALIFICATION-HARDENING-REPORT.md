# KF23 CI qualification hardening

**Date:** 27 November 2026  
**Scope:** Existing KF20 production qualification workflow and KF23 local qualification script.  
**Package policy:** No new Cargo package, workspace member, dependency tuple, or KF milestone.

## Changes

1. Replaced the mutating `cargo fmt --all` workflow step with `cargo fmt --all -- --check`. CI now rejects formatting drift instead of rewriting the checkout before tests.
2. Added `cargo check --locked -p eghil-runtime-control --features encrypted-artifacts --all-targets` so the actual KF23 encrypted-artifact service core and its test targets are compiled.
3. Added `cargo test --locked -p eghil-runtime-control --features encrypted-artifacts` so the key-agent capability/service unit tests are executed. The previous `fleet-trust-enforcement` test invocation did not enable the `encrypted-artifacts` module.
4. Added Clippy for `eghil-runtime-control` with `encrypted-artifacts` and `-D warnings`.
5. Added an explicit pinned `pytest==9.2.0` install and `python -m pytest -q scripts/tests/test_kf23*.py`. The existing KF23 source regressions use top-level pytest test functions; the generic `unittest discover` command did not collect those functions.
6. Updated workflow path filters so changes to KF23 source guards and tests invoke the qualification workflow.
7. Updated `scripts/kf23_qualification.sh` to include the same encrypted-artifact compile/test/Clippy gates.
8. Extended `scripts/kf23_source_guard.py` and added `test_kf23_qualification_workflow.py` to prevent regression of these CI requirements.

## Local verification

| Check | Result |
|---|---:|
| KF23 pytest source regressions | 33/33 passed |
| Workflow-specific unittest tests | 6/6 passed |
| KF23 static source invariants | 130 passed |
| GitHub Actions workflow YAML parse | Passed |
| Workflow structure assertions | Passed |
| `bash -n scripts/kf23_qualification.sh` | Passed |
| Python bytecode validation | Passed |
| Cargo manifest paths | 102 unchanged |
| Workspace members | 79 unchanged |
| Locked package/version tuples | 475 unchanged |
| TOML parse count | 173 |
| New Cargo packages / KF milestone IDs | 0 / 0 |

## Qualification limits

This environment has no `cargo`, `rustc`, `rustfmt`, `psql`, `mysql`, Docker, or Podman executable. Consequently, this pass did **not** compile or execute Rust code and did **not** apply or exercise SQL against PostgreSQL/MySQL. The actual runtime gates are now explicit in `.github/workflows/kf20-production-qualification.yml`; their result must be taken from a successful CI run, not inferred from YAML parsing or source guards.

External qualification still remains open: RFC 9180 known-answer tests against a real provider, HSM/TEE/TPM-backed key storage, production mTLS listener, process/database fault injection, hardware qualification, load/chaos and deployment drills.
