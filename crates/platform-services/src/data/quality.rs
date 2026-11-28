//! Declarative Data Quality Rules and Automated SLA Validation (P17.11).

use kernel::data::{DataError, DataValue, DatasetId, QualityRuleId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Supported declarative quality rule evaluations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum QualityRuleType {
    /// Field must not be null or empty string.
    Completeness { field: String },
    /// Numeric value must fall within [min, max].
    Range { field: String, min: f64, max: f64 },
    /// String must match regex / format pattern.
    Format { field: String, pattern: String },
}

/// A registered data quality rule bound to a dataset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataQualityRule {
    pub id: QualityRuleId,
    pub dataset_id: DatasetId,
    pub rule_type: QualityRuleType,
    pub severity: String,
}

/// Result of evaluating a quality rule over a dataset batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityCheckResult {
    pub rule_id: QualityRuleId,
    pub passed: bool,
    pub violation_count: usize,
    pub total_evaluated: usize,
}

/// Engine executing quality validations over record batches.
pub struct DataQualityEngine {
    rules: Vec<DataQualityRule>,
}

impl DataQualityEngine {
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    pub fn register_rule(&mut self, rule: DataQualityRule) {
        self.rules.push(rule);
    }

    /// Evaluate all registered rules against a batch of records.
    pub fn evaluate_records(
        &self,
        dataset_id: &DatasetId,
        records: &[BTreeMap<String, DataValue>],
    ) -> Result<Vec<QualityCheckResult>, DataError> {
        let mut results = Vec::new();

        for rule in self.rules.iter().filter(|r| &r.dataset_id == dataset_id) {
            let mut violations = 0;

            for record in records {
                match &rule.rule_type {
                    QualityRuleType::Completeness { field } => {
                        match record.get(field) {
                            None | Some(DataValue::Null) => violations += 1,
                            Some(DataValue::String(s)) if s.trim().is_empty() => violations += 1,
                            _ => {}
                        }
                    }
                    QualityRuleType::Range { field, min, max } => {
                        if let Some(val) = record.get(field) {
                            let num = match val {
                                DataValue::Int64(i) => *i as f64,
                                DataValue::Float64(f) => *f,
                                _ => 0.0,
                            };
                            if num < *min || num > *max {
                                violations += 1;
                            }
                        }
                    }
                    QualityRuleType::Format { field, pattern } => {
                        if let Some(DataValue::String(s)) = record.get(field) {
                            if !s.contains(pattern) {
                                violations += 1;
                            }
                        }
                    }
                }
            }

            let passed = violations == 0;
            results.push(QualityCheckResult {
                rule_id: rule.id.clone(),
                passed,
                violation_count: violations,
                total_evaluated: records.len(),
            });
        }

        Ok(results)
    }
}

impl Default for DataQualityEngine {
    fn default() -> Self {
        Self::new()
    }
}
