"""KF10 tenant-only MySQL shipment regression tests (static, not DB execution)."""
from __future__ import annotations

import hashlib
import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SHIPMENT = ROOT / "database" / "tenant-migrations-mysql"


class TenantShipmentTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.manifest = tomllib.loads((SHIPMENT / "manifest.toml").read_text(encoding="utf-8"))
        cls.sql_by_version = {}
        for migration in cls.manifest["migration"]:
            sql = (SHIPMENT / migration["file"]).read_text(encoding="utf-8")
            cls.sql_by_version[migration["version"]] = sql

    def test_manifest_is_monotonic_and_all_checksums_match(self) -> None:
        migrations = self.manifest["migration"]
        versions = [m["version"] for m in migrations]
        self.assertEqual(versions, sorted(set(versions)))
        self.assertEqual(self.manifest["schema_version"], 1)
        self.assertEqual(self.manifest["profile"], "kelson-tenant-data-plane-v2")
        for migration in migrations:
            actual = hashlib.sha256((SHIPMENT / migration["file"]).read_bytes()).hexdigest()
            self.assertEqual(actual, migration["sha256"], migration["file"])

    def test_tenant_business_shipment_contains_exact_domain_relations(self) -> None:
        sql = self.sql_by_version[2]
        created = set(re.findall(r"CREATE\s+TABLE\s+([a-zA-Z_][a-zA-Z0-9_]*)", sql, re.I))
        self.assertEqual(
            created,
            {"appointments", "appointments_daily", "consents", "orders", "order_lines", "invoices"},
        )

    def test_each_new_relation_is_tenant_anchored(self) -> None:
        sql = self.sql_by_version[2]
        for table in ("appointments", "appointments_daily", "consents", "orders", "order_lines", "invoices"):
            block = re.search(
                rf"CREATE\s+TABLE\s+{table}\s*\((.*?)\)\s*ENGINE=InnoDB",
                sql,
                re.I | re.S,
            )
            self.assertIsNotNone(block, table)
            self.assertRegex(block.group(1), r"tenant_id\s+BINARY\(16\)\s+NOT NULL")
            self.assertRegex(block.group(1), r"FOREIGN KEY\s*\(tenant_id\)\s+REFERENCES\s+tenants\(id\)")

    def test_order_children_are_tenant_composite_key_fenced(self) -> None:
        sql = self.sql_by_version[2]
        self.assertIn("UNIQUE KEY uq_tenant_orders_id (tenant_id, id)", sql)
        self.assertEqual(sql.count("FOREIGN KEY (tenant_id, order_id)"), 2)
        self.assertEqual(sql.count("REFERENCES orders(tenant_id, id)"), 2)
        self.assertIn("UNIQUE KEY uq_tenant_invoices_order (order_id)", sql)

    def test_appointment_booking_arbiter_matches_soft_delete_semantics(self) -> None:
        sql = self.sql_by_version[2]
        self.assertIn("GENERATED ALWAYS AS (IF(deleted_at IS NULL AND status = 'booked', tenant_id, NULL)) STORED", sql)
        self.assertIn("UNIQUE KEY uq_tenant_appointments_booked_slot (tenant_id_active, patient_active, slot_active)", sql)
        self.assertIn("CHECK (status IN ('booked', 'cancelled'))", sql)

    def test_platform_identity_is_not_duplicated_into_tenant_schema(self) -> None:
        sql = self.sql_by_version[2]
        self.assertNotRegex(sql, r"CREATE\s+TABLE\s+(principals|memberships|credentials|sessions)\b")
        self.assertIn("opaque identity reference", sql)
        self.assertNotRegex(sql, r"FOREIGN KEY\s*\(principal_id\)")

    def test_migration_derived_inventory_covers_every_relation(self) -> None:
        inventory_path = ROOT / "docs/engineering/KF10_MYSQL_RELATION_INVENTORY.json"
        import json

        inventory = json.loads(inventory_path.read_text(encoding="utf-8"))
        names = [row["name"] for row in inventory["relations"]]
        self.assertEqual(len(names), len(set(names)))
        self.assertEqual(inventory["relation_count"], 64)
        self.assertEqual(inventory["shipped_relation_count"], 12)
        self.assertEqual(inventory["not_shipped_relation_count"], 52)
        self.assertTrue(all(row["tenant_schema_disposition"] in {
            "shipped", "not_shipped_requires_review"
        } for row in inventory["relations"]))

    def test_inventory_shipped_set_matches_manifest_created_relations(self) -> None:
        import json

        inventory = json.loads((ROOT / "docs/engineering/KF10_MYSQL_RELATION_INVENTORY.json").read_text(encoding="utf-8"))
        inventoried = {row["name"] for row in inventory["relations"]
                       if row["tenant_schema_disposition"] == "shipped"}
        shipment = set(re.findall(r"CREATE\s+TABLE\s+([a-zA-Z_][a-zA-Z0-9_]*)",
                                  "\n".join(self.sql_by_version.values()), re.I))
        self.assertEqual(inventoried, shipment)


if __name__ == "__main__":
    unittest.main()
