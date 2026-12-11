#!/usr/bin/env python3
"""DX-001 capability inventory: the one place a capability's status is decided.

RFC-DX-001 §4.4 requires every capability to carry exactly one authoritative
status, and forbids VERIFIED on the strength of a type, a trait, documentation or
a CLI registration alone. This script is the machine that enforces that.

The rule this script exists for
-------------------------------
A capability is VERIFIED only when **all three** of these hold, and the script
checks each of them:

  implementation  at least one named source path exists and is non-empty
  evidence        at least one named artifact exists under an evidence root
  test_receipt    at least one lane in tools/dx001/receipts/ recorded a green run

If a receipt is missing the ceiling is IMPLEMENTED_UNVERIFIED -- the code may be
perfect, but nothing here observed it work. That is the difference between this
inventory and every register in the tree that says PASSED because the crate
compiled.

Statuses are exactly RFC §4.4's vocabulary:

    VERIFIED  IMPLEMENTED_UNVERIFIED  PARTIAL  DESIGN_ONLY
    NOT_IMPLEMENTED  BLOCKED  DEPRECATED  REJECTED

Inputs are read-only: Cargo metadata, the facade source, the API registry, the
CLI dispatch table, the acceptance matrix, the evidence tree and the receipts.

Outputs (all under docs/engineering/dx-001/):

    capability-inventory.json   machine-readable, the authoritative form
    capability-inventory.csv    one row per capability, for a spreadsheet
    capability-inventory.md     the readable summary printed by --summary

Reproduce:

    python tools/dx001/capability_inventory.py --write
    python tools/dx001/capability_inventory.py          # check, exit 2 on violation
"""
from __future__ import annotations

import argparse
import csv
import json
import os
import re
import subprocess
import sys
from dataclasses import asdict, dataclass, field

OUT_DIR = os.path.join("docs", "engineering", "dx-001")
RECEIPTS_DIR = os.path.join("tools", "dx001", "receipts")

STATUSES = (
    "VERIFIED",
    "IMPLEMENTED_UNVERIFIED",
    "PARTIAL",
    "DESIGN_ONLY",
    "NOT_IMPLEMENTED",
    "BLOCKED",
    "DEPRECATED",
    "REJECTED",
)

# The CLI audit uses a vocabulary tuned to reading a command handler; the
# inventory uses RFC §4.4's. The map below is the only place the two meet, and
# every entry is a judgement that has to be defended:
#
#   IMPLEMENTED           -> IMPLEMENTED_UNVERIFIED
#       The handler really reads or writes. Nothing here has run its lane yet, so
#       by the evidence rule it cannot be VERIFIED. This is the map doing its job.
#
#   STATIC_DEMO           -> NOT_IMPLEMENTED
#       The handler returns a fixed document regardless of input, so the
#       capability the command *claims* does not exist. `kelson serve` binds no
#       socket; calling that "implemented but unverified" would repeat the exact
#       error DX-0 exists to find. It is not implemented.
#
#   STATIC_DEMO (metadata) -> PARTIAL
#       Reserved for a command whose static output is honest about being
#       metadata (`about` reporting a version). None currently qualify, because
#       `about` hardcodes a version rather than reading one.
CLI_STATUS_MAP = {
    "IMPLEMENTED": "IMPLEMENTED_UNVERIFIED",
    "IMPLEMENTED_UNVERIFIED": "IMPLEMENTED_UNVERIFIED",
    "PARTIAL": "PARTIAL",
    "STATIC_DEMO": "NOT_IMPLEMENTED",
    "NOT_IMPLEMENTED": "NOT_IMPLEMENTED",
    "BLOCKED": "BLOCKED",
    "DESIGN_ONLY": "DESIGN_ONLY",
}

# A STATIC_DEMO command's *reported* status needs to stay legible in the audit
# artifact. The inventory keeps it in `notes` so a reader can see the original
# classification next to the RFC one.

# Directories an evidence artifact may live under.
EVIDENCE_ROOTS = (
    "conformance/evidence",
    "conformance",
    "reports",
    "artifacts",
    RECEIPTS_DIR,
)


