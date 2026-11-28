#!/usr/bin/env python3
"""Validate the static integrity of the Kelson × Laravel audit bundle."""
import csv, json, sys
from pathlib import Path
ROOT = Path(__file__).resolve().parent
errors=[]
for p in ROOT.rglob('*.json'):
    try: json.loads(p.read_text(encoding='utf-8'))
    except Exception as e: errors.append(f'Invalid JSON {p.relative_to(ROOT)}: {e}')
for p in ROOT.rglob('*.csv'):
    try:
        with p.open(newline='', encoding='utf-8-sig') as f:
            rows=list(csv.reader(f))
        if not rows: errors.append(f'Empty CSV: {p.relative_to(ROOT)}'); continue
        width=len(rows[0])
        bad=[i+1 for i,r in enumerate(rows[1:],start=1) if len(r)!=width]
        if bad: errors.append(f'CSV row width mismatch {p.relative_to(ROOT)} rows {bad[:10]} expected {width}')
        if p.name in {'official-docs-domain-register.csv','laravel-feature-catalog.csv'}:
            header=rows[0]
            idx=header.index('source_id') if 'source_id' in header else (header.index('\ufeffid') if '\ufeffid' in header else (header.index('id') if 'id' in header else None))
            if idx is not None:
                ids=[r[idx] for r in rows[1:] if len(r)>idx]
                if len(ids)!=len(set(ids)): errors.append(f'Duplicate IDs in {p.relative_to(ROOT)}')
    except Exception as e: errors.append(f'Cannot parse CSV {p.relative_to(ROOT)}: {e}')
required=['MASTER_PROMPT.md','README.md','catalog/laravel-feature-catalog.csv','catalog/official-source-index.csv','catalog/official-docs-domain-register.csv','catalog/LARAVEL-BASELINE-AND-SCOPE.md','templates/capability-matrix-template.csv','templates/selection-scorecard-template.csv','templates/findings-register-template.csv','schemas/capability.schema.json','schemas/release-gates.schema.json','checklists/no-rebuild-proof.md','checklists/hard-production-gates.csv','checklists/feature-selection-rules.md','PRIOR_ARTIFACTS_TO_INGEST.md']
for rel in required:
    if not (ROOT/rel).exists(): errors.append(f'Missing required asset: {rel}')
if errors:
    print('BUNDLE VALIDATION: FAIL')
    print('\n'.join(errors))
    sys.exit(1)
print('BUNDLE VALIDATION: PASS')
print(f'CSV files validated: {len(list(ROOT.rglob("*.csv")))}')
print(f'JSON files validated: {len(list(ROOT.rglob("*.json")))}')
print(f'Feature seed rows: {sum(1 for _ in (ROOT/"catalog/laravel-feature-catalog.csv").open(encoding="utf-8-sig"))-1}')
print(f'Official navigation/domain register rows: {sum(1 for _ in (ROOT/"catalog/official-docs-domain-register.csv").open(encoding="utf-8-sig"))-1}')
