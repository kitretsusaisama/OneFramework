"""Cross-check the ADR register table against the generated citation matrix."""
import csv
import re
import sys

rows = {
    r["adr_id"]: int(r["citing_file_count"])
    for r in csv.DictReader(
        open("docs/documentation-audit/adr-citation-matrix.csv", encoding="utf-8")
    )
}
md = open("docs/architecture/adr-register.md", encoding="utf-8").read()

seen = {}
for match in re.finditer(r"^\| `(ADR-\d{4})` \| (\d+) \|", md, re.M):
    aid, count = match.group(1), int(match.group(2))
    if aid in seen:
        print("DUPLICATE ROW:", aid)
    seen[aid] = count

print("rows in table:", len(seen), "data rows:", len(rows))
print("missing from table:", sorted(set(rows) - set(seen)))
print("extra in table:", sorted(set(seen) - set(rows)))
bad = [(a, seen[a], rows[a]) for a in rows if a in seen and seen[a] != rows[a]]
print("count mismatches:", bad)
sys.exit(1 if (bad or set(rows) != set(seen) or len(seen) != len(rows)) else 0)