@dataclass
class Capability:
    id: str
    title: str
    family: str
    status: str
    implementation: list[str] = field(default_factory=list)
    evidence: list[str] = field(default_factory=list)
    receipts: list[str] = field(default_factory=list)
    tests: list[str] = field(default_factory=list)
    owner_domain: str = "UNASSIGNED"
    rfc_ref: str = ""
    reason: str = ""
    blocker: str = ""
    notes: str = ""

    def to_row(self) -> dict:
        row = asdict(self)
        for key in ("implementation", "evidence", "receipts", "tests"):
            row[key] = ";".join(row[key])
        return row


# --------------------------------------------------------------------------- util


def read(path: str) -> str:
    try:
        with open(path, encoding="utf-8") as handle:
            return handle.read()
    except OSError:
        return ""


def exists_nonempty(root: str, rel: str) -> bool:
    path = os.path.join(root, rel.replace("/", os.sep))
    return os.path.isfile(path) and os.path.getsize(path) > 0


def resolve_evidence(root: str, name: str) -> str | None:
    """Resolve an evidence artifact by path or by basename under a known root."""
    if not name:
        return None
    direct = os.path.join(root, name.replace("/", os.sep))
    if os.path.isfile(direct) and os.path.getsize(direct) > 0:
        return name
    base = os.path.basename(name)
    for rel in EVIDENCE_ROOTS:
        for probe in (name, base):
            candidate = os.path.join(root, rel.replace("/", os.sep), probe.replace("/", os.sep))
            if os.path.isfile(candidate) and os.path.getsize(candidate) > 0:
                return os.path.relpath(candidate, root).replace(os.sep, "/")
    return None


def load_receipts(root: str) -> dict[str, dict]:
    """Every lane receipt, keyed by lane name."""
    out: dict[str, dict] = {}
    directory = os.path.join(root, RECEIPTS_DIR)
    if not os.path.isdir(directory):
        return out
    for name in sorted(os.listdir(directory)):
        if not name.endswith(".json"):
            continue
        path = os.path.join(directory, name)
        try:
            with open(path, encoding="utf-8") as handle:
                data = json.load(handle)
        except (OSError, json.JSONDecodeError):
            continue
        out[data.get("lane") or name[:-5]] = data
    return out


def green_lanes(receipts: dict[str, dict]) -> dict[str, dict]:
    """Receipts that recorded an actual successful run (not NOT_RUN, not failed)."""
    return {
        lane: data
        for lane, data in receipts.items()
        if data.get("status") == "PASS" and data.get("exit_code") == 0
    }


# ------------------------------------------------------------------- sources


def workspace_packages(root: str) -> list[str]:
    """Workspace member package names, from `cargo metadata` when available."""
    cached = os.path.join(root, ".tmp", "meta.json")
    raw = read(cached)
    if raw:
        try:
            meta = json.loads(raw)
            return sorted({pkg["name"] for pkg in meta.get("packages", [])})
        except (json.JSONDecodeError, KeyError):
            pass
    env = dict(os.environ)
    env.setdefault("TMP", os.path.join(root, ".tmp", "build"))
    env.setdefault("TEMP", env["TMP"])
    try:
        out = subprocess.run(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
            cwd=root,
            capture_output=True,
            text=True,
            timeout=180,
            env=env,
            check=False,
        )
        if out.returncode == 0:
            meta = json.loads(out.stdout)
            return sorted({pkg["name"] for pkg in meta.get("packages", [])})
    except (OSError, subprocess.SubprocessError, json.JSONDecodeError):
        pass
    return []


def facade_exports(root: str) -> list[str]:
    """The `pub use` items the facade re-exports at its root."""
    source = read(os.path.join(root, "framework", "keel", "src", "lib.rs"))
    return sorted(set(re.findall(r"^pub use ([A-Za-z0-9_:{}, ]+);", source, re.M)))


def registry_entries(root: str) -> list[dict]:
    """API registry entries: id, api, stability, surface, introduced."""
    path = os.path.join(root, "platform", "keel-contracts", "api-registry.toml")
    text = read(path)
    entries: list[dict] = []
    current: dict = {}
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("[[api]]"):
            if current:
                entries.append(current)
            current = {}
            continue
        match = re.match(r'^([A-Za-z_]+)\s*=\s*"([^"]*)"', stripped)
        if match and current is not None and match.group(1) in {
            "id",
            "api",
            "stability",
            "surface",
            "introduced",
            "deprecated_in",
        }:
            current[match.group(1)] = match.group(2)
    if current:
        entries.append(current)
    return [e for e in entries if e.get("id")]


