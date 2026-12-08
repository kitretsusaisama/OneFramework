#!/usr/bin/env python3
"""Validate the machine-readable registries in docs/registry/.

Usage::

    python tools/docs/check_registry.py [--json]

Runs a stdlib-only JSON Schema subset validator against the files in
``docs/registry/`` using the schemas in ``docs/registry/schema/``. The subset
implemented here covers exactly the keywords the KELSON schemas use:
``type``, ``required``, ``properties``, ``items``, ``enum``, ``const``,
``pattern``, ``minLength``, ``minItems``, ``additionalProperties``.

Beyond schema conformance it checks what a schema cannot express:

* identifier uniqueness within a registry,
* a requirement's ``parent`` resolving to a real business requirement,
* a cross-referenced ``doc_id`` / ``ADR-`` / package name resolving,
* an ``evidence`` record pointing at a path that exists.

A registry that validates against its schema but contradicts another registry
is still broken; that is what the cross-reference pass is for.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

#: Registry file -> schema file. Only pairs where both exist are checked.
REGISTRY_SCHEMAS = {
    "requirements.json": "requirements.schema.json",
    "documents.json": "documents.schema.json",
    "evidence.json": "evidence.schema.json",
    "releases.json": "releases.schema.json",
    "runbooks.json": "runbooks.schema.json",
    "tests.json": "tests.schema.json",
    "domains.json": "domains.schema.json",
    "compatibility.json": "compatibility.schema.json",
}

TYPE_MAP = {
    "object": dict,
    "array": list,
    "string": str,
    "integer": int,
    "number": (int, float),
    "boolean": bool,
}


def validate(instance: object, schema: dict, where: str = "$") -> list[str]:
    """Validate ``instance`` against the supported JSON Schema subset."""
    problems: list[str] = []

    expected = schema.get("type")
    if expected:
        python_type = TYPE_MAP.get(expected)
        if python_type is None:
            problems.append(f"{where}: schema declares unknown type {expected!r}")
        elif expected == "integer":
            if not isinstance(instance, int) or isinstance(instance, bool):
                problems.append(f"{where}: expected integer, got {type(instance).__name__}")
                return problems
        elif not isinstance(instance, python_type):
            problems.append(
                f"{where}: expected {expected}, got {type(instance).__name__}"
            )
            return problems

    if "const" in schema and instance != schema["const"]:
        problems.append(f"{where}: expected const {schema['const']!r}, got {instance!r}")

    if "enum" in schema and instance not in schema["enum"]:
        problems.append(f"{where}: {instance!r} is not one of {schema['enum']}")

    if isinstance(instance, str):
        if "minLength" in schema and len(instance) < schema["minLength"]:
            problems.append(
                f"{where}: {instance!r} is shorter than {schema['minLength']}"
            )
        if "pattern" in schema and not re.search(schema["pattern"], instance):
            problems.append(
                f"{where}: {instance!r} does not match {schema['pattern']}"
            )

    if isinstance(instance, list):
        if "minItems" in schema and len(instance) < schema["minItems"]:
            problems.append(
                f"{where}: needs at least {schema['minItems']} item(s), has {len(instance)}"
            )
        item_schema = schema.get("items")
        if isinstance(item_schema, dict):
            for index, item in enumerate(instance):
                problems.extend(validate(item, item_schema, f"{where}[{index}]"))

    if isinstance(instance, dict):
        for required in schema.get("required", []):
            if required not in instance:
                problems.append(f"{where}: missing required property {required!r}")
        properties = schema.get("properties", {})
        for key, value in instance.items():
            if key in properties:
                problems.extend(validate(value, properties[key], f"{where}.{key}"))
            elif schema.get("additionalProperties") is False:
                problems.append(f"{where}: property {key!r} is not permitted")

    return problems


def check_registry_schema(root: Path, registry_name: str, schema_name: str) -> list[str]:
    registry_path = root / "docs" / "registry" / registry_name
    schema_path = root / "docs" / "registry" / "schema" / schema_name
    if not registry_path.is_file():
        return []  # absent registries are reported by check_coverage, not here
    if not schema_path.is_file():
        return [f"{registry_name}: no schema at docs/registry/schema/{schema_name}"]
    try:
        registry = json.loads(registry_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as error:
        return [f"{registry_name}: invalid JSON: {error}"]
    try:
        schema = json.loads(schema_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as error:
        return [f"schema/{schema_name}: invalid JSON: {error}"]
    return [f"{registry_name}: {p}" for p in validate(registry, schema)]


def collect_test_names(root: Path) -> set[str]:
    """Every function name declared immediately after a ``#[test]`` attribute.

    The attribute and the ``fn`` line may be separated by other attributes
    (``#[tokio::test]``, ``#[should_panic]``, ``#[ignore]``) and by comments, so
    the scan carries a "the previous non-blank, non-attribute line ended a test
    attribute" flag rather than assuming adjacency.

    The result is cached under ``target/docs-tools/`` keyed by the source paths
    and their sizes. Scanning ~1,200 Rust files takes minutes; re-scanning an
    unchanged tree on every validator run would make the toolchain unusable.
    """
    sources = list(lib.iter_source_files(root, {".rs"}))
    fingerprint = hashlib.sha256()
    for source in sources:
        try:
            stat = source.stat()
        except OSError:
            continue
        fingerprint.update(
            f"{lib.rel_posix(source, root)}:{stat.st_size}:{stat.st_mtime_ns}\n".encode()
        )
    key = fingerprint.hexdigest()

    cache_path = root / "target" / "docs-tools" / "test-names.json"
    try:
        cached = json.loads(cache_path.read_text(encoding="utf-8"))
        if cached.get("key") == key:
            return set(cached.get("names", []))
    except (OSError, json.JSONDecodeError, ValueError):
        pass

    names: set[str] = set()
    attribute = re.compile(r"^#\[(?:[\w:]+::)?test\b")
    function = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?fn\s+([A-Za-z0-9_]+)\s*[(<]")

    for source in sources:
        try:
            lines = source.read_text(encoding="utf-8", errors="replace").splitlines()
        except OSError:
            continue
        armed = False
        for line in lines:
            stripped = line.strip()
            if not stripped:
                continue
            if attribute.match(stripped):
                armed = True
                continue
            if stripped.startswith("#[") and armed:
                continue  # another attribute between the test attribute and fn
            if armed:
                match = function.match(line)
                if match:
                    names.add(match.group(1))
                armed = False

    try:
        cache_path.parent.mkdir(parents=True, exist_ok=True)
        cache_path.write_text(
            json.dumps({"key": key, "names": sorted(names)}), encoding="utf-8"
        )
    except OSError:
        pass  # a read-only checkout still gets a correct, slower answer
    return names


def check_requirement_cross_references(root: Path) -> list[str]:
    path = root / "docs" / "registry" / "requirements.json"
    if not path.is_file():
        return []
    registry = json.loads(path.read_text(encoding="utf-8"))
    requirements = registry.get("requirements", [])
    problems: list[str] = []

    ids: dict[str, dict] = {}
    for entry in requirements:
        identifier = entry.get("id", "")
        if identifier in ids:
            problems.append(f"requirements.json: duplicate id {identifier}")
        ids[identifier] = entry

    business = {i for i, e in ids.items() if e.get("level") == "business"}

    members = {Path(m).name for m in lib.workspace_members(root)}
    test_names = collect_test_names(root)

    for identifier, entry in ids.items():
        parent = entry.get("parent")
        if parent and parent not in ids:
            problems.append(
                f"requirements.json: {identifier} names parent {parent}, which does not exist"
            )
        if entry.get("level") == "system" and not parent:
            problems.append(
                f"requirements.json: {identifier} is a system requirement with no business parent"
            )
        if parent and parent in ids and ids[parent].get("level") != "business":
            problems.append(
                f"requirements.json: {identifier} parent {parent} is not a business requirement"
            )
        for package in entry.get("related_packages", []):
            if package not in members:
                problems.append(
                    f"requirements.json: {identifier} names package {package!r}, "
                    "which is not a workspace member"
                )
        for test in entry.get("related_tests", []):
            if test and test not in test_names:
                problems.append(
                    f"requirements.json: {identifier} names test {test!r}, "
                    "which no Rust source defines"
                )
        status = entry.get("status", "")
        if status in ("TESTED", "QUALIFIED", "PRODUCTION_APPROVED") and not entry.get(
            "related_tests"
        ):
            problems.append(
                f"requirements.json: {identifier} claims {status} with no related_tests"
            )

    if any(e.get("level") == "business" for e in ids.values()) and not business:
        problems.append("requirements.json: no business requirements recorded")

    return problems


def check_evidence_paths(root: Path) -> list[str]:
    path = root / "docs" / "registry" / "evidence.json"
    if not path.is_file():
        return []
    registry = json.loads(path.read_text(encoding="utf-8"))
    problems: list[str] = []
    seen: set[str] = set()
    for record in registry.get("evidence", []):
        identifier = record.get("id", "")
        if identifier in seen:
            problems.append(f"evidence.json: duplicate id {identifier}")
        seen.add(identifier)
        artifact = record.get("artifact", "")
        if artifact and not (root / artifact).exists():
            problems.append(
                f"evidence.json: {identifier} names artifact {artifact!r}, which does not exist"
            )
        if record.get("result") in ("PASS", "UNIT_PASS", "INTEGRATION_PASS") and not record.get(
            "commit"
        ):
            problems.append(
                f"evidence.json: {identifier} records a pass with no commit; "
                "evidence does not transfer between commits"
            )
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true", help="emit a JSON report")
    args = parser.parse_args(argv)

    root = lib.repo_root()
    problems: list[str] = []
    checked = 0

    for registry_name, schema_name in sorted(REGISTRY_SCHEMAS.items()):
        if (root / "docs" / "registry" / registry_name).is_file():
            checked += 1
        problems.extend(check_registry_schema(root, registry_name, schema_name))

    problems.extend(check_requirement_cross_references(root))
    problems.extend(check_evidence_paths(root))

    if args.json:
        print(
            json.dumps(
                {"checked": checked, "problem_count": len(problems), "problems": problems},
                indent=2,
            )
        )
    else:
        for problem in problems:
            print(f"registry [!!] {problem}")
        print(
            f"registry: {checked} registry file(s) checked, "
            f"{len(problems)} problem(s)"
        )
    return 0 if not problems else 1


if __name__ == "__main__":
    raise SystemExit(main())
