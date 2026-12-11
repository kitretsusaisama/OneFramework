---
doc_id: KELSON-SEC-002
title: "DX-001 08 — Security Gap Analysis"
document_type: audit-report
domain: security

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - security
  - engineering
  - architecture

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs: []
related_specs: []
related_packages:
  - kelson-cli
  - keel
related_requirements:
  - RFC-DX-001
related_tests: []
related_evidence:
  - conformance/threat-control-test-map.csv
  - conformance/evidence/security.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 08 — Security Gap Analysis

Scoped to what RFC-DX-001 §15 puts in the developer-experience surface: the CLI,
the generator, the facade and the release path. It deliberately does not
re-audit the kernel's tenant isolation, which is a separate programme and is
`BLOCKED` here in any case.

## Findings, ranked by how much they cost a developer

### S-1 — `kelson release:inspect` reports a passing verification it never performed {severity: high}

```rust
pub fn cmd_release_inspect(_app_dir: &Path, _manifest_file: &str) -> CliOutput<serde_json::Value> {
    CliOutput::ok("release:inspect", true, json!({
        "status": "APPROVED",
        "verified_signatures": 2,
        "trust_root_valid": true,
        …
    }))
}
```

It never opens the file. Any filename — including one that does not exist —
returns `APPROVED` with two "verified signatures". A release engineer who trusts
this tool would ship an unverified artifact believing it had been checked.

This is the most dangerous single function in the developer surface. It is not a
missing feature; it is a false attestation about supply-chain integrity, which
RFC §64 prohibition 20 names directly.

**Mitigation in flight:** the command must open, parse and verify, or exit
non-zero with a diagnostic. Never a constant.

### S-2 — `kelson new` escapes its target directory {severity: high}

`target_dir = cwd.join(app_id)` with no validation of `app_id`. Measured:
`kelson new ../EVIL` wrote 10 files into a directory outside the target. On a
path that traverses further, or on a case-insensitive Windows filesystem, a
crafted name can overwrite files elsewhere.

Related, same function: no destination check. `fs::write` truncates, so re-running
`kelson new` over an existing project silently destroys edits. Measured by
modifying a generated `README.md` and re-running.

**Mitigation in flight:** RFC §9.2 name validation, canonicalised containment
check, `--force` for intentional overwrite, refusal when the directory holds a
foreign `Cargo.toml`.

### S-3 — The generated project inherits no security posture from the framework {severity: medium}

The scaffold has no KELSON dependency, so it receives none of the framework's
security defaults: no `SecurityHeaders`, no `CsrfGuard`, no session policy, no
policy engine, no tenant scope. A developer who starts from `kelson new` and
adds auth gets whatever Axum's defaults are, not the framework's.

`docs/API-STABILITY.md`'s facade lists `CsrfGuard` and `SecurityHeaders` as
public surface. They are unreachable from the generated application.

### S-4 — Generated `.env.example` invites a weak key {severity: medium}

```
APP_KEY=change-me-to-a-32-byte-minimum-key
```

The string is 37 characters, so it *passes* a length check while being a known
public value. A length-only guard does not distinguish it from a real key. The
example should be obviously non-functional (e.g. a clearly-marked placeholder
that fails a "not the placeholder" check), and the framework should refuse to
boot with it in a production profile.

The framework's session/cookie guards do enforce a 32-byte floor — that part is
sound. The gap is that the floor is not enough.

### S-5 — `redact_json_secrets` is a keyword heuristic {severity: low, but load-bearing}

`config:show` redacts a value when its **key** contains `secret`, `password`,
`key`, `token` or `credential`. That catches the obvious cases and misses
`auth: { signer: "…" }`, `db: { dsn: "postgres://user:pw@…" }`, or any secret
stored under an innocuous name. It also over-redacts: a key named `keyboard`
becomes `[REDACTED]`.

It is a reasonable defensive filter and it is honestly a heuristic. It should not
be described as complete secret redaction.

### S-6 — Path traversal guard exists for generators but not for `new` {severity: low}

`write_artifact_safe` (used by `make:agent`/`make:tool`/`make:mcp`) does reject
`..` components and is tested. `kelson new` does not use it. The guard exists and
is simply not applied at the one call site that needs it most.

## What is genuinely good

Worth stating, because the report would otherwise read as uniformly negative:

- **No hardcoded production credentials.** The `trust/release-signing.toml` and
  `.production.example.toml` files are clearly examples; no key material is
  committed.
- **Signature verification is real where it is implemented.**
  `cmd_release_verify` loads a real `TrustRoot`, parses an `InstallManifest` and
  calls `verify_install_release`. It is untested, but it is not fabricated.
- **The 32-byte key floors are enforced, not documented.** When the test harness
  used an 11-byte session secret, the guard rejected it and the fix was to supply
  a proper fixture key — not to weaken the guard. That is the correct instinct and
  it is recorded in `docs/documentation-audit/build-evidence.md` §2.
- **`conformance/threat-control-test-map.csv` enumerates 13 threats with a control
  and a test binding for each.** The map is honest: every row's status is
  `NOT RUN`.

## Supply chain

| Control | Present | Ever executed here |
|---|---|---|
| `deny.toml` (advisories, licenses, bans, sources) | yes | **no** |
| `deps-policy.toml` per-crate allowlists | yes | **no** — and stale for `kelson-cli` before this session |
| `deps-duplicates.toml` | yes | **no** |
| `tools/ci/secret-scan.sh` | yes | **no** |
| SBOM (`xtask sbom`) | generator only | **no** |
| Provenance (`xtask provenance`) | generator only | **no** |
| Artifact signing | `trust/release-signing.toml` only | **never** |

Every entry in the right column is `NOT_RUN`. The controls exist as code and
policy; none of them produced a result in this session, and the inventory records
them accordingly rather than as passing.

## Findings this environment could not test

Named so they are not mistaken for clean:

- Cross-tenant access (needs a live database with RLS)
- Authentication/authorization bypass (needs a running application with identity)
- Archive extraction traversal (no archive has been produced)
- Malformed module manifest rejection (unit tests exist; not run)
- WASM sandbox escape (no host-side runtime available)

## Status

`SOURCE_PRESENT`. S-1 and S-2 are `MEASURED` by execution. S-3 and S-4 are
`MEASURED` from the generated files. S-5 is `SOURCE_READ`. Nothing in this page
is a pentest result; it is a review of the developer surface.
