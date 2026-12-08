"""Show the classified research sections that a human must act on."""
import csv
from collections import Counter

rows = list(csv.DictReader(open("docs/research/section-classification.csv", encoding="utf-8")))

counts = Counter(r["disposition"] for r in rows)
print("dispositions:", dict(counts))

for want in ("SUPERSEDED", "PLANNED", "PARTIAL"):
    subset = [r for r in rows if r["disposition"] == want]
    if not subset:
        continue
    print(f"\n=== {want} ({len(subset)}) ===")
    for r in subset:
        print(f"  [{r['plan']}] {r['heading'][:78]}")

print("\n=== ALREADY_TRUE by plan ===")
tr = Counter(r["plan"] for r in rows if r["disposition"] == "ALREADY_TRUE")
print(dict(tr))

print("\n=== sample ALREADY_TRUE headings ===")
for r in [x for x in rows if x["disposition"] == "ALREADY_TRUE"][:12]:
    print(f"  [{r['plan']}] {r['heading'][:70]:70} -> {r['evidence'][:40]}")

print("\n=== UNVERIFIED share by plan ===")
for plan in ("V6", "V8", "V9"):
    tot = sum(1 for r in rows if r["plan"] == plan)
    unv = sum(1 for r in rows if r["plan"] == plan and r["disposition"] == "UNVERIFIED")
    print(f"  {plan}: {unv}/{tot} need human ruling")
