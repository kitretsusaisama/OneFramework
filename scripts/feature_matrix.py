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

# (label, extra cargo flags).
# SUPPORTED configurations -- the gate. These must compile. The fused `kelson`
# bundles the console CLI, which links BOTH engines (DbPool::Postgres|MySql), so
# every shipped product configuration includes both; this is by design (ADR-0031
# amendment; see ADR-P0-04 Open Finding). `default` and additive features are the
# real product surface.
SUPPORTED = [
    ("default", []),
    ("engine-free", ["--no-default-features", "--features",
                     "caching-tenant-ports,storage-tenant-ports,runtime-http"]),
    ("+redis", ["--features", "adapters-redis"]),
    ("+realtime", ["--features", "framework-realtime"]),
    ("+serving-bridge", ["--features", "runtime_control-serving-bridge-http"]),
    ("+wasm-component-model", ["--features", "wasm-component-model"]),
    ("full-ish", ["--features", "adapters-redis,framework-realtime,runtime_control-serving-bridge-http"]),
]

# KNOWN-UNSUPPORTED configurations -- reported for transparency, NOT gate failures.
# A literally empty feature set (--no-default-features alone) drops the
# tenant-ports that keel-tenancy requires by its own source; "engine-free" above
# is the correct no-engine build. `postgres-only`/`mysql-only` also stay
# unsupported because the console feature carries both engines. See ADR-P0-04.
KNOWN_UNSUPPORTED = [
    ("empty", ["--no-default-features"]),
    ("postgres-only", ["--no-default-features", "--features", "adapters-postgres"]),
    ("mysql-only", ["--no-default-features", "--features", "adapters-mysql"]),
]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--package", default=str(DEFAULT_MANIFEST))
    ap.add_argument("--quick", action="store_true", help="only default")
    args = ap.parse_args()

    manifest = Path(args.package)
    if not manifest.exists():
        print(f"feature-matrix [!!]: no fused package at {manifest}")
        print("run `cargo xtask fuse` first")
        return 2

    supported = SUPPORTED[:1] if args.quick else SUPPORTED
    target_dir = os.environ.get("CARGO_TARGET_DIR", str(Path.home() / ".cache/kelson/feature-matrix"))
    # The fused crate is large; parallel rustc jobs and debuginfo exhaust RAM on
    # workstations (observed: "memory allocation ... failed",
    # STATUS_STACK_BUFFER_OVERRUN). Serial, no debuginfo makes the verdict about
    # CODE, not host resources. Override by exporting CARGO_BUILD_JOBS.
    env = dict(os.environ, CARGO_TARGET_DIR=target_dir, CARGO_PROFILE_DEV_DEBUG="0")
    jobs = os.environ.get("CARGO_BUILD_JOBS", "1")

    def check(label, flags):
        cmd = ["cargo", "check", "--manifest-path", str(manifest), "--offline", "-j", jobs, *flags]
        print(f"[matrix] {label}: {' '.join(cmd[3:])}")
        proc = subprocess.run(cmd, env=env, capture_output=True, text=True)
        ok = proc.returncode == 0
        if not ok:
            tail = "\n".join((proc.stderr or proc.stdout).splitlines()[-8:])
            print(f"[FAIL] {label}\n{tail}")
        return ok

    results = [(label, check(label, flags)) for label, flags in supported]
    passed = sum(1 for _, ok in results if ok)
    for label, ok in results:
        print(f"[{'PASS' if ok else 'FAIL'}] {label}")

    # Informational: known-unsupported (both-engine dependency). Not a failure.
    if not args.quick:
        print("[info] known-unsupported configs (engine-optional; see ADR-P0-04):")
        for label, flags in KNOWN_UNSUPPORTED:
            ok = check(label, flags)
            print(f"[info] {'compiles' if ok else 'does not compile (expected)'}: {label}")

    print(f"feature-matrix: {passed}/{len(results)} supported configurations compile")
    return 0 if passed == len(results) else 1



if __name__ == "__main__":
    sys.exit(main())
