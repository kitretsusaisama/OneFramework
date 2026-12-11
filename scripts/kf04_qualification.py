#!/usr/bin/env python3
"""KF-04 qualification runner; distinguishes source checks from blocked runtime gates."""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import time
import tomllib
from pathlib import Path


def run_command(command: list[str], cwd: Path, timeout: int = 1800) -> dict:
    started = time.monotonic()
    try:
        result = subprocess.run(command, cwd=cwd, text=True, capture_output=True, timeout=timeout)
        return {
            "status": "PASS" if result.returncode == 0 else "FAIL",
            "returncode": result.returncode,
            "duration_seconds": round(time.monotonic() - started, 3),
            "stdout_tail": result.stdout[-6000:],
            "stderr_tail": result.stderr[-6000:],
            "command": command,
        }
    except subprocess.TimeoutExpired as error:
        return {
            "status": "FAIL", "returncode": None,
            "duration_seconds": round(time.monotonic() - started, 3),
            "stdout_tail": (error.stdout or "")[-6000:] if isinstance(error.stdout, str) else "",
            "stderr_tail": (error.stderr or "")[-6000:] if isinstance(error.stderr, str) else "timeout",
            "command": command,
        }


def inspect_workspace(root: Path) -> list[str]:
    manifest = tomllib.loads((root / "Cargo.toml").read_text())
    members = manifest.get("workspace", {}).get("members", [])
    return [member for member in members if not (root / member).exists()]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--report", type=Path, default=Path("conformance/evidence/kf04-final-qualification.json"))
    args = parser.parse_args()
    root = args.root.resolve()
    checks: list[dict] = []

    def add(check_id: str, title: str, result: dict) -> None:
        checks.append({"id": check_id, "title": title, **result})

    python = sys.executable
    add("KF04-PY-001", "KF04 source guard tests", run_command(
        [python, "-m", "unittest", "scripts.tests.test_kf04_outbox_guard", "-v"], root, 120))
    add("KF04-PY-002", "Full repository Python regression suite", run_command(
        [python, "-m", "unittest", "discover", "-s", "scripts/tests", "-v"], root, 300))
    add("KF04-SOURCE-001", "KF04 source conformance guard", run_command(
        [python, "scripts/kf04_outbox_guard.py", "--root", str(root), "--report",
         str(root / "conformance/evidence/kf04-cont-all-source.json")], root, 120))

    tools = {name: shutil.which(name) for name in ("cargo", "rustc", "rustfmt", "clippy-driver", "psql", "mysql")}
    missing_members = inspect_workspace(root)
    add("KF04-WS-001", "Workspace manifest member integrity", {
        "status": "PASS" if not missing_members else "BLOCKED",
        "missing_members": missing_members,
        "detail": "All declared workspace member paths exist" if not missing_members else
                  "Workspace declares missing member paths; Cargo cannot validate the workspace until restored.",
    })

    if tools["cargo"]:
        rust_commands = [
            ("KF04-RUST-001", "Rust formatting", ["cargo", "fmt", "--all", "--", "--check"]),
            ("KF04-RUST-002", "Platform services check", ["cargo", "check", "-p", "platform-services"]),
            ("KF04-RUST-003", "Adapters PostgreSQL+MySQL feature check", ["cargo", "check", "-p", "adapters", "--features", "postgres,mysql"]),
            ("KF04-RUST-004", "Platform services tests", ["cargo", "test", "-p", "platform-services"]),
            ("KF04-RUST-005", "KF04 PostgreSQL/MySQL adapter integration tests", ["cargo", "test", "-p", "adapters", "--features", "postgres,mysql", "--test", "kf04_durable_outbox_tests", "--test", "kf04_durable_inbox_tests"]),
            ("KF04-RUST-006", "Workspace Clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]),
        ]
        for check_id, title, command in rust_commands:
            add(check_id, title, run_command(command, root))
    else:
        for check_id, title in [
            ("KF04-RUST-001", "Rust formatting"),
            ("KF04-RUST-002", "Platform services check"),
            ("KF04-RUST-003", "Adapters PostgreSQL+MySQL feature check"),
            ("KF04-RUST-004", "Platform services tests"),
            ("KF04-RUST-005", "KF04 PostgreSQL/MySQL adapter integration tests"),
            ("KF04-RUST-006", "Workspace Clippy"),
        ]:
            add(check_id, title, {"status": "BLOCKED", "reason": "cargo executable is not installed in this environment"})

    db_env = {
        "postgres": bool(os.getenv("EGHIL_TEST_POSTGRES_PLATFORM_URL")),
        "mysql": bool(os.getenv("EGHIL_TEST_MYSQL_PLATFORM_URL")),
    }
    if tools["cargo"] and db_env["postgres"] and db_env["mysql"]:
        add("KF04-DB-001", "PostgreSQL and MySQL live integration environment", {
            "status": "PASS", "endpoints_configured": db_env,
            "detail": "Both database endpoints are configured; actual migration/integration results are in KF04-RUST-005.",
        })
    else:
        missing = [engine for engine, configured in db_env.items() if not configured]
        add("KF04-DB-001", "PostgreSQL and MySQL live integration environment", {
            "status": "BLOCKED",
            "reason": "Missing live endpoint(s): " + ", ".join(missing) if missing else "cargo executable is not installed",
            "endpoints_configured": db_env,
        })

    broker_impls = []
    for path in (root / "crates").rglob("*.rs"):
        source = path.read_text(errors="ignore")
        if "impl BrokerTransport for" in source and "struct CaptureTransport" not in source:
            broker_impls.append(str(path.relative_to(root)))
    add("KF04-BROKER-001", "Concrete broker transport implementation", {
        "status": "PASS" if broker_impls else "BLOCKED",
        "implementations": broker_impls,
        "reason": None if broker_impls else "Only the provider-neutral BrokerTransport contract exists; no concrete provider client is wired.",
    })

    statuses = [row["status"] for row in checks]
    counts = {status: statuses.count(status) for status in ("PASS", "FAIL", "BLOCKED", "NOT_RUN")}
    failed = counts["FAIL"] > 0
    accepted = not failed and counts["BLOCKED"] == 0 and counts["NOT_RUN"] == 0
    report = {
        "phase": "KF-04",
        "scope": "CONT-03A through KF04-FINAL",
        "generated_at_epoch_seconds": int(time.time()),
        "environment": {"tools": tools, "database_endpoints_configured": db_env, "missing_workspace_members": missing_members},
        "summary": {"total": len(checks), **counts, "production_accepted": accepted},
        "checks": checks,
        "release_decision": "ACCEPTED" if accepted else "NOT_ACCEPTED_BLOCKED" if not failed else "FAILED",
        "limitations": [
            "Python source tests verify repository-authored invariants only; they do not compile or execute Rust.",
            "No production acceptance can be asserted while Rust, PostgreSQL, MySQL and selected broker runtime gates remain blocked.",
            "A provider-neutral transport contract does not prove broker-specific acceptance, idempotency or lost-ack behavior.",
            "Performance, multi-process chaos, failover, telemetry, SLO and operational rehearsals require real deployment-like infrastructure.",
        ],
    }
    report_path = args.report if args.report.is_absolute() else root / args.report
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
