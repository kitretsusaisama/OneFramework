# Corrected target architecture (not carried in this checkout)

This file is a **placeholder**. The corrected-target-architecture document belongs
to the upstream repository layout and was not part of the source bundle this
working copy was assembled from.

It exists because `xtask/src/cite_audit.rs` names this path in its
`LEDGER_FILES` constant. The citation gate requires every named subject to be
readable; a missing subject makes the gate report an unreadable file rather than
the citation drift it exists to find.

## What this file is not

- It is **not** the target architecture. No layer map, crate group or dependency
  rule is stated here, because the real document was not available.
- It is **not** an assertion that the architecture described elsewhere in this
  tree is correct, or complete.
- It carries no `path:line` citation, deliberately. There is nothing here to
  cite, and an invented anchor in a ledger document would defeat the gate that
  reads it.

## Where the real content lives in this checkout

The architecture that *is* present here is recorded in the code and in the
documents that survived the copy: `docs/architecture/`, the acceptance register at
`conformance/acceptance-matrix.csv`, and the ADR set under `docs/architecture/adr/`.
The foundation-layer rules are restated in `docs/rust/11-FOUNDATION-MASTER-SPEC.md`.

## What should replace it

The upstream document, restored verbatim.
