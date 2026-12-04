//! RF12 â€” the signed executable-artifact manifest.
//!
//! `kelson-artifact-verification/v1` binds a *verification report* and an
//! executable *bundle* digest to a generation. It does not say which handler
//! bytes that bundle is supposed to contain, so a verifier could sign a bundle
//! and a materializer could still hand the serving plane different handlers.
//! This module is the missing document: the publisher signs the exact
//! `handler_id -> sha256` set (plus ABI, module identity, dependency closure and
//! build provenance), and the serving host refuses to admit a handler table that
//! differs from the signed claim by one byte.
//!
//! The module is deliberately split into two halves:
//!
//! * [`ExecutableArtifactManifest`] and [`VerifiedExecutableManifest::admit_handlers`]
//!   need no keys â€” they are the byte-level binding check, and a materializer
//!   that returns altered bytes is refused here even if the signature step
//!   already succeeded.
//! * [`verify_signed`] is the cryptographic gate (Ed25519 envelope against the
//!   pinned [`TrustRoot`], signer role, revocation, ABI and identity). A port
//!   must call it *before* returning `VerifiedRuntimeArtifact`; the digest it
//!   yields is what RF12 folds into the generation binding.

use keel_contracts::RuntimeGenerationRef;
use keel_foundation::AppError;
use keel_integrity::signature::{sha256_hex, SignatureEnvelope, TrustRoot};
use serde::{Deserialize, Serialize};

/// The trust-root role a key must hold to sign an executable manifest.
///
/// Separate from `host-identity` / `artifact-key-release`: authorising a host to
/// prove what it is must not authorise it to ship code. An absent role is not
/// authorisation (`TrustRoot::is_authorized_for_role` returns false), so a trust
/// root that never mentions this role fails closed.
pub const EXECUTABLE_ARTIFACT_ROLE: &str = "executable-artifact";

/// Must equal [`ExecutableArtifactManifest::schema`]; a v2 document needs a
/// reader that knows what changed, so an unknown schema is refused rather than
/// best-effort parsed.
pub const EXECUTABLE_MANIFEST_SCHEMA: &str = "kelson.executable-manifest.v1";

/// One executable unit and the digest of the exact bytes published for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutableHandler {
    pub id: String,
    /// Lowercase hex SHA-256 of the handler's executable bytes.
    pub sha256: String,
}

/// A module (or dependency) participating in the executable closure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutableModule {
    pub name: String,
    pub version: String,
    /// Digest of the module's own artifact. For the subject module this is the
    /// module artifact; for a closure entry it is that dependency's artifact.
    pub sha256: String,
}

/// Who built these bytes and from what, so a verdict can be reproduced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildProvenance {
    pub builder: String,
    pub source_commit: String,
    /// Whether the build is reproducible (same inputs -> same bundle digest).
    pub reproducible: bool,
}

/// The signed statement. Every field that can change what code runs is here, so
/// the signature covers it; `deny_unknown_fields` stops a publisher adding a
/// field the reader would silently ignore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutableArtifactManifest {
    pub schema: String,
    /// The generation these bytes are for. Bound, not advisory.
    pub generation: RuntimeGenerationRef,
    /// The ABI the handlers were compiled against, e.g. `kelson.handler.v1`.
    pub abi: String,
    pub module: ExecutableModule,
    /// Every dependency whose code is linked into the bundle. Sorted on the
    /// canonical encoding, so reordering the document does not change its digest.
    pub dependency_closure: Vec<ExecutableModule>,
    pub build_provenance: BuildProvenance,
    /// Must equal `RuntimeGenerationRef::sha256`'s executable bundle digest.
    pub executable_bundle_sha256: String,
    /// The complete handler set. No handler outside this list may be published.
    pub handlers: Vec<ExecutableHandler>,
}

