#!/usr/bin/env python3
"""Feature-matrix qualification (RFC §8.1) for the fused `kelson` package.

Runs `cargo check` for each supported feature combination and reports pass/fail.
This is a RELEASE gate: it needs the fused package staged by `cargo xtask fuse`
and a Rust toolchain; it is NOT part of the static CI sweep.

Usage:  python scripts/feature_matrix.py [--package <manifest-path>] [--quick]

Exit 0 iff every configuration compiles.
"""
from __future__ import annotations
import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_MANIFEST = ROOT / "target/fuse/kelson/Cargo.toml"

# (label, extra cargo flags). `--no-default-features` first for the minimal case.
MATRIX = [
    ("default", []),
    ("no-default", ["--no-default-features"]),
    ("postgres-only", ["--no-default-features", "--features", "adapters-postgres"]),
    ("mysql-only", ["--no-default-features", "--features", "adapters-mysql"]),
    ("both-engines", ["--no-default-features", "--features", "adapters-postgres,adapters-mysql"]),
    ("redis", ["--no-default-features", "--features", "adapters-redis"]),
    ("wasm-component-model", ["--no-default-features", "--features", "wasm-component-model"]),
    ("full-ish", ["--features", "adapters-redis,framework-realtime,runtime_control-serving-bridge-http"]),
]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--package", default=str(DEFAULT_MANIFEST))
    ap.add_argument("--quick", action="store_true", help="only default + no-default")
    args = ap.parse_args()

    manifest = Path(args.package)
    if not manifest.exists():
        print(f"feature-matrix [!!]: no fused package at {manifest}")
        print("run `cargo xtask fuse` first")
        return 2

    matrix = MATRIX[:2] if args.quick else MATRIX
    target_dir = os.environ.get("CARGO_TARGET_DIR", str(Path.home() / ".cache/kelson/feature-matrix"))
    # The fused crate is large; parallel rustc jobs and debuginfo exhaust RAM on
    # workstations (observed: "memory allocation ... failed",
    # STATUS_STACK_BUFFER_OVERRUN). Serial, no debuginfo makes the verdict about
    # CODE, not host resources. Override by exporting CARGO_BUILD_JOBS.
    env = dict(os.environ, CARGO_TARGET_DIR=target_dir, CARGO_PROFILE_DEV_DEBUG="0")
    jobs = os.environ.get("CARGO_BUILD_JOBS", "1")

    results = []
    for label, flags in matrix:
        cmd = ["cargo", "check", "--manifest-path", str(manifest), "--offline", "-j", jobs, *flags]
        print(f"[matrix] {label}: {' '.join(cmd[3:])}")
        proc = subprocess.run(cmd, env=env, capture_output=True, text=True)
        ok = proc.returncode == 0
        results.append((label, ok))
        if not ok:
            tail = "\n".join((proc.stderr or proc.stdout).splitlines()[-8:])
            print(f"[FAIL] {label}\n{tail}")

    passed = sum(1 for _, ok in results if ok)
    for label, ok in results:
        print(f"[{'PASS' if ok else 'FAIL'}] {label}")
    print(f"feature-matrix: {passed}/{len(results)} configurations compile")
    return 0 if passed == len(results) else 1


if __name__ == "__main__":
    sys.exit(main())
