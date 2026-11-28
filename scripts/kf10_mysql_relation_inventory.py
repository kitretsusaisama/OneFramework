#!/usr/bin/env python3
"""Build a migration-derived inventory of MySQL relations and tenant-key signals.

This inventory is static source evidence. It does not inspect information_schema,
query call sites, effective grants, runtime routing or a live database.
"""
from __future__ import annotations

import json
import re
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MIGRATION_DIRS = (ROOT / "database/migrations-mysql", ROOT / "database/migrations-pairs")
SHIPMENT_MANIFEST = ROOT / "database/tenant-migrations-mysql/manifest.toml"
SHIPMENT_DIR = ROOT / "database/tenant-migrations-mysql"
OUTPUT = ROOT / "docs/engineering/KF10_MYSQL_RELATION_INVENTORY.json"

CREATE_TABLE = re.compile(
    r"\bCREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?`?([A-Za-z_][A-Za-z0-9_]*)`?",
    re.IGNORECASE,
)


def table_statement(text: str, start: int) -> str:
    """Return one CREATE TABLE statement using its table-closing ENGINE line."""
    match = re.search(r"\)\s*(?:ENGINE\s*=|DEFAULT\s+CHARSET|;)", text[start:], re.IGNORECASE)
    return text[start : start + match.end()] if match else text[start : start + 20_000]


def main() -> int:
    sources: dict[str, set[str]] = defaultdict(set)
    table_sql: dict[str, list[str]] = defaultdict(list)
    for directory in MIGRATION_DIRS:
        if not directory.exists():
            continue
        paths = sorted(directory.glob("*.sql"))
        if directory.name == "migrations-pairs":
            paths = sorted(directory.glob("*.mysql.up.sql"))
        for path in paths:
            text = path.read_text(encoding="utf-8")
            for match in CREATE_TABLE.finditer(text):
                name = match.group(1)
                if name.lower() == "if":
                    continue
                sources[name].add(path.relative_to(ROOT).as_posix())
                table_sql[name].append(table_statement(text, match.start()))

    manifest_text = SHIPMENT_MANIFEST.read_text(encoding="utf-8")
    shipment_files = re.findall(r'^file\s*=\s*"([^"]+)"', manifest_text, re.MULTILINE)
    shipped: set[str] = set()
    for file_name in shipment_files:
        sql = (SHIPMENT_DIR / file_name).read_text(encoding="utf-8")
        for match in CREATE_TABLE.finditer(sql):
            name = match.group(1)
            if name.lower() != "if":
                shipped.add(name)

    relations = []
    for name in sorted(sources):
        merged = "\n".join(table_sql[name])
        # Some older tables acquire tenant_id in a later ALTER TABLE statement.
        all_source_text = "\n".join(
            (ROOT / rel).read_text(encoding="utf-8")
            for rel in sorted(sources[name])
        )
        has_tenant_column = bool(re.search(r"\btenant_id\b", merged, re.IGNORECASE)) or bool(
            re.search(rf"ALTER\s+TABLE\s+`?{re.escape(name)}`?.{{0,2000}}\btenant_id\b", all_source_text, re.IGNORECASE | re.DOTALL)
        )
        references_tenant_anchor = bool(re.search(r"REFERENCES\s+tenants\s*\(\s*id\s*\)", merged, re.IGNORECASE))
        relations.append({
            "name": name,
            "migration_sources": sorted(sources[name]),
            "ddl_has_tenant_id": has_tenant_column,
            "ddl_references_tenant_anchor": references_tenant_anchor,
            "tenant_schema_disposition": "shipped" if name in shipped else "not_shipped_requires_review",
        })

    output = {
        "schema": "kelson.kf10.mysql-relation-inventory.v1",
        "evidence_kind": "static_migration_source_inventory",
        "relation_count": len(relations),
        "shipped_relation_count": sum(1 for row in relations if row["tenant_schema_disposition"] == "shipped"),
        "not_shipped_relation_count": sum(1 for row in relations if row["tenant_schema_disposition"] != "shipped"),
        "limitations": [
            "This is not a live information_schema or privilege audit.",
            "tenant_id columns are signals, not proof that the relation is safe to copy into a tenant schema.",
            "Repository/query call-site coverage and runtime connection routing are not inferred from migration DDL.",
            "Every not-shipped relation requires explicit ownership, identity-dependency, lifecycle and access-path review before shipment.",
        ],
        "relations": relations,
    }
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(json.dumps(output, indent=2) + "\n", encoding="utf-8")
    print(
        f"MySQL migration inventory: {output['relation_count']} relations; "
        f"{output['shipped_relation_count']} shipped; "
        f"{output['not_shipped_relation_count']} require review"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
