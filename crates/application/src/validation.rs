//! Typed Schema and Form Request Validation (RFC-7807 compliant).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// An individual field validation error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldViolation {
    pub field: String,
    pub rule: String,
    pub message: String,
}

/// A structured RFC-7807 problem details validation failure.
#[derive(Debug, Clone, Error, PartialEq, Eq, Serialize, Deserialize)]
#[error("Validation failed with {} violation(s)", violations.len())]
pub struct ValidationError {
    pub title: String,
    pub status: u16,
    pub violations: Vec<FieldViolation>,
    #[serde(default)]
    pub rules_evaluated: usize,
}

impl Default for ValidationError {
    fn default() -> Self {
        Self::new()
    }
}

impl ValidationError {
    pub fn new() -> Self {
        Self {
            title: "Unprocessable Entity".to_string(),
            status: 422,
            violations: Vec::new(),
            rules_evaluated: 0,
        }
    }

    pub fn record_rule_evaluated(&mut self) {
        self.rules_evaluated += 1;
    }

    pub fn add(
        &mut self,
        field: impl Into<String>,
        rule: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.violations.push(FieldViolation {
            field: field.into(),
            rule: rule.into(),
            message: message.into(),
        });
    }

    pub fn is_empty(&self) -> bool {
        self.violations.is_empty()
    }

    pub fn into_result(mut self) -> Result<(), Self> {
        // DEF-07 / CX-1.5: Do not report success if zero validation rules were evaluated.
        if self.rules_evaluated == 0 && self.is_empty() {
            self.add("_schema", "no_rules", "No validation rules were evaluated");
            Err(self)
        } else if self.is_empty() {
            Ok(())
        } else {
            Err(self)
        }
    }
}

/// Validation contract implemented by typed request DTOs.
pub trait Validate {
    fn validate(&self) -> Result<(), ValidationError>;
}

/// Helper validation rules.
pub struct Rules;

impl Rules {
    pub fn not_empty(val: &str, field: &str, errors: &mut ValidationError) {
        errors.record_rule_evaluated();
        if val.trim().is_empty() {
            errors.add(field, "required", format!("{field} is required"));
        }
    }

    pub fn min_length(val: &str, min: usize, field: &str, errors: &mut ValidationError) {
        errors.record_rule_evaluated();
        if val.len() < min {
            errors.add(
                field,
                "min_length",
                format!("{field} must be at least {min} characters"),
            );
        }
    }

    pub fn max_length(val: &str, max: usize, field: &str, errors: &mut ValidationError) {
        errors.record_rule_evaluated();
        if val.len() > max {
            errors.add(
                field,
                "max_length",
                format!("{field} must not exceed {max} characters"),
            );
        }
    }

    pub fn email(val: &str, field: &str, errors: &mut ValidationError) {
        errors.record_rule_evaluated();
        if !val.contains('@') || !val.contains('.') {
            errors.add(field, "email", format!("{field} must be a valid email"));
        }
    }

    pub fn range<T: PartialOrd + std::fmt::Display>(
        val: T,
        min: T,
        max: T,
        field: &str,
        errors: &mut ValidationError,
    ) {
        errors.record_rule_evaluated();
        if val < min || val > max {
            errors.add(
                field,
                "range",
                format!("{field} must be between {min} and {max}"),
            );
        }
    }
}