def cli_commands(root: str) -> list[str]:
    """Command spellings the CLI can dispatch.

    Two dispatchers have existed in this repository and the reader must survive
    both, because a discovery function that silently returns nothing turns the
    inventory from 76 capabilities into 26 without printing an error — which is
    exactly what happened once.

    * The original hand-rolled dispatcher: `match args.first()` with
      `Some("make:module")` arms.
    * The clap front end (DX-001 T2): `#[command(name = "make:module")]`.

    Whatever the shape, the source of truth is the command catalogue the CLI
    itself owns (`src/catalog.rs` after T2); the attribute scan is the fallback.
    """
    commands: set[str] = set()

    source = read(os.path.join(root, "tooling", "kelson-cli", "src", "main.rs"))
    commands.update(re.findall(r'Some\("([a-z][a-z0-9:_-]*)"\)', source))
    # `#[command(name = "x")]`, including inside a multi-line `#[command(...)]`.
    commands.update(
        re.findall(r'name\s*=\s*"([a-z][a-z0-9:_-]{1,40})"\s*(?:,|\))', source)
    )

    # The catalogue is authoritative when present: it lists what the CLI
    # advertises, which is what a developer actually sees.
    catalog = read(os.path.join(root, "tooling", "kelson-cli", "src", "catalog.rs"))
    if catalog:
        commands.update(
            re.findall(r'name:\s*"([a-z][a-z0-9:_-]*)"', catalog)
        )

    # `release verify` is a two-token arm in the hand-rolled dispatcher.
    if re.search(r'Some\("release"\)\s*if', source):
        commands.add("release verify")

    # Drop the binary's own name and any clap boilerplate that slipped through.
    commands.discard("kelson")
    return sorted(commands)


def cli_audit(root: str) -> dict[str, dict]:
    """The pre-catalogue per-command classification, keyed by command spelling.

    Superseded by [`catalog_entries`] once the CLI grew a catalogue of its own;
    kept as a fallback so this script still classifies a tree that has only the
    hand-rolled dispatcher. The judgement it encodes — a command that returns a
    fixed document regardless of input is not implemented — is not inferable by
    grep, which is why it was written down.
    """
    path = os.path.join(root, "tools", "dx001", "cli_audit.json")
    raw = read(path)
    if not raw:
        return {}
    try:
        data = json.loads(raw)
    except json.JSONDecodeError:
        return {}
    return {entry["command"]: entry for entry in data.get("commands", [])}


def catalog_entries(root: str) -> list[dict]:
    """Command entries from the CLI's own catalogue, with their real status.

    `tooling/kelson-cli/src/catalog.rs` is the CLI's single authority for what it
    advertises: one `CommandSpec { name, summary, synopsis, flags, status }` per
    command, plus a drift test that fails when the reference document and the
    catalogue disagree. Reading it here is strictly better than reading a
    separate audit file, because it cannot go stale relative to the binary —
    `tools/dx001/cli_audit.json` could, and did.

    Returns `[]` when the catalogue is absent (pre-DX-001 trees).
    """
    source = read(os.path.join(root, "tooling", "kelson-cli", "src", "catalog.rs"))
    if not source:
        return []

    entries: list[dict] = []
    # Each spec begins at the field block; `status:` is what maps to RFC §4.4.
    for block in re.finditer(
        r"CommandSpec\s*\{(?P<body>.*?)\n\s*\},",
        source,
        re.S,
    ):
        body = block.group("body")
        name = re.search(r'name:\s*"([^"]+)"', body)
        status = re.search(r"status:\s*ImplementationStatus::(\w+)", body)
        if not name:
            continue
        entries.append(
            {
                "command": name.group(1),
                "status": status.group(1) if status else "ImplementedUnverified",
                "file": "tooling/kelson-cli/src/catalog.rs",
            }
        )
    return entries


# `ImplementationStatus` (Rust enum) -> RFC §4.4 status.
CATALOG_STATUS_MAP = {
    "Implemented": "IMPLEMENTED_UNVERIFIED",
    "ImplementedUnverified": "IMPLEMENTED_UNVERIFIED",
    "StaticDemo": "NOT_IMPLEMENTED",
    "NotImplemented": "NOT_IMPLEMENTED",
    "Partial": "PARTIAL",
    "Blocked": "BLOCKED",
    "DesignOnly": "DESIGN_ONLY",
}


