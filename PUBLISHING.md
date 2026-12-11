# Publishing — not carried in this checkout

This file is a **placeholder**. The release and publishing runbook belongs to the
upstream repository layout and was not part of the source bundle this working copy
was assembled from.

It exists because `xtask/src/cite_audit.rs` names this path in its
`LEDGER_FILES` constant. Both the citation gate and the repoint scan require each
named subject to be readable; a missing file makes the gate report an unreadable
subject instead of judging the citations it exists to judge.

## What this file is not

- It is **not** the release procedure. No steps are described here, because the
  procedure was not available to describe.
- It is **not** an assertion that the release process is documented elsewhere.
- It contains no `path:line` citation, deliberately: there is nothing here to
  cite.

## What should replace it

The upstream `PUBLISHING.md`, restored verbatim. The publish path it documents is
driven by `cargo xtask publish`, which walks the workspace in dependency order —
but that command's contract is described in the tree, not in this placeholder.