impl ExecutableArtifactManifest {
    /// Digest of the manifest's canonical form. Sorted handler/closure order and
    /// a versioned preimage, so the same manifest always yields the same digest
    /// regardless of how the publisher ordered its arrays.
    pub fn canonical_digest(&self) -> String {
        let mut handlers = self.handlers.clone();
        handlers.sort_by(|a, b| a.id.cmp(&b.id));
        let mut closure = self.dependency_closure.clone();
        closure.sort_by(|a, b| {
            (a.name.as_str(), a.version.as_str()).cmp(&(b.name.as_str(), b.version.as_str()))
        });
        let canonical = ExecutableArtifactManifest {
            schema: self.schema.clone(),
            generation: self.generation.clone(),
            abi: self.abi.clone(),
            module: self.module.clone(),
            dependency_closure: closure,
            build_provenance: self.build_provenance.clone(),
            executable_bundle_sha256: self.executable_bundle_sha256.clone(),
            handlers,
        };
        let mut preimage = Vec::from(&b"kelson-executable-manifest/v1\0"[..]);
        preimage.extend_from_slice(
            &serde_json::to_vec(&canonical).expect("an executable manifest always serializes"),
        );
        sha256_hex(&preimage)
    }

    /// Structural validation independent of any signature: digests are hex, the
    /// handler set is non-empty and has no duplicate ids, the closure has no
    /// duplicate module identities. Shape errors are a publisher bug, so they are
    /// `validation` (never retried as a transient outage).
    fn validate_shape(&self) -> Result<(), AppError> {
        if self.schema != EXECUTABLE_MANIFEST_SCHEMA {
            return Err(AppError::validation(format!(
                "executable manifest schema {:?} is not {EXECUTABLE_MANIFEST_SCHEMA:?}",
                self.schema
            )));
        }
        self.generation.validate()?;
        if self.abi.trim().is_empty() || self.abi.len() > 128 {
            return Err(AppError::validation(
                "executable manifest ABI tag must be 1..128 characters",
            ));
        }
        require_sha256("module digest", &self.module.sha256)?;
        if self.module.name.trim().is_empty() || self.module.version.trim().is_empty() {
            return Err(AppError::validation(
                "executable manifest module name and version must not be blank",
            ));
        }
        require_sha256("executable bundle digest", &self.executable_bundle_sha256)?;
        if self.handlers.is_empty() {
            return Err(AppError::validation(
                "an executable manifest must attest at least one handler",
            ));
        }
        let mut seen_ids = std::collections::BTreeSet::new();
        for handler in &self.handlers {
            if handler.id.trim().is_empty() {
                return Err(AppError::validation(
                    "executable handler id must not be blank",
                ));
            }
            if !seen_ids.insert(handler.id.as_str()) {
                return Err(AppError::validation(format!(
                    "executable handler {:?} is attested twice",
                    handler.id
                )));
            }
            require_sha256("executable handler digest", &handler.sha256)?;
        }
        let mut seen_modules = std::collections::BTreeSet::new();
        for dependency in &self.dependency_closure {
            if !seen_modules.insert((dependency.name.as_str(), dependency.version.as_str())) {
                return Err(AppError::validation(format!(
                    "dependency {:?} {} appears twice in the closure",
                    dependency.name, dependency.version
                )));
            }
            require_sha256("dependency digest", &dependency.sha256)?;
        }
        if self.build_provenance.builder.trim().is_empty()
            || self.build_provenance.source_commit.trim().is_empty()
        {
            return Err(AppError::validation(
                "executable manifest build provenance must name a builder and a source commit",
            ));
        }
        Ok(())
    }
}

/// A manifest whose signature, signer role, ABI, identity and bundle binding
/// have been checked. Only this type may gate handler admission, so "verified"
/// is a type-level claim rather than a boolean someone forgets to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedExecutableManifest {
    manifest: ExecutableArtifactManifest,
    signer_key_id: String,
    digest: String,
}

impl VerifiedExecutableManifest {
    pub fn manifest(&self) -> &ExecutableArtifactManifest {
        &self.manifest
    }

    /// The key id that signed it, for the activation record.
    pub fn signer_key_id(&self) -> &str {
        &self.signer_key_id
    }

    /// The digest to fold into the generation binding (RF12).
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The byte-level binding check: every signed handler must be present with
    /// the exact signed digest, and **no other handler may be present**. The
    /// second half is the one that matters â€” an altered handler is one thing,
    /// but an *extra* handler is unsigned code entering the serving table.
    ///
    /// `materialized` is what the trusted materializer actually produced. It has
    /// to hash real bytes; this function cannot, and does not, trust a digest
    /// copied from a manifest.
    pub fn admit_handlers<I, K, V>(&self, materialized: I) -> Result<(), AppError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let produced: std::collections::BTreeMap<String, String> = materialized
            .into_iter()
            .map(|(id, digest)| (id.as_ref().to_string(), digest.as_ref().to_string()))
            .collect();
        let signed: std::collections::BTreeMap<String, String> = self
            .manifest
            .handlers
            .iter()
            .map(|handler| (handler.id.clone(), handler.sha256.clone()))
            .collect();

