# 20 — Architecture verification (not carried in this checkout)

This file is a **placeholder**. The architecture-verification ledger belongs to
the upstream repository layout and was not part of the source bundle this working
copy was assembled from.

It exists because `xtask/src/cite_audit.rs` names this path in its
`LEDGER_FILES` constant. The citation gate requires every named subject to be
readable; a missing subject makes the gate report an unreadable file rather than
the citation drift it was built to find.

## What this file is not

- It is **not** the verification ledger. No claim of the form "X is enforced at
  `path:123`" is made here, because no such claim could be checked from this
  copy.
- It is **not** evidence that the architecture is verified, or that it is not.
- It carries no `path:line` citation, deliberately. A fabricated citation in a
  file whose entire purpose is auditable citation would be the worst possible
  content for it.

## What should replace it

The upstream verification document, restored verbatim, whose citations
`cargo xtask cite-audit` can then actually judge. The rules that gate applies —
that a citation resolves, and that the span it names says what the citing clause
claims — are described in `xtask/src/cite_audit.rs` itself.