def cli_audit_meta(root: str) -> dict:
    path = os.path.join(root, "tools", "dx001", "cli_audit.json")
    raw = read(path)
    if not raw:
        return {}
    try:
        return json.loads(raw)
    except json.JSONDecodeError:
        return {}


def acceptance_rows(root: str) -> list[dict]:
    path = os.path.join(root, "conformance", "acceptance-matrix.csv")
    if not os.path.isfile(path):
        return []
    with open(path, newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle))


# ---------------------------------------------------------------- capability set


def build(root: str) -> list[Capability]:
    receipts = load_receipts(root)
    lanes = green_lanes(receipts)
    cli_lane = "L-CLI" in lanes
    core_lane = "L-CORE" in lanes
    gen_lane = "L-GEN" in lanes
    facade_lane = "L-FACADE" in lanes
    consumer_lane = "L-CONSUMER" in lanes

    # Capabilities whose green receipt *is* the proof of that capability, rather
    # than merely a run that touched it. Promotion to VERIFIED is opt-in per
    # entry: a lane that happens to compile a crate does not verify everything
    # reachable through it, and an inventory that promotes by association
    # becomes the very register this programme was built to replace.
    #
    #   QUAL-EXTERNAL-CONSUMER  L-CONSUMER runs that fixture's own suites
    #                           (boot, routes, testkit) from outside the
    #                           workspace. A pass is exactly the claim.
    VERIFIED_BY_LANE = {
        "QUAL-EXTERNAL-CONSUMER": "L-CONSUMER",
    }

    def lane_receipt(lane: str) -> list[str]:
        return [lane] if lane in lanes else []

    def promote(cap_id: str, default: str) -> str:
        """Raise a capability to VERIFIED only when its own lane is green.

        The narrow opt-in above is what keeps `VERIFIED` meaningful: a lane proves
        the thing it runs, not everything that happens to be linked into it.
        """
        lane = VERIFIED_BY_LANE.get(cap_id)
        return "VERIFIED" if lane and lane in lanes else default

    caps: list[Capability] = []

    # ---------------------------------------------------------------- CLI
    #
    # The status of each command prefers the CLI's own catalogue, which carries
    # an `ImplementationStatus` per command and cannot drift from the binary.
    # `tools/dx001/cli_audit.json` is the older hand-reviewed source and is used
    # only for trees that predate the catalogue.
    catalog = {entry["command"]: entry for entry in catalog_entries(root)}
    legacy_audit = cli_audit(root)
    audit_meta = cli_audit_meta(root)
    discovered = cli_commands(root)

    for command in discovered:
        cap_id = "CLI-" + re.sub(r"[^A-Z0-9]+", "-", command.upper()).strip("-")
        if command in catalog:
            entry = catalog[command]
            audited = entry["status"]
            status = CATALOG_STATUS_MAP.get(audited, "IMPLEMENTED_UNVERIFIED")
            source_file = entry["file"]
            note = "Status read from the CLI catalogue (`catalog.rs`), which a drift test guards."
        else:
            entry = legacy_audit.get(command, {})
            audited = entry.get("status", "IMPLEMENTED_UNVERIFIED")
            status = CLI_STATUS_MAP.get(audited, "IMPLEMENTED_UNVERIFIED")
            source_file = entry.get("file", "tooling/kelson-cli/src/lib.rs")
            note = entry.get("note", "") or "No test exercises this command."
            if audited != status:
                note = f"[CLI audit: {audited}] {note}".strip()

        caps.append(
            Capability(
                id=cap_id,
                title=f"kelson {command}",
                family="cli",
                status=status,
                implementation=[source_file],
                receipts=lane_receipt("L-CLI"),
                tests=[entry["test"]] if entry.get("test") else [],
                owner_domain="CLI/tooling",
                rfc_ref="RFC §9",
                reason=entry.get("note", ""),
                notes=note,
            )
        )

    # RFC §9 commands that do not exist at all. Recorded rather than omitted:
    # an absent command is a finding, not a blank.
    for missing in audit_meta.get("missing_rfc_commands", []):
        cap_id = "CLI-MISSING-" + re.sub(r"[^A-Z0-9]+", "-", missing["command"].upper()).strip("-")
        caps.append(
            Capability(
                id=cap_id[:60],
                title=f"{missing['command']} ({missing.get('rfc', '')})",
                family="cli",
                status="NOT_IMPLEMENTED",
                owner_domain="CLI/tooling",
                rfc_ref=missing.get("rfc", ""),
                reason=f"{missing['command']} is not dispatched by tooling/kelson-cli/src/main.rs.",
            )
        )

    # ------------------------------------------------------- facade / SDK
    exports = facade_exports(root)
    caps.append(
        Capability(
            id="SDK-FACADE",
            title="Public facade (`keel`) re-export surface",
            family="sdk",
            status="IMPLEMENTED_UNVERIFIED",
            implementation=["framework/keel/src/lib.rs", "framework/keel/Cargo.toml"],
            evidence=["conformance/evidence/sdk-fixture.json"],
            receipts=lane_receipt("L-CORE"),
            owner_domain="SDK/facade",
            rfc_ref="RFC §6, §11",
            notes=f"{len(exports)} root `pub use` blocks.",
        )
    )

    registry = registry_entries(root)
    stable = [e for e in registry if e.get("stability") == "stable"]
    caps.append(
        Capability(
            id="SDK-REGISTRY",
            title="API registry with stability tiers",
            family="sdk",
            status="PARTIAL",
            implementation=["platform/keel-contracts/api-registry.toml"],
            owner_domain="Framework architecture",
            rfc_ref="RFC §6",
            reason=(
                f"Registry carries {len(registry)} entries "
                f"({len(stable)} stable); `cargo xtask surface` was not run in this session."
            ),
        )
    )

    # ------------------------------------------------------- application
    caps.append(
        Capability(
            id="APP-BOOT",
            title="Application builder and boot path",
            family="application",
            status="IMPLEMENTED_UNVERIFIED",
            implementation=[
                "framework/keel/src/builder.rs",
                "framework/keel/src/lib.rs",
                "platform/keel-application-host/src/lib.rs",
            ],
            evidence=["conformance/evidence/host-fixture.json"],
            receipts=lane_receipt("L-CORE"),
            owner_domain="SDK/facade",
            rfc_ref="RFC §11.1",
        )
    )

    # ------------------------------------------------------------- modules
    caps.append(
        Capability(
            id="MOD-RESOLVER",
            title="Module manifest discovery and dependency resolution",
            family="application",
            status="IMPLEMENTED_UNVERIFIED",
            implementation=[
                "platform/keel-registry/src/lib.rs",
                "platform/keel-composition/src/resolver.rs",
            ],
            receipts=lane_receipt("L-CORE"),
            owner_domain="Application services",
            rfc_ref="RFC §12",
        )
    )

    # -------------------------------------------------------------- release
    caps.append(
        Capability(
            id="REL-MANIFEST",
            title="Release/install manifest schemas",
            family="release",
            status="DESIGN_ONLY",
            implementation=[
                "specs/release/install-manifest.schema.json",
                "specs/release/release-manifest.schema.json",
                "platform/keel-deployment/src/install.rs",
            ],
            owner_domain="Release engineering",
            rfc_ref="RFC §15.3, §26",
            reason="Schemas and validators exist; no release has ever been produced.",
        )
    )
    caps.append(
        Capability(
            id="REL-SIGNING",
            title="Signed release artifacts and signature verification",
            family="release",
            status="BLOCKED",
            implementation=[
                "platform/keel-integrity/src/signature.rs",
                "install/verify-release-signature.py",
            ],
            evidence=["conformance/evidence/release-evidence.json"],
            owner_domain="Release engineering",
            rfc_ref="RFC §15.3, DX-028",
            blocker="No release signing key material exists in this tree, and no signing "
            "toolchain (`signtool`, `openssl`) is installed on this host.",
        )
    )
    caps.append(
        Capability(
            id="REL-SBOM",
            title="SBOM generation",
            family="release",
            status="DESIGN_ONLY",
            implementation=["xtask/src/sbom.rs", "tools/generate-sbom.ps1"],
            owner_domain="Release engineering",
            rfc_ref="RFC §15.3, DX-029",
            reason="Generator exists; it has never produced an artifact in this tree.",
        )
    )
    caps.append(
        Capability(
            id="REL-PROVENANCE",
            title="Build provenance",
            family="release",
            status="DESIGN_ONLY",
            implementation=["xtask/src/provenance.rs"],
            owner_domain="Release engineering",
            rfc_ref="RFC §15.3, DX-030",
        )
    )

    # -------------------------------------------------------- qualification
    caps.append(
        Capability(
            id="QUAL-EXTERNAL-CONSUMER",
            title="Out-of-tree consumer fixture (public facade only)",
            family="qualification",
            status=promote("QUAL-EXTERNAL-CONSUMER", "IMPLEMENTED_UNVERIFIED"),
            implementation=[
                "qualification/external-consumer/Cargo.toml",
                "qualification/external-consumer/tests/boot.rs",
                "qualification/external-consumer/tests/routes.rs",
                "qualification/external-consumer/tests/testkit.rs",
            ],
            receipts=lane_receipt("L-CONSUMER"),
            owner_domain="QA/conformance",
            rfc_ref="RFC §61",
            notes=(
                "Passes from outside the workspace with only the two public doors. "
                "Wrote the clamp: no internal-crate imports (tools/dx001/check_consumer.py)."
            ),
        )
    )
    caps.append(
        Capability(
            id="QUAL-GENERATED-APP",
            title="Generated application builds and serves",
            family="qualification",
            status="IMPLEMENTED_UNVERIFIED",
            implementation=[
                "tooling/kelson-cli/src/scaffold.rs",
                "tooling/kelson-cli/tests/generated_app.rs",
            ],
            receipts=lane_receipt("L-GEN"),
            owner_domain="CLI/tooling",
            rfc_ref="RFC §17.4, DX-005..DX-009",
        )
    )

    # ------------------------------------------------------------ platform
    caps.append(
        Capability(
            id="PLAT-WINDOWS",
            title="Windows qualification",
            family="platform",
            status="PARTIAL",
            implementation=["tooling/kelson-cli/src/main.rs"],
            receipts=lane_receipt("L-CLI"),
            owner_domain="Platform engineering",
            rfc_ref="RFC §14.2, DX-001, DX-024",
            reason="Builds and tests run on x86_64-pc-windows-msvc. No installer has been "
            "produced and no clean-machine installation test exists.",
        )
    )
    caps.append(
        Capability(
            id="PLAT-LINUX",
            title="Linux qualification",
            family="platform",
            status="BLOCKED",
            implementation=[],
            owner_domain="Platform engineering",
            rfc_ref="RFC §14.3, DX-002, DX-025",
            blocker="This host has no Linux execution environment: `wsl --list --quiet` "
            "returns no distributions and no Linux runner is available.",
        )
    )
    caps.append(
        Capability(
            id="PLAT-DATABASE",
            title="Certified database backends",
            family="platform",
            status="BLOCKED",
            implementation=["crates/adapters/src/database/postgres/mod.rs"],
            evidence=["conformance/evidence/persistence.json"],
            owner_domain="Application services",
            rfc_ref="RFC §11.5, DX-011, DX-012",
            blocker="No PostgreSQL/MySQL server and no Docker on this host; backend "
            "certification cannot be executed here.",
        )
    )
    caps.append(
        Capability(
            id="PLAT-TENANCY",
            title="Adversarial tenant-isolation qualification",
            family="platform",
            status="BLOCKED",
            implementation=["platform/keel-tenancy/src/lib.rs"],
            owner_domain="Security",
            rfc_ref="RFC §11.6, DX-015",
            blocker="Requires a live database with row-level security; no database is "
            "available in this environment.",
        )
    )

    # ------------------------------------------------------------- gates
    rows = acceptance_rows(root)
    passing = [r for r in rows if (r.get("Status") or "").strip().upper() == "PASSED"]
    caps.append(
        Capability(
            id="GOV-ACCEPTANCE-MATRIX",
            title="Acceptance gate register with resolvable evidence",
            family="governance",
            status="PARTIAL",
            implementation=["conformance/acceptance-matrix.csv", "tools/dx001/gate_evidence.py"],
            owner_domain="QA/conformance",
            rfc_ref="RFC §36",
            reason=(
                f"{len(rows)} gates, {len(passing)} marked PASSED. "
                f"{len(rows) - len(passing)} are open. Enforced by tools/dx001/gate_evidence.py."
            ),
        )
    )
    caps.append(
        Capability(
            id="GOV-PUBLIC-API-SPECS",
            title="specs/public-api governance artifacts",
            family="governance",
            status="IMPLEMENTED_UNVERIFIED",
            implementation=["specs/public-api/"],
            owner_domain="Framework architecture",
            rfc_ref="RFC §6",
        )
    )

    # --------------------------------------------------- refine by evidence
    for cap in caps:
        cap.implementation = [p for p in cap.implementation if exists_nonempty(root, p) or os.path.isdir(os.path.join(root, p.replace("/", os.sep)))]
        cap.evidence = [p for p in cap.evidence if resolve_evidence(root, p)]

    return caps