        for (id, signed_digest) in &signed {
            match produced.get(id) {
                None => {
                    return Err(AppError::validation(format!(
                        "ERR_EXECUTABLE_HANDLER_MISSING: signed handler {id:?} was not materialized"
                    )))
                }
                Some(actual) if actual != signed_digest => {
                    return Err(AppError::denied(format!(
                        "ERR_EXECUTABLE_HANDLER_ALTERED: handler {id:?} bytes do not match the signed manifest"
                    )))
                }
                Some(_) => {}
            }
        }
        for id in produced.keys() {
            if !signed.contains_key(id) {
                return Err(AppError::denied(format!(
                    "ERR_EXECUTABLE_HANDLER_UNSIGNED: handler {id:?} is not covered by the signed manifest"
                )));
            }
        }
        Ok(())
    }
}

/// Verify a signed manifest against the pinned trust root and this generation.
///
/// `expected` fixes everything the caller already knows: the generation being
/// activated, the ABI the serving host implements, and the bundle digest the
/// artifact verifier computed from real bytes. A manifest that disagrees with
/// any of them is refused, so a valid signature over the *wrong* artifact is not
/// enough.
pub fn verify_signed(
    statement: &[u8],
    envelope_json: &str,
    trust: &TrustRoot,
    expected: &ExecutableManifestExpectation<'_>,
) -> Result<VerifiedExecutableManifest, AppError> {
    // 1. Cryptography first: alg, revocation, trust, Ed25519 over the exact bytes.
    let envelope = SignatureEnvelope::parse(envelope_json)
        .map_err(|error| AppError::validation(format!("executable manifest signature: {error}")))?;
    envelope
        .verify(trust, statement)
        .map_err(|error| AppError::denied(format!("executable manifest signature: {error}")))?;

    // 2. Signer role. A trusted key is not a signing role; require the role.
    if !trust.is_authorized_for_role(EXECUTABLE_ARTIFACT_ROLE, &envelope.key_id) {
        return Err(AppError::denied(format!(
            "executable manifest signer {:?} is not authorized for role {EXECUTABLE_ARTIFACT_ROLE:?}",
            envelope.key_id
        )));
    }

    // 3. Parse strictly, then bind every identity field to what was expected.
    let manifest: ExecutableArtifactManifest =
        serde_json::from_slice(statement).map_err(|error| {
            AppError::validation(format!("executable manifest: invalid JSON: {error}"))
        })?;
    manifest.validate_shape()?;
    if &manifest.generation != expected.generation {
        return Err(AppError::conflict(
            "executable manifest is for a different runtime generation",
        ));
    }
    if manifest.abi != expected.abi {
        return Err(AppError::denied(format!(
            "executable manifest targets ABI {:?}, this host serves {:?}",
            manifest.abi, expected.abi
        )));
    }
    if manifest.executable_bundle_sha256 != expected.executable_bundle_sha256 {
        return Err(AppError::denied(
            "executable manifest does not describe the verified executable bundle",
        ));
    }

    let digest = manifest.canonical_digest();
    Ok(VerifiedExecutableManifest {
        manifest,
        signer_key_id: envelope.key_id,
        digest,
    })
}

/// What the caller already knows and the manifest must agree with.
#[derive(Debug, Clone, Copy)]
pub struct ExecutableManifestExpectation<'a> {
    pub generation: &'a RuntimeGenerationRef,
    /// The ABI this serving host implements.
    pub abi: &'a str,
    /// Digest the artifact verifier computed from the actual bundle bytes.
    pub executable_bundle_sha256: &'a str,
}

