# KELSON — Documentation

This is the complete, code-derived documentation set for the KELSON application
platform. It is organised by **what you are trying to do**, not by internal
milestone names.

| If you want to… | Read |
|---|---|
| Install Kelson and get something running in ten minutes | [`00-install.md`](00-install.md) |
| Understand the architecture from the ground up | [`01-learn/`](01-learn/README.md) |
| Look up a specific type, port, crate or command | [`02-reference/`](02-reference/README.md) |
| Operate, deploy, or recover a running system | [`03-operate/`](03-operate/README.md) |

## The three layers

```
01-learn/      concept → component → data flow. Read in order.
02-reference/  exhaustive lookups. Read by jumping.
03-operate/    deploy, monitor, recover, upgrade.
```

## Where the truth lives

Every statement in this set is meant to be checkable against the tree. When a
doc and the code disagree, **the code is right** — please fix the doc.

Two gates keep docs honest and are expected to pass:

```bash
cargo run -p xtask -- docs-test      # every fenced rust,doc-test block compiles & runs
cargo run -p xtask -- claims         # every claim reference in docs resolves to real evidence
```

## Historical material

The documentation that preceded this set is preserved untouched at
[`_archive/`](_archive/). It contains audit evidence (Laravel parity audits,
defect logs, raw command output) and architecture decision records that are
**not derivable from the code** and must not be treated as stale copies of the
material here. If you need an ADR, a compliance CSV, or a historical audit,
look in `_archive/`.

## Conventions used throughout

- `path/to/file.rs:NN` — a clickable citation into the source.
- `$ kelson …` — a shell command; on Windows use PowerShell syntax unless a
  block says `bash`.
- Commands are shown with the exact invocation that this repository supports.
  `kelson` is the product CLI; `cargo xtask` is the repository's own gate
  runner; `just` wraps both.
