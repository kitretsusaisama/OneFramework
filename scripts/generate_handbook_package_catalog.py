#!/usr/bin/env python3
"""Generate docs/handbook/20-workspace-package-catalogue.md from Cargo manifests.

Run from the repository root:
    python scripts/generate_handbook_package_catalog.py

The generated table is an inventory, not a build or API qualification claim.
"""
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[1]
workspace_doc = tomllib.loads((ROOT / "Cargo.toml").read_text())
workspace = workspace_doc["workspace"]
workspace_deps = workspace.get("dependencies", {})
policy = tomllib.loads((ROOT / "deps-policy.toml").read_text()).get("allow", {})
rows = []

for relative in workspace["members"]:
    manifest = ROOT / relative / "Cargo.toml"
    if not manifest.exists():
        continue
    data = tomllib.loads(manifest.read_text())
    package = data.get("package", {})
    name = package.get("name", relative)
    description = package.get("description", "").strip().replace("|", r"\|")
    policy_entry = policy.get(name, {})
    class_name = policy_entry.get("class", "not-registered")
    feature_flags = data.get("features", {})
    features = ", ".join(f"`{feature}`" for feature in feature_flags) or "—"

    lib_rs = manifest.parent / "src/lib.rs"
    public_modules = []
    if lib_rs.exists():
        source = lib_rs.read_text(errors="replace")
        public_modules = re.findall(r"^\s*pub\s+mod\s+([A-Za-z0-9_]+)", source, re.MULTILINE)
    modules = ", ".join(f"`{module}`" for module in public_modules[:12]) or "—"
    if len(public_modules) > 12:
        modules += " …"

    internal_dependencies = []
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        for alias, value in data.get(section, {}).items():
            resolved = value
            if isinstance(value, dict) and value.get("workspace") is True:
                resolved = workspace_deps.get(alias, value)
            if isinstance(resolved, dict) and resolved.get("path"):
                internal_dependencies.append(f"`{alias}`")
    internal = ", ".join(dict.fromkeys(internal_dependencies)) or "—"
    rows.append((name, relative, class_name, description, features, modules, internal))

lines = [
    "# Workspace package catalogue",
    "",
    "**Inventory date:** 28 November 2026  ",
    f"**Workspace members found:** {len(rows)}  ",
    "**Authority:** package names/paths/features/descriptions come from checked-in `Cargo.toml` files; architectural class comes from `deps-policy.toml`; public top-level Rust modules come from `src/lib.rs` where present.",
    "",
    "> This is a source inventory, not an API completeness or production-readiness statement. A package description and module export do not prove that every implementation path is integrated or qualified. Generate rustdoc after successful Cargo qualification for exhaustive item-level API documentation.",
    "",
    "| Cargo package | Source path | Policy class | Declared responsibility | Feature flags | Public modules (first 12) | Direct internal deps (resolved manifest aliases) |",
    "|---|---|---|---|---|---|---|",
]
for row in rows:
    lines.append("| " + " | ".join(value.replace("\n", " ") for value in row) + " |")
lines += [
    "",
    "## Interpretation",
    "",
    "- **Policy class** is the class recorded in the current dependency-policy register. It does not prove the package boundary is accepted; the current KF-01 gate reports unreviewed edges and missing ownership/canonicality decisions.",
    "- **Feature flags** are opt-in/conditional surfaces from each package manifest. They are not necessarily enabled by the public facade.",
    "- **Direct internal dependencies** resolve package-level declarations and `workspace = true` aliases through the root workspace dependency table. This is a manifest view, not a call graph or proof of which feature path compiles.",
    "- **Public modules** are only `pub mod` declarations in `src/lib.rs`; private modules, re-exports, macros and downstream types are not exhaustively represented.",
    "",
    "## Regenerate this reference",
    "",
    "Run from the workspace root after manifest or policy changes:",
    "",
    "```bash",
    "python scripts/generate_handbook_package_catalog.py",
    "```",
    "",
    "Then rerun KF-00/KF-01 and review dependency policy, package ownership and canonicality. Never add a package to this catalogue by hand if its source manifest is absent.",
]
output = ROOT / "docs/handbook/20-workspace-package-catalogue.md"
output.write_text("\n".join(lines) + "\n")
print(f"Wrote {output.relative_to(ROOT)} with {len(rows)} workspace packages")
