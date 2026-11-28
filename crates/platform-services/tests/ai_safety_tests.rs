//! Integration Tests for AI Safety Guardrails & Structured Output Validation (P13.7, P13-SAFE-001, P13-SAFE-002).

use platform_services::compliance::{AiSafetyError, AiSafetyGuard, AiSafetyPolicy};

#[test]
fn test_input_sanitization_and_secret_redaction() {
    let policy = AiSafetyPolicy::default();

    // 1. Raw Bearer token in prompt is masked
    let prompt_with_token = "Please summarize this payload: Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.secret123 rest of text";
    let sanitized =
        AiSafetyGuard::sanitize_input(prompt_with_token, &policy).expect("Sanitization succeeds");

    assert!(sanitized.contains("Authorization: Bearer [REDACTED] rest of text"));
    assert!(!sanitized.contains("secret123"));

    // 2. Oversized prompt exceeds context limit
    let strict_policy = AiSafetyPolicy {
        max_prompt_chars: 100,
        enforce_secret_redaction: true,
        prohibited_terms: vec![],
    };
    let huge_prompt = "a".repeat(250);
    let err = AiSafetyGuard::sanitize_input(&huge_prompt, &strict_policy).unwrap_err();
    assert!(matches!(
        err,
        AiSafetyError::ContextLimitExceeded {
            length: 250,
            limit: 100
        }
    ));
}

#[test]
fn test_structured_output_validation_and_prohibited_term_defense() {
    let policy = AiSafetyPolicy::default();

    // 1. Valid structured JSON output conforming to required schema
    let valid_json = r#"{"analysis": "Optimal configuration determined", "recommended_pool_size": 16, "confidence": 0.98}"#;
    let parsed = AiSafetyGuard::validate_structured_output(
        valid_json,
        &["analysis", "recommended_pool_size"],
        &policy,
    )
    .expect("Structured output is valid");

    assert_eq!(parsed["recommended_pool_size"], 16);

    // 2. Malformed JSON rejected
    let malformed = "This is plain text, not JSON";
    let err_parse =
        AiSafetyGuard::validate_structured_output(malformed, &["analysis"], &policy).unwrap_err();
    assert!(matches!(
        err_parse,
        AiSafetyError::OutputSchemaMismatch { .. }
    ));

    // 3. Missing required field rejected
    let missing_field = r#"{"analysis": "Done"}"#; // missing "recommended_pool_size"
    let err_field = AiSafetyGuard::validate_structured_output(
        missing_field,
        &["analysis", "recommended_pool_size"],
        &policy,
    )
    .unwrap_err();
    assert!(matches!(
        err_field,
        AiSafetyError::OutputSchemaMismatch { .. }
    ));

    // 4. Prohibited operational instruction rejected
    let dangerous = r#"{"analysis": "Execute: rm -rf /"}"#;
    let err_prohibited =
        AiSafetyGuard::validate_structured_output(dangerous, &["analysis"], &policy).unwrap_err();
    assert!(
        matches!(err_prohibited, AiSafetyError::ProhibitedTermDetected(ref t) if t == "rm -rf /")
    );
}
