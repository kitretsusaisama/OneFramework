"""Source-level checks for KF12 host and concrete adapter wiring.

These checks do not replace native Rust compilation or runtime execution.
"""
from pathlib import Path
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]


class ManagedRuntimeIntegrationTests(unittest.TestCase):
    def test_memory_storage_manifest_is_explicitly_volatile(self):
        manifest = tomllib.loads((ROOT / "adapters/eghil-storage-memory/adapter.toml").read_text())
        self.assertEqual(manifest["schema_version"], "2")
        self.assertEqual(manifest["adapter"]["id"], "eghil.storage.memory")
        self.assertTrue(manifest["capabilities"]["volatile_storage"])
        self.assertFalse(manifest["capabilities"]["persistent"])
        self.assertEqual(manifest["operations"]["put"]["durability"], "volatile")
        self.assertEqual(manifest["security"]["tenant_isolation"], "single-tenant-instance-only")

    def test_storage_factory_has_one_runtime_and_routes_all_operations(self):
        source = (ROOT / "crates/adapters/src/storage/managed.rs").read_text()
        self.assertIn("AdapterOperationRuntime::from_manifest", source)
        self.assertEqual(source.count(".execute("), 3)
        for operation in ('"put"', '"get"', '"delete"'):
            self.assertIn(operation, source)
        self.assertIn("pub fn runtime_handle", source)
        self.assertIn("include_str!(\"../../../../adapters/eghil-storage-memory/adapter.toml\")", source)

    def test_host_rolls_back_partial_start_and_shuts_down_reverse_order(self):
        source = (ROOT / "platform/eghil-adapter-kit/src/host.rs").read_text()
        self.assertIn("self.rollback_through(index).await", source)
        self.assertIn("self.adapters.iter().rev()", source)
        self.assertIn("pub async fn shutdown", source)
        self.assertIn("duplicate adapter identity in host", source)
        self.assertIn("failed_start_rolls_back_current_and_previously_started_adapters", source)
        self.assertIn("starts_in_registration_order_and_shuts_down_in_reverse_order", source)

    def test_adapter_kit_is_not_hidden_behind_database_feature_flags(self):
        cargo = tomllib.loads((ROOT / "crates/adapters/Cargo.toml").read_text())
        dependencies = cargo["dependencies"]
        self.assertFalse(dependencies["eghil-adapter-kit"].get("optional", False))
        self.assertFalse(dependencies["eghil-foundation"].get("optional", False))
        self.assertNotIn("dep:eghil-adapter-kit", cargo["features"].get("postgres", []))
        self.assertNotIn("dep:eghil-adapter-kit", cargo["features"].get("mysql", []))


if __name__ == "__main__":
    unittest.main()
