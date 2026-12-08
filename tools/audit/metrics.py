"""Gather KELSON's own metrics for competitive positioning."""
import json
from pathlib import Path

summary = json.load(open("docs/engineering/audit-summary.json", encoding="utf-8"))
print(f"packages measured      {summary['crates_measured']}")
print(f"  in root workspace    {summary['crates_in_root_workspace']}")
print(f"  outside it           {summary['crates_outside_root_workspace']}")
print(f"rust lines             {summary['rust_lines']:,}")
print(f"  in workspace         {summary['rust_lines_in_workspace']:,}")
print(f"test functions         {summary['test_functions']:,}")
print(f"feature statuses       {summary['feature_status_counts']}")

print("\n=== performance evidence ===")
for p in ("conformance/performance-ledger.toml", "benchmarks", "docs/engineering/08-performance-audit.md"):
    path = Path(p)
    print(f"  {p}: {'present' if path.exists() else 'ABSENT'}")

print("\n=== release evidence ===")
for p in ("specs/release", "install/install.sh", "xtask/src/dist.rs", "xtask/src/sbom.rs"):
    path = Path(p)
    print(f"  {p}: {'present' if path.exists() else 'ABSENT'}")
