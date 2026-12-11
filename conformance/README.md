# `conformance/` — the evidence spine

This directory is where a **claim** about the build becomes an **artifact a
reader can re-derive**. Nothing here is a substitute for a green run: the files
are the record of one, and the gate that reads them is what makes the
distinction observable.

Three kinds of file live here, and they are not interchangeable:

| Kind | Shape | Read by |
| --- | --- | --- |
| The register | `acceptance-matrix.csv`, `exceptions.toml` | `cargo xtask gates`, `cargo xtask gate-bundle` |
| Lane reports | `clean-machine.md`, `doc-test.md`, `ai-gate.md`, … | `cargo xtask gate-bundle`, a human reviewer |
| Bound records | `evidence/<GATE-ID>.json` | anyone re-checking a row |

A **lane report** is written by the lane itself — `cargo xtask sdk-clean-machine`
writes `clean-machine.md`, `cargo xtask docs-test` writes `doc-test.md` — and it
carries a `Result:` verdict. A **bound record** is
`cargo xtask gate-bundle --apply` copying that verdict, the report's SHA-256,
the gate-definition digest and the run identity (commit, dirty flag,
`Cargo.lock` digest, tool, host triple) into one JSON document. The bundler
never edits `acceptance-matrix.csv`: a tool that flipped the register it also
certifies would let a green run redefine what "accepted" means.

## Verdicts are a closed vocabulary

`cargo xtask gate-bundle` reads exactly one line shaped `Result:` per report —
`Result: **PASS**` and `## Result: PASS` are both accepted — and only the
canonical words, mapped as:

| Written | Bound as |
| --- | --- |
| `PASS`, `PASSED`, `GREEN` | `PASS` |
| `FAIL`, `FAILED`, `RED` | `FAIL` |
| `NOT-RUN`, `NOTRUN` | `NOT-RUN` |
| `BLOCKED` | `BLOCKED` |
| anything else | no verdict — `GATE-BUNDLE-NO-VERDICT` |

A table header cell named `Result` and prose like `Results (2026-10-31): …` are
**not** verdicts. Absence is reported as a refusal rather than assumed green.

## What is in here today, stated honestly

The nine lane reports under this directory — the W21/W22 notes
(`abi-negotiation.md`, `overload-report.md`, `swap-drain.md`,
`registry-refusal.md`) and the W23 reports (`clean-machine.md`, `doc-test.md`,
`codemod-run.md`, `verification-log.md`, `ai-gate.md`) — are **not green on this
candidate**. None of them was executed here: there is no CI runner, no live
service, and no staged fused package. Each one states that in its own words.

None of the nine carries a `Result:` line, and that is deliberate rather than an
omission. `cargo xtask gate-bundle` binds a row only to a verdict a lane's own
run wrote, so a hand-written verdict would be a fabrication it then reports as
evidence. Both shapes are refused, and the refusal is the correct answer — a
lane that did not run produces no evidence:

- a report with no verdict line refuses with `GATE-BUNDLE-NO-VERDICT`;
- a report that did state `NOT-RUN` would refuse with `GATE-BUNDLE-RED`, since
  only `PASS` binds.

That is why the committed `conformance/evidence/SDK-00*.json` records name a
commit and a report digest that no longer match the files beside them. Re-running
the lanes is what restores the chain; editing a report into a pass is not, and a
`PASS` line here would be a false claim about a run that never happened.

## Namespace hygiene: gates, findings, diagnostics

Three identifier namespaces share this tree and they are **not** the same
namespace:

1. **Acceptance gates** — `PREFIX-NNN`, declared in
   `conformance/acceptance-matrix.csv` and policed by `cargo xtask gates`
   against a closed prefix set (`ARCH`, `AUTO`, `DATA`, `DEV`, `EXT`, `GEN`,
   `GOV`, `HOST`, `HTTP`, `OBS`, `OPS`, `PERF`, `PLAN`, `REL`, `RES`, `RUN`,
   `SDK`, `SEC`, `TEN`).
