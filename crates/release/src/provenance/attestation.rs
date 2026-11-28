use super::build_provenance::InTotoStatement;
use crate::manifest::ReleaseManifest;

pub struct AttestationVerifier;

impl AttestationVerifier {
    pub fn verify_builder(statement: &InTotoStatement, allowed_builder_id: &str) -> bool {
        statement.predicate.builder.id == allowed_builder_id
    }

    pub fn verify_subject_digest(
        statement: &InTotoStatement,
        subject_name: &str,
        expected_sha256: &str,
    ) -> bool {
        statement.subject.iter().any(|subject| {
            subject.name == subject_name
                && subject
                    .digest
                    .get("sha256")
                    .is_some_and(|digest| digest.as_str() == expected_sha256)
        })
    }

    /// Validate the provenance structure required by KF15.02. This checks
    /// declarations and binding, not a reproducible rebuild; independent
    /// rebuild evidence is a separate release gate.
    pub fn verify_complete_build_provenance(
        statement: &InTotoStatement,
        allowed_builder_id: &str,
    ) -> Result<(), String> {
        if statement.r#type != "https://in-toto.io/Statement/v1" {
            return Err("unsupported in-toto statement type".into());
        }
        if statement.predicate_type != "https://slsa.dev/provenance/v1" {
            return Err("unsupported SLSA predicate type".into());
        }
        if !Self::verify_builder(statement, allowed_builder_id) {
            return Err("builder identity is not approved".into());
        }
        let revision = statement.predicate.source_revision.as_str();
        if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("source revision must be a full 40- or 64-character hex commit".into());
        }
        for required in ["os", "architecture", "target", "rustc", "cargo"] {
            if statement
                .predicate
                .build_environment
                .get(required)
                .is_none_or(|v| v.trim().is_empty())
            {
                return Err(format!("build environment is missing {required}"));
            }
        }
        if statement.predicate.build_steps.is_empty()
            || statement
                .predicate
                .build_steps
                .iter()
                .any(|step| step.trim().is_empty())
        {
            return Err("build steps must be non-empty and explicit".into());
        }
        if statement.predicate.dependency_digests.is_empty() {
            return Err("dependency digests are required".into());
        }
        for (name, digest) in &statement.predicate.dependency_digests {
            if name.trim().is_empty() || !valid_sha256(digest) {
                return Err(format!("dependency digest is invalid for {name:?}"));
            }
        }
        if statement.predicate.artifact_digests.is_empty() {
            return Err("artifact digests are required".into());
        }
        for (name, digest) in &statement.predicate.artifact_digests {
            if name.trim().is_empty() || !valid_sha256(digest) {
                return Err(format!("artifact digest is invalid for {name:?}"));
            }
            if !Self::verify_subject_digest(statement, name, digest) {
                return Err(format!(
                    "artifact {name:?} is not bound to the matching in-toto subject digest"
                ));
            }
        }
        Ok(())
    }

    /// Cross-check that all release artifacts and the manifest's referenced
    /// evidence appear as exact in-toto subjects.
    pub fn verify_manifest_subjects(
        statement: &InTotoStatement,
        manifest: &ReleaseManifest,
        manifest_path: &str,
        manifest_sha256: &str,
    ) -> Result<(), String> {
        if !Self::verify_subject_digest(statement, manifest_path, manifest_sha256) {
            return Err("release manifest digest is missing from provenance subjects".into());
        }
        for artifact in &manifest.artifacts {
            if !Self::verify_subject_digest(
                statement,
                &artifact.relative_path,
                &artifact.sha256_hex,
            ) {
                return Err(format!(
                    "artifact {:?} is missing from provenance subjects",
                    artifact.name
                ));
            }
        }
        for evidence in [manifest.sbom.as_ref(), manifest.provenance.as_ref()]
            .into_iter()
            .flatten()
        {
            if !Self::verify_subject_digest(
                statement,
                &evidence.relative_path,
                &evidence.sha256_hex,
            ) {
                return Err(format!(
                    "evidence {:?} is missing from provenance subjects",
                    evidence.relative_path
                ));
            }
        }
        Ok(())
    }
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
