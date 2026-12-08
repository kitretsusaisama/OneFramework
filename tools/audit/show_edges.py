"""Print the cross-generation dependency edges that point upwards."""
import csv

rows = list(csv.DictReader(open("docs/engineering/architecture-conflicts.csv", encoding="utf-8")))

up = [r for r in rows if r["kind"] == "cross_generation_dep" and r["detail"].startswith("granular")]
down = [r for r in rows if r["kind"] == "cross_generation_dep" and r["detail"].startswith("umbrella")]

print(f"=== {len(up)} edges where platform/* depends on crates/* (upwards) ===")
for r in up:
    print(f"  {r['left']:38} -> {r['right']}")

print(f"\n=== {len(down)} edges where crates/* depends on platform/* (expected) ===")
for r in down[:6]:
    print(f"  {r['left']:38} -> {r['right']}")
print("  ...")
