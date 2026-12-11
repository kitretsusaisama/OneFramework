#!/usr/bin/env python3
"""DX-001 gate: the external consumer fixture must use the public doors only.

RFC §61 requires an independent consumer that depends on published, supported
packages — and RFC §6 forbids the facade leaking internals. A fixture is only
evidence if it *cannot* reach past the facade, because a fixture that imports an
internal crate proves the internal crate works, not that the public surface does.

This gate reads `qualification/external-consumer/` and fails when:

  * a source file imports a framework crate by its internal name
    (`eghil_context`, `kernel`, `kelson_*`, …) instead of through the facade;
  * the manifest declares a dependency other than the two permitted packages;
  * the manifest reaches the facade by a name that does not compile.

The third check exists because the repo shipped a real mismatch: the package is
`eghil` but its `[lib] name` is `eghil_framework`, so `use eghil::` does not build.
A fixture written against the wrong spelling would be a broken fixture that
reports success — exactly what this programme is built to prevent.

Exit codes:

    0  the fixture is facade-only
    2  a violation was found
    3  the fixture does not exist

Usage:

    python tools/dx001/check_consumer.py
"""
from __future__ import annotations

import argparse
import os
import re
import sys

FIXTURE = os.path.join("qualification", "external-consumer")

# The only two dependency keys the fixture may name. Both are project crates, so
# the key is an alias and the `package` field names the real package.
PERMITTED_DEPS = {
    "eghil_framework": "eghil",  # package `eghil`, lib name `eghil_framework`
    "eghil-testkit": "eghil-testkit",
}

# Internal crate roots a consumer must never name. `eghil_framework` is excluded
# from the `keel_` prefix check explicitly below because it is the door itself.
FORBIDDEN_PREFIXES = (
    "eghil_context",
    "eghil_foundation",
    "eghil_lifecycle",
    "eghil_execution",
    "eghil_registry",
    "eghil_http",
    "eghil_identity",
    "eghil_tenancy",
    "eghil_policy",
    "eghil_jobs",
    "eghil_event",
    "eghil_models",
    "eghil_wasm",
    "eghil_views",
    "eghil_config",
    "eghil_deployment",
    "kernel",
    "kelson_",
)

USE_RE = re.compile(r"^\s*(?:pub\s+)?use\s+([A-Za-z_][A-Za-z0-9_]*)", re.M)
EXTERN_RE = re.compile(r"^\s*(?:pub\s+)?extern\s+crate\s+([A-Za-z_][A-Za-z0-9_]*)", re.M)
MACRO_RE = re.compile(r"\b([A-Za-z_][A-Za-z0-9_]*)::", re.M)


def manifest_deps(path: str) -> dict[str, str]:
    """Dependency key -> package name from the [dependencies] table.

    A deliberately small TOML reader: the fixture manifest is ours and is kept
    trivial, and pulling in a parser dependency for this gate would add an
    external crate to a repository that caps them at 31.
    """
    deps: dict[str, str] = {}
    section = ""
    with open(path, encoding="utf-8") as handle:
        for raw in handle:
            line = raw.split("#", 1)[0].strip()
            if not line:
                continue
            if line.startswith("[") and line.endswith("]"):
                section = line.strip("[]").strip()
                continue
            if section != "dependencies":
                continue
            key, _, rest = line.partition("=")
            key = key.strip()
            match = re.search(r'package\s*=\s*"([^"]+)"', rest)
            deps[key] = match.group(1) if match else key
    return deps


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", default=".")
    args = parser.parse_args(argv)

    root = os.path.abspath(args.root)
    fixture = os.path.join(root, FIXTURE)
    if not os.path.isdir(fixture):
        print(f"check_consumer: {FIXTURE} does not exist")
        print("  The RFC §61 fixture is missing; the facade is unproven.")
        return 3

    violations: list[str] = []

    manifest = os.path.join(fixture, "Cargo.toml")
    if not os.path.exists(manifest):
        violations.append(f"{FIXTURE}/Cargo.toml is missing")
        deps: dict[str, str] = {}
    else:
        deps = manifest_deps(manifest)
        for key, package in deps.items():
            if key not in PERMITTED_DEPS:
                violations.append(
                    f"{FIXTURE}/Cargo.toml: dependency {key!r} (package {package!r}) "
                    f"is not one of the permitted doors {sorted(PERMITTED_DEPS)}"
                )
            elif PERMITTED_DEPS[key] != package:
                violations.append(
                    f"{FIXTURE}/Cargo.toml: dependency {key!r} names package {package!r}; "
                    f"expected {PERMITTED_DEPS[key]!r}"
                )
        # The facade's lib name is `eghil_framework`; a manifest that names the
        # dependency `eghil` and is used as `use eghil::` will not compile.
        if "eghil" in deps:
            violations.append(
                f"{FIXTURE}/Cargo.toml: key 'eghil' will not compile — the facade's "
                "[lib] name is `eghil_framework`; alias it with "
                "`eghil_framework = { package = \"eghil\", path = ... }`"
            )
        for required in ("eghil_framework", "eghil-testkit"):
            if required not in deps:
                violations.append(f"{FIXTURE}/Cargo.toml: missing permitted dependency {required!r}")

    # The fixture must be its own workspace root, or `cargo` refuses to load it.
    cargo_toml = os.path.join(fixture, "Cargo.toml")
    if os.path.exists(cargo_toml):
        with open(cargo_toml, encoding="utf-8") as handle:
            if "[workspace]" not in handle.read():
                violations.append(
                    f"{FIXTURE}/Cargo.toml: no empty [workspace] table — inside this "
                    "repository that fails with 'believes it's in a workspace when it's not'"
                )

    sources = 0
    for dirpath, dirnames, filenames in os.walk(fixture):
        dirnames[:] = [d for d in dirnames if d not in {"target", ".git"}]
        for name in filenames:
            if not name.endswith(".rs"):
                continue
            sources += 1
            path = os.path.join(dirpath, name)
            relative = os.path.relpath(path, root).replace(os.sep, "/")
            with open(path, encoding="utf-8") as handle:
                text = handle.read()
            roots = set(USE_RE.findall(text)) | set(EXTERN_RE.findall(text))
            for used in sorted(roots):
                for prefix in FORBIDDEN_PREFIXES:
                    if used.startswith(prefix):
                        violations.append(
                            f"{relative}: imports internal crate {used!r} "
                            f"(matches forbidden prefix {prefix!r})"
                        )
            for used in sorted(set(MACRO_RE.findall(text))):
                if used == "eghil_framework" or len(used) < 4:
                    continue
                for prefix in FORBIDDEN_PREFIXES:
                    if used.startswith(prefix):
                        violations.append(
                            f"{relative}: references internal crate {used!r} "
                            f"(matches forbidden prefix {prefix!r})"
                        )
                        break

    print(f"check_consumer: {FIXTURE}")
    print(f"  sources inspected  {sources}")
    print(f"  dependencies       {dict(deps)}")

    if sources == 0:
        violations.append(f"{FIXTURE}: contains no Rust source; it cannot prove anything")

    if violations:
        seen = sorted(set(violations))
        print(f"\n  {len(seen)} violation(s):")
        for line in seen:
            print(f"    - {line}")
        print("\nFAIL: the fixture reaches past the public facade, or cannot build as written.")
        return 2

    print("\nOK: the fixture is facade-only.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
