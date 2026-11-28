#!/usr/bin/env python3
"""Source-contract audit for KF15 release trust and installation safety.

This guard detects accidental removal of critical source boundaries. It does not
replace Rust compilation, cryptographic runtime tests, or platform integration.
"""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any


def audit_repository(root: Path) -> dict[str, Any]:
    root = root.resolve()
    checks: list[dict[str, str]] = []

    def require(label: str, relative: str, fragments: tuple[str, ...]) -> None:
        source = (root / relative).read_text(encoding="utf-8")
        missing = [fragment for fragment in fragments if fragment not in source]
        checks.append({
            "name": label,
            "status": "PASS" if not missing else "FAIL",
            "detail": "all source contracts present" if not missing else f"missing: {missing}",
        })

    def require_absent(label: str, relative: str, fragments: tuple[str, ...]) -> None:
        source = (root / relative).read_text(encoding="utf-8")
        found = [fragment for fragment in fragments if fragment in source]
        checks.append({
            "name": label,
            "status": "PASS" if not found else "FAIL",
            "detail": "unsafe fallback absent" if not found else f"found: {found}",
        })

    release = "crates/release/src"
    deployment = "platform/keel-deployment/src"
    require("KF15.01 manifest schema and signing context", f"{release}/manifest/release_manifest.rs", (
        "RELEASE_MANIFEST_SCHEMA_V2", "RELEASE_SIGNATURE_CONTEXT", "migration_compatibility",
        "required_runtime_generation", "validate_relative_path", "validate_sha256",
    ))
    require("KF15.02 in-toto/SLSA provenance", f"{release}/provenance/attestation.rs", (
        "https://in-toto.io/Statement/v1", "https://slsa.dev/provenance/v1",
        "artifact_digests", "source_revision", "dependency_digests",
    ))
    require("KF15.02 signing key isolation API", f"{release}/signing/signer.rs", (
        "sign_ed25519", "sign_ed25519_for_role",
    ))
    require("KF15.03 SBOM and scanner policy", f"{release}/sbom.rs", (
        "CycloneDX", "UnknownLicensePolicy", "maximum_severity", "database_updated_at_utc",
        "SignedVulnerabilityScanReport", "sbom_sha256",
    ))
    require("KF15.04 cryptographic release verification", f"{release}/trust_root.rs", (
        "UnparsedPublicKey", "ED25519", "apply_signed_crl", "last_crl_version",
        "verify_release_quorum_for_roles",
    ))
    require("KF15.04 Ed25519-only envelope verification", f"{release}/signing/signature_verifier.rs", (
        "ED25519", "verify_signature", "get_public_key", "decode_hex",
    ))
    require("KF15.04 TUF role/metadata chain", f"{deployment}/tuf.rs", (
        "TufRole::Timestamp", "TufRole::Snapshot", "TufRole::Targets", "sha256",
        "prev.timestamp_version", "expires_epoch_secs",
    ))
    require("KF15.05 transactional installer journal", f"{deployment}/transaction.rs", (
        "InstallJournalStore", "expected_revision", "InstallPhase::ActivationIntent", "expected_active",
        "recover", "health_check",
    ))
    require("KF15.05 cross-process deployment lock", f"{deployment}/lock.rs", (
        "create_new(true)", "token: String", "expired", "break_expired",
    ))
    require("KF15.06 signed uninstall ownership", f"{deployment}/uninstall.rs", (
        "SignedUninstallOwnershipManifest", "symlink_metadata", "preserved_paths",
        "resume_verified", "UninstallJournal",
    ))
    require("KF15.07 quorum-based channel governance", f"{deployment}/channel_governance.rs", (
        "role_quorum", "require_distinct_actors", "require_distinct_keys",
        "is_authorized_for_role", "compare_and_swap", "evidence_bundle_sha256",
    ))
    require("KF15.07 content-addressed evidence", f"{deployment}/channel_governance.rs", (
        "create_new(true)", "content-addressed", "sha256",
    ))
    require("KF15.07 contiguous channel anti-rollback", f"{deployment}/channel_governance.rs", (
        "checked_add(1)", "channel sequence must be contiguous", "channel head sequence must be contiguous",
        "channel head store refuses semantic-version rollback",
    ))
    require("Canonical lowercase SHA-256 across release boundaries", f"{release}/manifest/release_manifest.rs", (
        "lowercase hexadecimal characters", "(b'a'..=b'f').contains(&b)",
    ))
    require("Canonical digest comparison across provenance and TUF", f"{release}/provenance/attestation.rs", (
        "digest.as_str() == expected_sha256", "(b'a'..=b'f').contains(&b)",
    ))
    require("Canonical lowercase digests in TUF and uninstall", f"{deployment}/tuf.rs", (
        "lowercase SHA-256 digest", "(b'a'..=b'f').contains(&b)",
    ))
    require("SBOM digest requires exact canonical match", f"{release}/sbom.rs", (
        "report.sbom_sha256 != sbom_sha256", "(b'a'..=b'f').contains(&b)",
    ))
    for schema_name in ("release-manifest", "install-manifest", "channel-promotion", "uninstall-ownership"):
        require(f"{schema_name} SHA-256 schema is lowercase canonical", f"specs/release/{schema_name}.schema.json", (
            "^[a-f0-9]{64}$",
        ))
    require("Trust-root role authorization", "platform/keel-integrity/src/signature.rs", (
        "roles: BTreeMap", "is_authorized_for_role", "unknown key",
    ))
    require("Strict installer refuses diagnostic trust mode", f"{deployment}/install.rs", (
        "verify_install_release_strict", "TrustPolicyMode::Enforce", "record-only trust roots are diagnostic only",
    ))
    require("Rust SLSA parser rejects duplicate JSON members recursively", f"{deployment}/install.rs", (
        "struct StrictJsonValue", "duplicate JSON object member", "let parsed: StrictJsonValue = serde_json::from_str(raw)",
    ))
    require("Unix installer verifies pinned release signatures", "install/install.sh", (
        "KELSON_RELEASE_TRUST_DIR", "verify-release-signature.py", "install-manifest.json.sig",
        "provenance_signature", "REQUIRE_PROVENANCE=1",
    ))
    require("Windows installer verifies pinned release signatures", "install/install.ps1", (
        "KELSON_RELEASE_TRUST_DIR", "verify-release-signature.py", "install-manifest.json.sig",
        "ProvenanceSignaturePath", "$RequireProvenance = $true", "'0' { $RequireProvenance = $false }",
    ))
    require("Signed installer integration scenarios", "install/tests/run.sh", (
        "refuses a missing manifest signature", "provenance by default", "provenance signature and complete manifest subject set verified",
    ))
    require("Installer signature verifier is strict and pinned", "install/verify-release-signature.py", (
        "object_pairs_hook=unique_object", "ed25519", "KEY_ID_RE", "openssl", "pkeyutl", "read_regular_file", "read_trust_directory",
    ))
    require_absent("SBOM script has no success-masking fallback", "tools/generate-sbom.sh", (
        "|| true", "|| :",
    ))
    require_absent("PowerShell provenance does not claim unverified reproducibility", "tools/generate-provenance.ps1", (
        "reproducible=$true", "reproducible = $true",
    ))

    schema_files = [
        "specs/release/release-manifest.schema.json",
        "specs/release/install-manifest.schema.json",
        "specs/release/signature-envelope.schema.json",
        "specs/release/channel-promotion.schema.json",
        "specs/release/uninstall-ownership.schema.json",
        "specs/release/sbom-policy.schema.json",
    ]
    schemas_ok = True
    schema_details = []
    for relative in schema_files:
        try:
            schema = json.loads((root / relative).read_text(encoding="utf-8"))
            if schema.get("$schema") != "https://json-schema.org/draft/2020-12/schema":
                raise ValueError("unexpected JSON Schema dialect")
            try:
                import jsonschema
                jsonschema.Draft202012Validator.check_schema(schema)
                schema_details.append(f"{relative}: valid Draft 2020-12 schema")
            except ImportError:
                schema_details.append(f"{relative}: valid JSON and Draft 2020-12 dialect; metaschema validator unavailable")
        except Exception as exc:  # audit report should retain the concrete reason
            schemas_ok = False
            schema_details.append(f"{relative}: {exc}")
    checks.append({"name": "KF15 JSON schemas", "status": "PASS" if schemas_ok else "FAIL", "detail": "; ".join(schema_details)})

    prod_example = root / "trust/examples/release-signing.production.example.toml"
    prod_text = prod_example.read_text(encoding="utf-8")
    checks.append({
        "name": "Production trust-root template is explicit and non-deployable",
        "status": "PASS" if '[policy]' in prod_text and 'mode = "enforce"' in prod_text and "REPLACE_" in prod_text else "FAIL",
        "detail": "enforce policy and invalid provisioning placeholders are documented",
    })

    passed = sum(item["status"] == "PASS" for item in checks)
    failed = len(checks) - passed
    return {
        "phase": "KF15",
        "overall_status": "SOURCE_CONTRACTS_PASS" if failed == 0 else "SOURCE_CONTRACTS_FAIL",
        "checks_passed": passed,
        "checks_failed": failed,
        "native_rust": "NOT_RUN",
        "live_signing_kms": "NOT_RUN",
        "platform_install_uninstall": "NOT_RUN",
        "checks": checks,
        "limitations": [
            "Static source checks do not prove Rust compilation or runtime behavior.",
            "JSON Schema metaschema validation runs only when the jsonschema Python package is installed; CI pins it explicitly.",
            "KMS/HSM signing, scanner execution, OS service activation and safe filesystem deletion need platform adapters and live qualification.",
            "A file-backed lock/journal is a local-host implementation, not a distributed fleet lock or object-lock/WORM service.",
        ],
    }


def main() -> int:
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--json", action="store_true", help="print machine-readable audit")
    args = parser.parse_args()
    report = audit_repository(args.root)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        for row in report["checks"]:
            print(f"[{row['status']}] {row['name']}: {row['detail']}")
        print(f"KF15 {report['overall_status']}: {report['checks_passed']}/{len(report['checks'])} source checks")
        print(f"Runtime qualification: native Rust={report['native_rust']}, KMS/HSM={report['live_signing_kms']}, OS install/uninstall={report['platform_install_uninstall']}")
    return 0 if report["checks_failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
