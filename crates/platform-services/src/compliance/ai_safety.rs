//! AI Safety Guardrails, Input Context Bounds, and Structured Output Verification (P13.7).

use crate::observability::redact_sensitive_data;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum AiSafetyError {
    #[error(
        "AI_SAFETY_CONTEXT_LIMIT: Prompt of {length} characters exceeds context limit of {limit}"
    )]
    ContextLimitExceeded { length: usize, limit: usize },

    #[error("AI_SAFETY_MALFORMED_OUTPUT: Output is not valid JSON conforming to target schema: {details}")]
    OutputSchemaMismatch { details: String },

    #[error(
        "AI_SAFETY_RESTRICTED_TERM: Output contains prohibited operational instruction: '{0}'"
    )]
    ProhibitedTermDetected(String),
}

/// Enterprise safety policy governing model inputs and outputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiSafetyPolicy {
    pub max_prompt_chars: usize,
    pub enforce_secret_redaction: bool,
    pub prohibited_terms: Vec<String>,
}

impl Default for AiSafetyPolicy {
    fn default() -> Self {
        Self {
            max_prompt_chars: 100_000,
            enforce_secret_redaction: true,
            prohibited_terms: vec![
                "rm -rf /".to_string(),
                "DROP DATABASE".to_string(),
                "format c:".to_string(),
            ],
        }
    }
}

/// Pre-flight and post-flight guardrail evaluator.
pub struct AiSafetyGuard;

impl AiSafetyGuard {
    /// Validates and sanitizes prompt input prior to dispatch to any model provider.
    pub fn sanitize_input(prompt: &str, policy: &AiSafetyPolicy) -> Result<String, AiSafetyError> {
        // 1. Context length bound check
        if prompt.len() > policy.max_prompt_chars {
            return Err(AiSafetyError::ContextLimitExceeded {
                length: prompt.len(),
                limit: policy.max_prompt_chars,
            });
        }

        // 2. Secret and credential redaction
        let sanitized = if policy.enforce_secret_redaction {
            redact_sensitive_data(prompt)
        } else {
            prompt.to_string()
        };

        Ok(sanitized)
    }

    /// Validates structured model completion output against schema and safety terms.
    pub fn validate_structured_output(
        output: &str,
        required_schema_fields: &[&str],
        policy: &AiSafetyPolicy,
    ) -> Result<serde_json::Value, AiSafetyError> {
        // 1. Check for prohibited operational commands
        let lower = output.to_lowercase();
        for term in &policy.prohibited_terms {
            if lower.contains(&term.to_lowercase()) {
                return Err(AiSafetyError::ProhibitedTermDetected(term.clone()));
            }
        }

        // 2. Parse JSON
        let val: serde_json::Value =
            serde_json::from_str(output).map_err(|e| AiSafetyError::OutputSchemaMismatch {
                details: format!("JSON parse error: {e}"),
            })?;

        // 3. Conformance to required fields
        for field in required_schema_fields {
            if val.get(*field).is_none() {
                return Err(AiSafetyError::OutputSchemaMismatch {
                    details: format!("Missing required property '{field}' in structured output"),
                });
            }
        }

        Ok(val)
    }
}
