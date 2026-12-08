"""Check measured crates against declared workspace members."""
import csv
import re
import sys
from pathlib import Path

sys.path.insert(0, "tools/docs")
import doclib

root = doclib.repo_root()
toml = (root / "Cargo.toml").read_text(encoding="utf-8")
block = re.search(r"members\s*=\s*\[(.*?)\]", toml, re.S)
members = {m for m in re.findall(r'"([^"]+)"', block.group(1))}

rows = list(csv.DictReader(open("docs/engineering/crate-inventory.csv", encoding="utf-8")))
measured = {r["path"] for r in rows}

print(f"declared members : {len(members)}")
print(f"measured crates  : {len(measured)}")

extra = sorted(measured - members)
missing = sorted(members - measured)

print(f"\nmeasured but NOT declared ({len(extra)}):")
for e in extra:
    print("  ", e)

print(f"\ndeclared but NOT measured ({len(missing)}):")
for e in missing:
    print("  ", e)

# Are the extras reachable at all? Check whether they are workspace members
# by looking for [workspace] in their manifest.
print("\nextras with their own [workspace]:")
for e in extra:
    manifest = root / e / "Cargo.toml"
    if manifest.is_file():
        text = manifest.read_text(encoding="utf-8", errors="replace")
        print(f"  {e}: {'[workspace] present' if '[workspace]' in text else 'inherits workspace'}")
