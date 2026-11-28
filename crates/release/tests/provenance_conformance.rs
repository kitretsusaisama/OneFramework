//! KF15.02 in-toto/SLSA provenance identity, materials and subject checks.
mod common;

use common::provenance_predicate;
use release::provenance::{
    AttestationVerifier, InTotoStatement, SlsaBuilder, SlsaPredicate, SlsaRecipe,
};
use std::collections::BTreeMap;

#[test]
fn complete_slsa_v1_provenance_binds_source_environment_dependencies_and_artifact() {
    let subject_hash = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b";
    let statement = InTotoStatement::new(
        "libkernel.rlib",
        subject_hash,
        provenance_predicate("libkernel.rlib", subject_hash),
    );
    assert_eq!(statement.r#type, "https://in-toto.io/Statement/v1");
    assert_eq!(statement.predicate_type, "https://slsa.dev/provenance/v1");
    assert!(AttestationVerifier::verify_builder(
        &statement,
        "https://ci.example/kelson"
    ));
    assert!(AttestationVerifier::verify_subject_digest(
        &statement,
        "libkernel.rlib",
        subject_hash
    ));
    assert!(AttestationVerifier::verify_complete_build_provenance(
        &statement,
        "https://ci.example/kelson"
    )
    .is_ok());
}

#[test]
fn untrusted_builder_is_rejected() {
    let statement = InTotoStatement::new(
        "libkernel.rlib",
        "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b",
        SlsaPredicate {
            builder: SlsaBuilder {
                id: "https://malicious-ci.example.com/builder".into(),
            },
            recipe: SlsaRecipe {
                r#type: "build".into(),
                entry_point: "build.sh".into(),
                arguments: vec![],
            },
            invocation_id: "rogue-1".into(),
            source_revision: "a".repeat(40),
            build_environment: BTreeMap::from([
                ("os".into(), "linux".into()),
                ("architecture".into(), "x86_64".into()),
                ("target".into(), "x86_64-unknown-linux-gnu".into()),
                ("rustc".into(), "rustc 1.92".into()),
                ("cargo".into(), "cargo 1.92".into()),
            ]),
            dependency_digests: BTreeMap::from([("Cargo.lock".into(), "d".repeat(64))]),
            build_steps: vec!["cargo build --locked".into()],
            artifact_digests: BTreeMap::from([(
                "libkernel.rlib".into(),
                "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b".into(),
            )]),
            reproducible_claim: false,
        },
    );
    assert!(AttestationVerifier::verify_complete_build_provenance(
        &statement,
        "https://ci.example/kelson"
    )
    .is_err());
}

#[test]
fn missing_toolchain_or_dependency_materials_are_rejected() {
    let subject_hash = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b";
    let mut predicate = provenance_predicate("libkernel.rlib", subject_hash);
    predicate.build_environment.remove("rustc");
    let statement = InTotoStatement::new("libkernel.rlib", subject_hash, predicate);
    assert!(AttestationVerifier::verify_complete_build_provenance(
        &statement,
        "https://ci.example/kelson"
    )
    .is_err());
}

#[test]
fn subject_digest_mismatch_is_rejected() {
    let subject_hash = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b";
    let statement = InTotoStatement::new(
        "libkernel.rlib",
        subject_hash,
        provenance_predicate("libkernel.rlib", subject_hash),
    );
    assert!(!AttestationVerifier::verify_subject_digest(
        &statement,
        "libkernel.rlib",
        &"0".repeat(64)
    ));
    assert!(!AttestationVerifier::verify_subject_digest(
        &statement,
        "nonexistent.so",
        subject_hash
    ));
}
