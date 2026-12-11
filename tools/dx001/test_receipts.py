#!/usr/bin/env python3
"""DX-001 test receipts: record what actually ran, so nothing reports a pass it did not see.

Every status in this repository's registers was historically inferred from source
presence: a crate compiled, therefore the capability worked. This script exists so
that `VERIFIED` in `tools/dx001/capability_inventory.py` has to point at a run.

A receipt is a JSON file under `tools/dx001/receipts/<lane>.json`:

    {
      "lane": "L-CLI",
      "status": "PASS" | "FAIL" | "NOT_RUN",
      "command": "cargo test -p kelson-cli --target-dir target/k --offline",
      "exit_code": 0,
      "passed": 20, "failed": 0, "ignored": 0,
      "duration_s": 91.4,
      "host": "x86_64-pc-windows-msvc",
      "toolchain": "rustc 1.92.0",
      "commit": "4f97196",
      "free_gb": 6.1,
      "captured_at": "2026-12-10T01:58:00+05:30",
      "note": ""
    }

Two rules make receipts trustworthy:

1. **Disk guard.** A lane that would need a build refuses to start below 6 GiB
   free and records `NOT_RUN` with the reason. The earlier audit in this tree
   blamed 91 code failures on the framework when the machine was simply out of
   space; a bare `FAILED` would repeat that mistake.
2. **No silent skip.** A lane that cannot run still writes a receipt saying so.
   `PASS` is only ever written from an observed exit code of 0 with zero failures.

Usage:

    python tools/dx001/test_receipts.py --lane L-CLI
    python tools/dx001/test_receipts.py --lane L-CORE
    python tools/dx001/test_receipts.py --all
    python tools/dx001/test_receipts.py --show
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone

RECEIPTS_DIR = os.path.join("tools", "dx001", "receipts")
# A lane that has to compile a dependency closure from scratch needs room for
# object files, rlibs and (on Windows) PDBs: the consumer fixture's cold build
# peaked at a 4.76 GB target dir.
FREE_SPACE_FLOOR_GB = 6.0
# A lane whose target dir already holds the closure only recompiles the crate
# under test and relinks. Demanding 6 GB for that would refuse a run that needs
# 200 MB — which is what happened, and it turned a green lane into NOT_RUN for
# no reason. The floor is a property of the build, not of the runner.
WARM_FLOOR_GB = 1.5

# Each lane is a named, offline-safe command plus the pattern that reads the
# cargo test summary out of its output. `--ignored` lanes are the slow ones and
# are not part of the fast gate.
LANES: dict[str, dict] = {
    "L-CLI": {
        "command": ["cargo", "test", "-p", "kelson-cli", "--offline", "--target-dir", "target/k"],
        "needs_build": True,
        "note": "CLI unit + integration tests (fast gate).",
    },
    "L-CORE": {
        "command": [
            "cargo",
            "check",
            "--workspace",
            "--all-targets",
            "--offline",
            "--target-dir",
            "target/k",
        ],
        "needs_build": True,
        # `cargo check` prints no `test result:` line: it type-checks, it does not
        # run. Requiring a test count here would mislabel a compile proof as an
        # empty test run.
        "expects_tests": False,
        "note": "Workspace type-check: the compile proof. Not a test run.",
    },
    "L-FACADE": {
        "command": ["cargo", "test", "-p", "keel", "--offline", "--target-dir", "target/k"],
        "needs_build": True,
        "note": "Facade re-export and builder tests.",
    },
    "L-GEN": {
        "command": [
            "cargo",
            "test",
            "-p",
            "kelson-cli",
            "--offline",
            "--target-dir",
            "target/k",
            "--test",
            "generated_app",
            "--",
            "--ignored",
            "--nocapture",
        ],
        "needs_build": True,
        "note": "Generated application: build, serve, health check, shutdown (RFC §17.4).",
    },
    "L-CONSUMER": {
        "command": [
            "cargo",
            "test",
            "--offline",
            "--manifest-path",
            os.path.join("qualification", "external-consumer", "Cargo.toml"),
            "--target-dir",
            os.path.join("target", "qualification-consumer"),
        ],
        "needs_build": True,
        "note": "Out-of-tree consumer fixture (RFC §61).",
    },
}

TEST_SUMMARY = re.compile(
    r"test result: (?P<status>\w+)\. (?P<passed>\d+) passed; (?P<failed>\d+) failed; "
    r"(?P<ignored>\d+) ignored"
)


def free_gb(path: str) -> float:
    """Free space on the volume holding `path`, in GiB."""
    probe = path
    while probe and not os.path.exists(probe):
        parent = os.path.dirname(probe)
        if parent == probe:
            break
        probe = parent
    try:
        usage = shutil.disk_usage(probe or ".")
        return round(usage.free / (1024**3), 2)
    except OSError:
        return -1.0


def host_triple() -> str:
    try:
        out = subprocess.run(
            ["rustc", "-vV"], capture_output=True, text=True, timeout=30, check=False
        )
        for line in out.stdout.splitlines():
            if line.startswith("host:"):
                return line.split(":", 1)[1].strip()
    except (OSError, subprocess.SubprocessError):
        pass
    return "unknown"


def toolchain() -> str:
    try:
        out = subprocess.run(
            ["rustc", "--version"], capture_output=True, text=True, timeout=30, check=False
        )
        return out.stdout.strip() or "unknown"
    except (OSError, subprocess.SubprocessError):
        return "unknown"


def commit(root: str) -> str:
    try:
        out = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=root,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        return out.stdout.strip() or "unknown"
    except (OSError, subprocess.SubprocessError):
        return "unknown"


def run_lane(root: str, lane: str) -> dict:
    spec = LANES[lane]
    record = {
        "lane": lane,
        "status": "NOT_RUN",
        "command": " ".join(spec["command"]),
        "exit_code": None,
        "passed": 0,
        "failed": 0,
        "ignored": 0,
        "duration_s": None,
        "host": host_triple(),
        "toolchain": toolchain(),
        "commit": commit(root),
        "free_gb": free_gb(root),
        "captured_at": datetime.now(timezone.utc).astimezone().isoformat(timespec="seconds"),
        "note": spec.get("note", ""),
    }

    if spec.get("needs_build"):
        floor = FREE_SPACE_FLOOR_GB
        reason = f"floor is {FREE_SPACE_FLOOR_GB:.0f} GiB for a build lane"
        # Whether the closure is already there is observable: a warm target dir
        # holds hundreds of rlibs. If it does, this lane relinks and does not
        # rebuild, so the cheaper floor applies. Guessing "cold" every time
        # produced a NOT_RUN for a lane that would have used 200 MB.
        target_dirs = [
            arg
            for flag, arg in zip(spec["command"], spec["command"][1:])
            if flag == "--target-dir"
        ]
        warm = False
        for target in target_dirs:
            deps = os.path.join(root, target.replace("/", os.sep), "debug", "deps")
            if os.path.isdir(deps) and len(os.listdir(deps)) > 50:
                warm = True
        if warm:
            floor = WARM_FLOOR_GB
            reason = f"floor is {WARM_FLOOR_GB:.1f} GiB for a warm target dir"
        if record["free_gb"] < floor:
            record["note"] = (
                f"NOT RUN: {record['free_gb']:.2f} GiB free, {reason}. "
                "Not a code failure."
            )
            return record

    env = dict(os.environ)
    temp = os.path.join(root, ".tmp", "build")
    os.makedirs(temp, exist_ok=True)
    env["TMP"] = temp
    env["TEMP"] = temp
    env.setdefault("CARGO_NET_OFFLINE", "true")

    started = time.time()
    try:
        proc = subprocess.run(
            spec["command"],
            cwd=root,
            capture_output=True,
            text=True,
            env=env,
            timeout=spec.get("timeout", 3600),
            check=False,
        )
        output = (proc.stdout or "") + "\n" + (proc.stderr or "")
        exit_code = proc.returncode
    except subprocess.TimeoutExpired:
        record["status"] = "FAIL"
        record["note"] = "timed out"
        record["duration_s"] = round(time.time() - started, 1)
        return record
    except OSError as error:
        record["status"] = "FAIL"
        record["note"] = f"could not execute: {error}"
        return record

    record["duration_s"] = round(time.time() - started, 1)
    record["exit_code"] = exit_code
    record["tail"] = "\n".join(output.strip().splitlines()[-25:])

    matches = list(TEST_SUMMARY.finditer(output))
    if matches:
        # Sum every summary line, not just the last one. A single cargo test
        # invocation prints one `test result:` per target: the unit-test binary,
        # each integration binary, then Doc-tests. Taking the last match read the
        # *doc-test* line, which is "0 passed" for a crate with no doc examples,
        # and the receipt claimed a pass with zero tests executed. Summing is the
        # only reading that cannot undercount.
        record["passed"] = sum(int(m.group("passed")) for m in matches)
        record["failed"] = sum(int(m.group("failed")) for m in matches)
        record["ignored"] = sum(int(m.group("ignored")) for m in matches)
        record["targets"] = len(matches)

    ok = exit_code == 0 and record["failed"] == 0
    # A run that executed nothing is not a pass. `cargo test` on a crate with no
    # tests exits 0 and prints "0 passed; 0 failed". Calling that PASS is the
    # precise failure mode this whole programme exists to stop: a green receipt
    # for work that never happened. It is recorded, but it is NOT a pass, and the
    # capability inventory will therefore refuse to mark anything VERIFIED on it.
    if ok and record["passed"] == 0 and spec.get("expects_tests", True):
        record["status"] = "EMPTY"
        record["note"] = (
            (record.get("note") or "")
            + " EMPTY: the command exited 0 but executed zero tests. Not a pass."
        ).strip()
        return record
    record["status"] = "PASS" if ok else "FAIL"
    return record


def write_receipt(root: str, record: dict) -> str:
    directory = os.path.join(root, RECEIPTS_DIR)
    os.makedirs(directory, exist_ok=True)
    path = os.path.join(directory, f"{record['lane']}.json")
    with open(path, "w", encoding="utf-8") as handle:
        json.dump(record, handle, indent=2)
        handle.write("\n")
    return os.path.relpath(path, root)


def show(root: str) -> int:
    directory = os.path.join(root, RECEIPTS_DIR)
    if not os.path.isdir(directory):
        print("no receipts recorded")
        return 0
    print(f"{'lane':<12} {'status':<9} {'exit':<5} {'passed':>7} {'failed':>7} {'freeGB':>7}  command")
    for name in sorted(os.listdir(directory)):
        if not name.endswith(".json"):
            continue
        with open(os.path.join(directory, name), encoding="utf-8") as handle:
            data = json.load(handle)
        print(
            f"{data.get('lane', '?'):<12} {data.get('status', '?'):<9} "
            f"{str(data.get('exit_code', '-')):<5} {data.get('passed', 0):>7} "
            f"{data.get('failed', 0):>7} {data.get('free_gb', 0):>7}  {data.get('command', '')}"
        )
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", default=".")
    parser.add_argument("--lane", choices=sorted(LANES), help="run one lane")
    parser.add_argument("--all", action="store_true", help="run every lane")
    parser.add_argument("--show", action="store_true", help="print recorded receipts")
    args = parser.parse_args(argv)

    root = os.path.abspath(args.root)

    if args.show or not (args.lane or args.all):
        return show(root)

    lanes = sorted(LANES) if args.all else [args.lane]
    worst = 0
    for lane in lanes:
        print(f"running {lane} ...", flush=True)
        record = run_lane(root, lane)
        path = write_receipt(root, record)
        print(
            f"  {record['status']}: exit={record['exit_code']} "
            f"passed={record['passed']} failed={record['failed']} "
            f"({record['duration_s']}s, {record['free_gb']} GiB free) -> {path}"
        )
        if record["note"] and record["status"] != "PASS":
            print(f"  note: {record['note']}")
        if record["status"] != "PASS":
            worst = 2

    print()
    show(root)
    return worst


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