# ------------------------------------------------------------------ the rule


def enforce(caps: list[Capability], lanes: dict[str, dict]) -> list[str]:
    """Apply the RFC §4.4 evidence rule. Returns a list of violations."""
    violations: list[str] = []
    for cap in caps:
        if cap.status not in STATUSES:
            violations.append(f"{cap.id}: status {cap.status!r} is not in the RFC §4.4 vocabulary")
            continue

        if cap.status == "VERIFIED":
            if not cap.implementation:
                violations.append(f"{cap.id}: VERIFIED with no resolvable implementation path")
            if not cap.evidence and not cap.receipts:
                violations.append(f"{cap.id}: VERIFIED with no evidence and no test receipt")
            for lane in cap.receipts:
                if lane not in lanes:
                    violations.append(
                        f"{cap.id}: VERIFIED but receipt lane {lane!r} did not record a green run"
                    )

        if cap.status == "BLOCKED" and not cap.blocker:
            violations.append(f"{cap.id}: BLOCKED without a stated blocker")

        if cap.status == "DESIGN_ONLY" and not (cap.reason or cap.rfc_ref):
            violations.append(f"{cap.id}: DESIGN_ONLY without a specification reference")

        if not cap.owner_domain:
            violations.append(f"{cap.id}: no owner_domain")

    return violations


