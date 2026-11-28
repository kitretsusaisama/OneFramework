# KF-02 CONT-03B — Brokered Claim Execution Encapsulation

## Change

`BrokeredJobClaim` now exposes a consuming `execute` operation. It passes the claim's exact job snapshot and its broker-issued `SignedExecutionContextV2` directly to `JobEngineRunner::run_claimed_attested`. The signed context is no longer returned through a public `into_parts` accessor. On successful execution, the method returns the durable job snapshot together with the engine outcome so the caller can use the original claim generation and owner for a fenced terminal mutation.

## Security effect

This narrows accidental token/job mix-up at the broker API boundary. A caller cannot use the public brokered-claim API to extract a token and deliberately pair it with another job. Engine-side signature verification and full durable-job application-binding verification remain mandatory.

## Explicit limitations

- This is API encapsulation, not a complete signer-authority lockdown. `JobEngineRunner::new_with_context_issuer` and legacy `run_claimed` / `run_claimed_with_snapshot` signer paths still exist and must be removed in a subsequent migration.
- `run_claimed_attested` remains public for existing host integrations; the type system does not yet enforce that only a `BrokeredJobClaim` can reach it.
- Broker failures after the store claim can still leave a running claim until lease recovery; fenced compensation is a separate follow-up.
- Rust compilation and Rust tests were not run in this environment because `cargo` / `rustc` are unavailable.

## Verification

The Python contract guard now checks that `BrokeredJobClaim::execute` consumes the claim, forwards the contained signed context with the contained job, and that no public `into_parts` accessor remains. This is a source-contract check, not a substitute for Rust compile-time or runtime tests.