2. **Audit findings** — `MNC-###`, `DG-###`, `KFA-###`, `KEEL-###`. These name a
   finding in an audit report, not a row the build blocks on.
3. **Analyzer diagnostics** — the codes `kelson check` and `cargo xtask
   dep-rules` emit: `DEP-001`, `AUTH-011`, `CONC-004`, `MOD-002`, `MIG-003`,
   `SCOPE-005`, `DELTA-001`. Their families are published in
   `docs/rust/11-FOUNDATION-MASTER-SPEC.md` §14.

### The namespace re-point (ADR 0023)

There was once a real collision: **`SEC-001`** named both an acceptance gate
(the row about row-level security on tenant tables) and an audit finding, and
**`ARCH-001`** named both an acceptance gate and an analyzer diagnostic ("a
controller directly accesses persistence"). One string, two registers, and a
pool guard that read the diagnostic's closure as the build-isolation gate's
closure — the exact failure ADR 0023 exists to prevent. The decision, recorded
as **ADR 0023**, was to keep `PREFIX-NNN` as the gate namespace's shape and move
the other two onto shapes it cannot match:

| Old identifier | Collided with | Re-pointed to | Where it lives now |
| --- | --- | --- | --- |
| `SEC-001` (finding) | the `SEC-001` gate row | `MNC-010` | the RLS finding: an unset `kelson.tenant_id` GUC must match nothing |
| `SEC-002` (finding) | the `SEC-002` gate row | `MNC-010`'s sibling finding | the `unsafe`-site inventory finding |
| `ARCH-001` (diagnostic) | the `ARCH-001` gate row | `DEP-001` | the analyzer's "controller directly accesses persistence" diagnostic |

So the strings `SEC-001` and `ARCH-001` still appear in this tree — they are
live **gate** IDs — but neither is a finding code or a diagnostic any more.
`SEC-001` as a *finding* is `MNC-010`; `ARCH-001` as a *diagnostic* is
`DEP-001`. Nothing was deleted, because a reader who meets the old string in an
old report needs to be able to find out where it went.

`cargo xtask gates` holds the boundary in three ways, all in
`xtask/src/matrix.rs`:

- a diagnostic family may not be a declared gate prefix;
- a gate-shaped token in a **code block** of the foundation spec may not wear a
  declared gate prefix (the spec's prose is left alone — citing a gate there is
  the point of having a register);
- this file must keep the record above, and must keep the still-open `KEEL-`
  references listed below. A test refuses their silent removal, because a
  re-point that nobody wrote down is indistinguishable from an identifier that
  was never claimed.

### Still open: the `KEEL-` dangling references

The `KEEL-###` family is the one that was **not** re-pointed. It appears in
source comments and SQL migration headers across the tree —
`KEEL-004` (the five rollback dimensions in `keel-deployment`), `KEEL-005`
(job payload schema versioning), `KEEL-006` (event idempotency),
`KEEL-007` (the guest capability profile), and `KEEL-001` in the
target-architecture documents — but no `KEEL-###` row is registered in
`conformance/acceptance-matrix.csv`, and the target-architecture document that
would define the family is not in this checkout. They are recorded here as
**open**, not deleted: a code comment that cites a requirement nobody can
resolve is a finding about the documentation, and erasing the citation would
hide it.

## Running the gates that read this directory

```bash
cargo xtask gates                 # register integrity + the namespace boundary
cargo xtask gate-bundle --list    # which row each lane report is evidence for
cargo xtask cite-audit --ledger   # every `path:line` here must resolve and agree
```

`conformance/**/*.md` is a ledger subject for `cargo xtask cite-audit` (ADR 0022
§6), so a `path:line` citation written in this directory is checked like one
written in `CHANGELOG.md`. These reports deliberately carry none: a lane report
describes a run, and a run is identified by its commit and digests, not by a
line number in a file that moves.
