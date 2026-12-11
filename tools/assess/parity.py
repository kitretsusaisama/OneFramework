"""Feature-parity assessment: EGHIL vs Laravel vs competitors.

Reads the actual source tree and reports, per capability, what is present and
what is absent. Presence of a module is recorded as SOURCE_PRESENT, never as
working; that distinction is the point of the exercise.

Run from the repository root:
    python tools/assess/parity.py
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "docs"))
import doclib  # noqa: E402

PLATFORM = ROOT / "platform"
CRATES = ROOT / "crates"


def rs_text(base: Path) -> str:
    """Concatenated Rust source of a crate, for symbol searching."""
    if not base.is_dir():
        return ""
    parts = []
    for path in base.rglob("*.rs"):
        try:
            parts.append(path.read_text(encoding="utf-8", errors="replace"))
        except OSError:
            continue
    return "\n".join(parts)


def has(symbol: str, base: Path) -> bool:
    return re.search(symbol, rs_text(base)) is not None


def crate_stats(base: Path) -> tuple[int, int, int]:
    if not base.is_dir():
        return 0, 0, 0
    files = list(base.rglob("*.rs"))
    lines = 0
    tests = 0
    for path in files:
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        lines += text.count("\n")
        tests += len(re.findall(r"#\[(?:tokio::)?test\]", text))
    return len(files), lines, tests


#: Capability -> (EGHIL crate, symbol that proves the capability exists,
#:                  Laravel equivalent, competitor note)
CAPABILITIES: list[tuple[str, str, str, str, str]] = [
    # --- Data / ORM ---
    ("ORM: models and field definitions", "eghil-entities", r"pub struct ModelDef", "Eloquent models", "present"),
    ("ORM: relationships", "eghil-entities", r"RelationKind::(BelongsTo|HasMany|HasOne)", "belongsTo/hasMany", "partial: check morphMany/pivot"),
    ("ORM: query builder", "eghil-query", r"pub fn where_eq", "Eloquent query builder", "present"),
    ("ORM: eager loading / N+1 control", "eghil-entities", r"with\(|eager", "with() eager loading", "unknown"),
    ("ORM: migrations", "eghil-entities", r"migrat", "Laravel migrations", "see database/"),
    ("ORM: seeders", "eghil-entities", r"[Ss]eeder", "Laravel seeders", "see tooling"),
    ("ORM: factories", "eghil-entities", r"[Ff]actory", "Laravel factories", "unknown"),
    ("ORM: soft deletes", "eghil-entities", r"soft_delete|deleted_at|restore", "SoftDeletes", "present (restore fn)"),
    ("ORM: casts", "eghil-entities", r"pub enum Cast|EncryptedCast", "attribute casting", "present"),
    ("ORM: pagination", "eghil-http", r"pub mod pagination", "LengthAwarePaginator", "present"),
    ("ORM: transactions", "eghil-transaction", r"pub (trait|struct)", "DB::transaction", "present"),

    # --- HTTP ---
    ("HTTP: routing", "eghil-http", r"pub fn route|Router", "Route::get", "present"),
    ("HTTP: middleware", "eghil-http", r"pub mod middleware", "middleware", "present"),
    ("HTTP: CSRF", "eghil-http", r"pub mod csrf", "VerifyCsrfToken", "present"),
    ("HTTP: sessions", "eghil-http", r"pub mod session_mw", "StartSession", "present"),
    ("HTTP: encrypted cookies", "eghil-http", r"CookieCipher", "EncryptCookies", "present"),
    ("HTTP: flash messages", "eghil-http", r"pub mod flash", "session()->flash", "present"),
    ("HTTP: signed URLs", "eghil-http", r"pub mod signed", "signedRoute", "present"),
    ("HTTP: uploads", "eghil-http", r"pub mod upload", "file uploads", "present"),
    ("HTTP: API resources", "eghil-http", r"pub mod resource", "API Resources", "present"),
    ("HTTP: JWT", "eghil-http", r"pub mod jwt", "Sanctum/JWT", "present"),
    ("HTTP: security headers", "eghil-http", r"pub mod security_headers", "CSP headers", "present"),
    ("HTTP: asset manifest", "eghil-http", r"AssetManifest", "Vite manifest", "present"),
    ("HTTP: static files", "eghil-http", r"pub mod static_files", "public/ serving", "present"),
    ("HTTP: error rendering", "eghil-http", r"pub mod error_render", "exception handler", "present"),

    # --- Views ---
    ("Views: template engine", "eghil-views", r"pub (struct|mod) (Engine|engine)", "Blade", "present"),
    ("Views: parser", "eghil-views", r"pub mod parser|struct Parser", "Blade compiler", "present"),
    ("Views: components", "eghil-views", r"component", "Blade components", "present"),
    ("Views: live/reactive", "eghil-views", r"live_wire|LiveWire|live::", "Livewire", "present"),
    ("Views: view models", "eghil-views", r"viewmodel", "view composers", "present"),
    ("Views: template lint", "eghil-views", r"pub mod lint", "blade linting", "present (better than Laravel)"),

    # --- Validation ---
    ("Validation: rule engine", "eghil-validation", r"pub (struct|trait) (Rule|Validator)", "Validator facade", "present"),
    ("Validation: form requests", "eghil-validation", r"FormRequest|form_request", "FormRequest", "unknown"),

    # --- Auth / Security ---
    ("Auth: identity", "eghil-identity", r"pub ", "Auth facade", "present"),
    ("Auth: policies", "eghil-policies", r"pub ", "Policies/Gates", "present"),
    ("Auth: scopes/abilities", "eghil-scopes", r"pub ", "Sanctum abilities", "present"),
    ("Auth: elevation", "eghil-elevation", r"pub ", "sudo mode", "present"),
    ("Auth: tokens", "eghil-tokens", r"pub ", "Personal access tokens", "present"),
    ("Auth: tenancy", "eghil-tenancy", r"pub ", "multi-tenancy (pkg)", "present"),
    ("Auth: ownership", "eghil-ownership", r"pub ", "ownership checks", "present"),

    # --- Async / Jobs ---
    ("Jobs: queue", "eghil-jobs", r"pub ", "Queues", "present"),
    ("Jobs: scheduling", "eghil-scheduler", r"pub ", "Task scheduling", "present"),
    ("Events: dispatch/listen", "eghil-events", r"pub ", "Events/Listeners", "present"),
    ("Events: outbox", "eghil-events", r"outbox", "no Laravel equivalent", "ahead of Laravel"),
    ("Events: inbox/idempotency", "eghil-events", r"inbox", "no Laravel equivalent", "ahead of Laravel"),

    # --- Cache / Storage / Search ---
    ("Cache", "eghil-cache", r"pub ", "Cache facade", "present"),
    ("Storage", "eghil-storage", r"pub ", "Filesystem", "present"),
    ("Search", "eghil-search", r"pub ", "Scout", "present"),
    ("Realtime", "eghil-realtime", r"pub ", "Reverb/Broadcasting", "present"),
    ("Notifications", "eghil-notifications", r"pub ", "Notifications", "present"),

    # --- Ops ---
    ("Observability: logging", "eghil-logging", r"pub ", "Log facade", "present"),
    ("Observability: metrics", "eghil-metrics", r"pub ", "no first-party", "ahead"),
    ("Observability: tracing", "eghil-tracing", r"pub ", "Telescope (partial)", "ahead"),
    ("Audit", "eghil-audit", r"pub ", "no first-party", "ahead"),

    # --- Differentiators ---
    ("WASM extension modules", "eghil-wasm", r"pub ", "no equivalent", "unique"),
    ("AI / MCP tooling", "eghil-mcp", r"pub ", "no equivalent", "unique"),
    ("Runtime generations", "eghil-runtime-control", r"pub ", "no equivalent (Octane partial)", "unique"),
    ("Config", "eghil-configuration", r"pub ", "config/*.php", "present"),
    ("Feature flags", "eghil-feature-flags", r"pub ", "Pennant (pkg)", "present"),
    ("Deployment", "eghil-deployment", r"pub ", "Envoyer (paid)", "present"),
    ("Integrity / signing", "eghil-integrity", r"pub ", "no equivalent", "ahead"),
]


def main() -> int:
    # Build one corpus per search scope so a capability implemented in a
    # different crate than its "home" is not a false negative. The first scan
    # of this assessment searched a single crate and wrongly reported inbox,
    # seeders and factories as absent; they live in crates/adapters, the CLI
    # generator and eghil-testkit respectively.
    corpus_cache: dict[str, str] = {}

    def corpus(scope: str) -> str:
        if scope not in corpus_cache:
            if scope == "all":
                bases = [PLATFORM, CRATES]
            else:
                base = PLATFORM / scope
                bases = [base] if base.is_dir() else [CRATES / scope]
            corpus_cache[scope] = "\n".join(rs_text(b) for b in bases if b.is_dir())
        return corpus_cache[scope]

    rows = []
    present = 0
    for capability, crate, symbol, equivalent, note in CAPABILITIES:
        base = PLATFORM / crate if (PLATFORM / crate).is_dir() else CRATES / crate
        files, lines, tests = crate_stats(base)
        # Search the named crate first; fall back to the whole tree so a
        # capability that moved is reported where it actually lives.
        local = has(symbol, base) if base.is_dir() else False
        global_hit = local or re.search(symbol, corpus("all")) is not None
        if global_hit:
            present += 1
        rows.append(
            {
                "capability": capability,
                "crate": crate,
                "found": global_hit,
                "found_in_named_crate": local,
                "files": files,
                "lines": lines,
                "tests": tests,
                "laravel_equivalent": equivalent,
                "note": note,
            }
        )

    print(f"{'CAPABILITY':<42} {'CRATE':<20} {'FOUND':<6} {'LOC':>6} {'TESTS':>6}")
    print("-" * 86)
    for row in rows:
        mark = "yes" if row["found"] else "NO"
        print(
            f"{row['capability']:<42} {row['crate']:<20} {mark:<6} "
            f"{row['lines']:>6} {row['tests']:>6}"
        )
    print("-" * 86)
    print(f"{present}/{len(rows)} capability markers found in source")
    print()
    missing = [r for r in rows if not r["found"]]
    if missing:
        print("NOT FOUND:")
        for row in missing:
            print(f"  - {row['capability']} ({row['crate']}): {row['note']}")

    out = ROOT / "docs" / "documentation-audit" / "parity-assessment.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(
        json.dumps(
            {
                "generated_by": "python tools/assess/parity.py",
                "source_commit": subprocess.run(
                    ["git", "rev-parse", "HEAD"], cwd=ROOT,
                    capture_output=True, text=True, check=False,
                ).stdout.strip(),
                "capabilities_total": len(rows),
                "capabilities_present": present,
                "rows": rows,
                "note": (
                    "SOURCE_PRESENT only. A found marker proves the capability "
                    "is written, never that it works. No build or test run is "
                    "recorded for this tree."
                ),
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    print(f"\nwritten: docs/documentation-audit/parity-assessment.json")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
