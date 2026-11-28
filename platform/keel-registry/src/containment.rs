//! Manifest path containment — the **SEC-003** / threat **T3** rule
//! (ADR 0029 §4).
//!
//! Anything a *file in the deployed tree* names is input, not trust. The
//! package index (`packages.toml`) is operator-authored, and an operator who
//! typos `/etc/cron.d` or `../../secrets` into a `path` field does not have to be
//! malicious for the platform to read the wrong directory — the point of the gate
//! is that *being authored is not the same as being inside*.
//!
//! The rule has two halves, and the second is the one a lexical check cannot do:
//!
//! 1. **lexically inside** — relative, no absolute or drive-prefixed form, and no
//!    `..`. A `.` component is *not* refused: it names the directory it sits in,
//!    so the path is rebuilt from the plain components and `./pkg` and `pkg/./x`
//!    both resolve as `pkg` and `pkg/x`. That normalisation is why the index ends
//!    up storing one canonical spelling even when the operator typed another;
//! 2. **canonically inside** — the deepest existing ancestor is resolved
//!    (`std::fs::canonicalize`, which follows symlinks on Unix and both symlinks
//!    and directory junctions on Windows) and must sit under the resolved root.
//!    The root is resolved first, so a link placed *above* the entry — a
//!    workspace that is itself a link out of where the operator thinks it is —
//!    is measured from the same baseline the candidate is.
//!
//! The base is always the root the caller passed: **the root is the allowlist.**
//! An adopter who genuinely keeps packages in another directory points `kelson`
//! at that directory as the root; the index no longer gets to choose, and the
//! refusal says so. A link that stays inside the root is legal — the rule is
//! containment, not "no links".
//!
//! This reverses the contract the registry documented before W15 ("relative
//! paths resolve against the workspace root; absolute paths are used as-is"),
//! which is what ADR 0029 records. The resolvers in [`crate::packages`] are the
//! only place a manifest path became a filesystem path, and they now return
//! `Result`, so a caller that ignores the verdict stops compiling rather than
//! keeping the hole.

use std::path::{Component, Path, PathBuf};

/// The diagnostic every refusal wears. Free-form, not a gate prefix (ADR 0023):
/// `SEC-003` stays the gate's name and this stays the finding's.
pub const REGISTRY_PATH_CODE: &str = "REGISTRY-PATH-ESCAPES-ROOT";

/// Resolve `raw` — a path a manifest supplied — inside `root`, or refuse.
///
/// The returned path is the joined one, not the canonicalised one: callers open
/// it with the ordinary APIs and keep ordinary error messages, while the verdict
/// here is about what those opens will actually reach.
pub fn resolve_contained(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let refused = |reason: &str| {
        format!(
            "{REGISTRY_PATH_CODE}: {raw:?} resolves outside the workspace root {}: {reason}",
            root.display()
        )
    };
    if raw.trim().is_empty() {
        return Err(refused("the path is empty"));
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(refused(
            "an absolute index path is refused: the workspace root is the only base, so point \
             kelson at that directory as the root instead",
        ));
    }
    let mut rel = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => rel.push(part),
            // `.` is not a way out: it names the directory it sits in, and
            // `Path::components` already folds the interior ones away. Dropping
            // it here is what makes `./pkg` and `pkg/./x` land as `pkg`/`pkg/x`.
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(refused(
                    "`..` is refused outright rather than folded away — a path that walks up is \
                     exactly what this gate exists to stop",
                ))
            }
            other => {
                return Err(refused(&format!(
                    "only plain path components are allowed (got {other:?})"
                )))
            }
        }
    }
    if rel.as_os_str().is_empty() {
        return Err(refused(
            "the path names the workspace root itself; index a package directory, not the root",
        ));
    }
    let joined = root.join(rel);
    let base = canonicalise_existing(&joined).ok_or_else(|| {
        refused("nothing on the path could be resolved, not even an ancestor of the root")
    })?;
    let inside = root
        .canonicalize()
        .map_err(|e| refused(&format!("the workspace root cannot be resolved: {e}")))?;
    if base.starts_with(&inside) {
        return Ok(joined);
    }
    Err(refused(&format!(
        "it resolves through a symlink or junction to {}",
        base.display()
    )))
}

/// Canonicalise the deepest ancestor of `path` that exists.
///
/// A path may legitimately not exist yet — `kelson pkg:add` resolves the
/// directory it is about to create — and a missing tail cannot be a link. The
/// chain above it can, which is why resolution starts at the target and walks up
/// rather than giving up on the first `NotFound`.
fn canonicalise_existing(path: &Path) -> Option<PathBuf> {
    let mut cursor = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(cursor) {
            return Some(real);
        }
        cursor = cursor.parent()?;
    }
}
