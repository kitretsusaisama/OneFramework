# Changelog — not carried in this checkout

This file is a **placeholder**. The repository layout that carries the real
changelog is not the layout of this working copy: `kelson_kf23_work` was
assembled from a source bundle, and this document was not part of the copy.

It exists for one reason. `xtask/src/cite_audit.rs` names this path in its
`LEDGER_FILES` constant, and both the citation gate and the repoint scan require
every named subject to be *readable*. A missing file turns a gate that should be
judging citations into a gate reporting an unreadable subject, which hides
whichever citation problem it might otherwise have found.

## What this file is not

- It is **not** a record of releases. There are no entries, because none were
  observed here.
- It is **not** a claim that nothing changed. The absence of an entry means the
  entry was not present in this copy, not that no change occurred.
- It carries no `path:line` citation, deliberately. There is nothing here to
  cite, and a fabricated citation would be worse than no file at all.

## What should replace it

The authoritative changelog from the upstream repository, restored verbatim.
Until then, treat any "what changed in this release" question as unanswered by
this checkout.