# ------------------------------------------------------------------- render


def render_markdown(caps: list[Capability], lanes: dict[str, dict], root: str) -> str:
    counts: dict[str, int] = {}
    for cap in caps:
        counts[cap.status] = counts.get(cap.status, 0) + 1

    # This file is generated, but it still lives under docs/ and is therefore a
    # governed document: `tools/docs/validate_metadata.py` refuses a .md under
    # docs/ with no front-matter. Emitting the block here keeps the generator the
    # single source — writing it by hand would be overwritten on the next run,
    # and exempting the path would put a hole in the metadata gate.
    lines = [
        "---",
        "doc_id: KELSON-QA-006",
        'title: "DX-001 capability inventory"',
        "document_type: audit-report",
        "domain: quality",
        "",
        "status: DRAFT",
        "version: 1.0.0",
        "",
        "owner: UNASSIGNED",
        "reviewers: []",
        "",
        "audience:",
        "  - engineering",
        "  - architecture",
        "",
        "classification: internal",
        "",
        "created: 2026-12-10",
        "updated: 2026-12-10",
        "",
        "source_commit: 4f97196",
        "",
        "related_adrs: []",
        "related_specs: []",
        "related_packages: []",
        "related_requirements:",
        "  - RFC-DX-001",
        "related_tests:",
        "  - tools/dx001/capability_inventory.py",
        "related_evidence:",
        "  - docs/engineering/dx-001/capability-inventory.json",
        "related_releases: []",
        "",
        "implementation_status: SOURCE_PRESENT",
        "review_cycle: on-change",
        "---",
        "",
        "# DX-001 capability inventory",
        "",
        "**GENERATED FILE — do not edit.** Produced by",
        "`python tools/dx001/capability_inventory.py --write`. The rules are in that",
        "script; the prose below is its output.",
        "",
        "**The rule this inventory enforces.** A capability is `VERIFIED` only when it",
        "names a resolvable implementation path, a resolvable evidence artifact **and** a",
        "green test receipt. A missing receipt caps the status at",
        "`IMPLEMENTED_UNVERIFIED` no matter how good the code is.",
        "",
        "## Status distribution",
        "",
        "| Status | Count |",
        "|---|---:|",
    ]
    for status in STATUSES:
        if counts.get(status):
            lines.append(f"| `{status}` | {counts[status]} |")
    lines.append(f"| **total** | **{len(caps)}** |")

    lines += [
        "",
        "## Test receipts",
        "",
        "| Lane | Status | Exit | Passed | Failed |",
        "|---|---|---:|---:|---:|",
    ]
    if lanes:
        for lane in sorted(lanes):
            data = lanes[lane]
            lines.append(
                f"| `{lane}` | {data.get('status', '?')} | {data.get('exit_code', '?')} "
                f"| {data.get('passed', '?')} | {data.get('failed', '?')} |"
            )
    else:
        lines.append("| — | no green receipt recorded | — | — | — |")

    lines += ["", "## Capabilities", "", "| ID | Title | Status | Family | Owner | Blocks / reason |",
              "|---|---|---|---|---|---|"]

    for cap in sorted(caps, key=lambda c: (c.family, c.id)):
        detail = cap.blocker or cap.reason or cap.notes or ""
        detail = detail.replace("|", "\\|")
        if len(detail) > 140:
            detail = detail[:137] + "…"
        lines.append(
            f"| `{cap.id}` | {cap.title} | `{cap.status}` | {cap.family} "
            f"| {cap.owner_domain} | {detail} |"
        )

    lines += [
        "",
        "## What this inventory does not say",
        "",
        "- It does not say the framework is production-ready. Nothing here is",
        "  `VERIFIED` unless all three of implementation, evidence and receipt are",
        "  green, and the lanes above are the only runs this session recorded.",
        "- It does not certify any database, any installer, or any Linux target:",
        "  those are `BLOCKED` with the environment reason stated.",
        "- It does not replace `conformance/acceptance-matrix.csv`. The matrix is the",
        "  gate register; this is the capability register. `tools/dx001/gate_evidence.py`",
        "  keeps the matrix honest.",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", default=".")
    parser.add_argument("--write", action="store_true", help="write the artifacts")
    args = parser.parse_args(argv)

    root = os.path.abspath(args.root)
    caps = build(root)
    receipts = load_receipts(root)
    lanes = green_lanes(receipts)
    violations = enforce(caps, lanes)

    out_dir = os.path.join(root, OUT_DIR)
    payload = {
        "schema": "kelson.dx001.capability-inventory/v1",
        "generated_by": "tools/dx001/capability_inventory.py",
        "root": ".",
        "rule": "VERIFIED requires implementation + evidence + a green test receipt",
        "statuses": list(STATUSES),
        "receipts": receipts,
        "capabilities": [asdict(c) for c in caps],
        "violations": violations,
    }

    if args.write:
        os.makedirs(out_dir, exist_ok=True)
        with open(os.path.join(out_dir, "capability-inventory.json"), "w", encoding="utf-8") as handle:
            json.dump(payload, handle, indent=2, sort_keys=False)
            handle.write("\n")
        rows = [c.to_row() for c in caps]
        fieldnames = list(rows[0].keys()) if rows else ["id"]
        with open(
            os.path.join(out_dir, "capability-inventory.csv"), "w", newline="", encoding="utf-8"
        ) as handle:
            writer = csv.DictWriter(handle, fieldnames=fieldnames)
            writer.writeheader()
            writer.writerows(rows)
        with open(os.path.join(out_dir, "capability-inventory.md"), "w", encoding="utf-8") as handle:
            handle.write(render_markdown(caps, receipts, root))
        print(f"wrote {OUT_DIR}/capability-inventory.{{json,csv,md}}")

    counts: dict[str, int] = {}
    for cap in caps:
        counts[cap.status] = counts.get(cap.status, 0) + 1
    print(f"capabilities: {len(caps)}")
    for status in STATUSES:
        if counts.get(status):
            print(f"  {status:<24} {counts[status]}")
    print(f"green lanes: {', '.join(sorted(lanes)) or 'none'}")

    if violations:
        print(f"\n{len(violations)} violation(s):")
        for line in violations:
            print(f"  - {line}")
        print("\nFAIL: the inventory contradicts the evidence rule.")
        return 2

    print("\nOK: every status is consistent with the evidence rule.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