fn require_sha256(name: &str, value: &str) -> Result<(), AppError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(AppError::validation(format!(
            "{name} must be 64 lowercase hexadecimal characters"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_integrity::signature::SigningKey;

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_seed(&[seed; 32]).expect("fixed Ed25519 seed must be valid")
    }

    fn trust_root(key: &SigningKey, role_key_id: &str) -> String {
        format!(
            "[policy]\nmode = \"enforce\"\n\n[roles]\n{EXECUTABLE_ARTIFACT_ROLE} = [\"{role_key_id}\"]\n\n[[key]]\nid = \"{role_key_id}\"\npublic_key = \"{}\"\n",
            key.public_key_hex()
        )
    }

    fn generation() -> RuntimeGenerationRef {
        RuntimeGenerationRef {
            generation: 8,
            sha256: "a".repeat(64),
        }
    }

    fn manifest() -> ExecutableArtifactManifest {
        ExecutableArtifactManifest {
            schema: EXECUTABLE_MANIFEST_SCHEMA.to_string(),
            generation: generation(),
            abi: "kelson.handler.v1".into(),
            module: ExecutableModule {
                name: "orders".into(),
                version: "1.4.0".into(),
                sha256: "b".repeat(64),
            },
            dependency_closure: vec![ExecutableModule {
                name: "cache".into(),
                version: "2.0.1".into(),
                sha256: "c".repeat(64),
            }],
            build_provenance: BuildProvenance {
                builder: "kelson-ci".into(),
                source_commit: "9f".repeat(20),
                reproducible: true,
            },
            executable_bundle_sha256: "d".repeat(64),
            handlers: vec![
                ExecutableHandler {
                    id: "orders.create".into(),
                    sha256: "e".repeat(64),
                },
                ExecutableHandler {
                    id: "orders.list".into(),
                    sha256: "f".repeat(64),
                },
            ],
        }
    }

    fn expectation(manifest: &ExecutableArtifactManifest) -> ExecutableManifestExpectation<'_> {
        ExecutableManifestExpectation {
            generation: &manifest.generation,
            abi: "kelson.handler.v1",
            executable_bundle_sha256: &manifest.executable_bundle_sha256,
        }
    }

    fn signed(
        manifest: &ExecutableArtifactManifest,
        key: &SigningKey,
        key_id: &str,
    ) -> (Vec<u8>, String) {
        let statement = serde_json::to_vec(manifest).unwrap();
        let envelope = key.sign(key_id, &statement).to_json_pretty();
        (statement, envelope)
    }

    #[test]
    fn a_signed_manifest_verifies_and_names_its_signer() {
        let key = signing_key(7);
        let trust = TrustRoot::from_toml(&trust_root(&key, "exec-test")).unwrap();
        let manifest = manifest();
        let (statement, envelope) = signed(&manifest, &key, "exec-test");
        let verified = verify_signed(&statement, &envelope, &trust, &expectation(&manifest))
            .expect("a correctly signed manifest must verify");
        assert_eq!(verified.signer_key_id(), "exec-test");
        assert_eq!(verified.digest(), manifest.canonical_digest());
        assert_eq!(verified.digest().len(), 64);
    }

    /// The RF12-001 acceptance: the manifest signs `orders.create` at digest X;
    /// the materializer produces digest Y. Publication must be refused.
    #[test]
    fn altered_handler_bytes_are_refused_before_publication() {
        let key = signing_key(7);
        let trust = TrustRoot::from_toml(&trust_root(&key, "exec-test")).unwrap();
        let manifest = manifest();
        let (statement, envelope) = signed(&manifest, &key, "exec-test");
        let verified =
            verify_signed(&statement, &envelope, &trust, &expectation(&manifest)).unwrap();

        let altered = [
            ("orders.create", "0".repeat(64)),
            ("orders.list", "f".repeat(64)),
        ];
        let error = verified
            .admit_handlers(altered)
            .expect_err("altered handler bytes must be refused");
        assert!(
            format!("{error}").contains("ERR_EXECUTABLE_HANDLER_ALTERED"),
            "unexpected refusal: {error}"
        );

        // Control: the unaltered set is admitted, so the test is not passing for
        // an unrelated reason (e.g. the digest never matching anything).
        let intact = [
            ("orders.create", "e".repeat(64)),
            ("orders.list", "f".repeat(64)),
        ];
        verified
            .admit_handlers(intact)
            .expect("the signed set must be admitted");
    }

    /// A handler the manifest never attested must not enter the table, even with
    /// the correct digests for the signed ones.
    #[test]
    fn an_unsigned_handler_is_refused_even_when_the_signed_ones_match() {
        let key = signing_key(7);
        let trust = TrustRoot::from_toml(&trust_root(&key, "exec-test")).unwrap();
        let manifest = manifest();
        let (statement, envelope) = signed(&manifest, &key, "exec-test");
        let verified =
            verify_signed(&statement, &envelope, &trust, &expectation(&manifest)).unwrap();
        let with_extra = [
            ("orders.create", "e".repeat(64)),
            ("orders.list", "f".repeat(64)),
            ("orders.delete", "1".repeat(64)),
        ];
        let error = verified
            .admit_handlers(with_extra)
            .expect_err("an unsigned handler must not be published");
        assert!(format!("{error}").contains("ERR_EXECUTABLE_HANDLER_UNSIGNED"));

        // And a missing signed handler is also refused: the closure is exact.
        let missing = [("orders.create", "e".repeat(64))];
        let error = verified
            .admit_handlers(missing)
            .expect_err("a missing signed handler must be refused");
        assert!(format!("{error}").contains("ERR_EXECUTABLE_HANDLER_MISSING"));
    }

    #[test]
    fn a_manifest_tampered_after_signing_does_not_verify() {
        let key = signing_key(7);
        let trust = TrustRoot::from_toml(&trust_root(&key, "exec-test")).unwrap();
        let mut manifest = manifest();
        let (statement, envelope) = signed(&manifest, &key, "exec-test");
        // Flip the attested digest after the signature was produced.
        manifest.handlers[0].sha256 = "0".repeat(64);
        let tampered = serde_json::to_vec(&manifest).unwrap();
        let error = verify_signed(&tampered, &envelope, &trust, &expectation(&manifest))
            .expect_err("a tampered manifest must not verify");
        assert!(format!("{error}").contains("signature"), "{error}");
        // The original bytes still verify, proving the failure is the tamper.
        verify_signed(&statement, &envelope, &trust, &expectation(&manifest))
            .expect("the untampered statement must still verify");
    }

    /// A trusted key without the executable-artifact role must not sign code.
    #[test]
    fn a_key_without_the_signing_role_is_refused() {
        let key = signing_key(7);
        // Trusted, but authorised only for a different role.
        let raw = format!(
            "[policy]\nmode = \"enforce\"\n\n[roles]\nhost-identity = [\"exec-test\"]\n\n[[key]]\nid = \"exec-test\"\npublic_key = \"{}\"\n",
            key.public_key_hex()
        );
        let trust = TrustRoot::from_toml(&raw).unwrap();
        let manifest = manifest();
        let (statement, envelope) = signed(&manifest, &key, "exec-test");
        let error = verify_signed(&statement, &envelope, &trust, &expectation(&manifest))
            .expect_err("a key without the executable-artifact role must be refused");
        assert!(format!("{error}").contains("not authorized"), "{error}");
    }

    /// A valid signature over the wrong artifact is not enough: generation, ABI
    /// and bundle digest are all bound.
    #[test]
    fn the_manifest_is_bound_to_generation_abi_and_bundle() {
        let key = signing_key(7);
        let trust = TrustRoot::from_toml(&trust_root(&key, "exec-test")).unwrap();
        let manifest = manifest();
        let (statement, envelope) = signed(&manifest, &key, "exec-test");

        let other_generation = RuntimeGenerationRef {
            generation: 9,
            sha256: "a".repeat(64),
        };
        let wrong_generation = ExecutableManifestExpectation {
            generation: &other_generation,
            ..expectation(&manifest)
        };
        assert!(verify_signed(&statement, &envelope, &trust, &wrong_generation).is_err());

        let wrong_abi = ExecutableManifestExpectation {
            abi: "kelson.handler.v2",
            ..expectation(&manifest)
        };
        assert!(verify_signed(&statement, &envelope, &trust, &wrong_abi).is_err());

        let other_bundle = "9".repeat(64);
        let wrong_bundle = ExecutableManifestExpectation {
            executable_bundle_sha256: &other_bundle,
            ..expectation(&manifest)
        };
        assert!(verify_signed(&statement, &envelope, &trust, &wrong_bundle).is_err());
    }

    /// Reordering the publisher's arrays must not change the digest, or the same
    /// signed manifest would bind to two different generations.
    #[test]
    fn the_canonical_digest_ignores_array_order() {
        let mut reordered = manifest();
        reordered.handlers.reverse();
        assert_eq!(manifest().canonical_digest(), reordered.canonical_digest());
    }
}
