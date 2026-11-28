//! Tests for Declarative Data Quality Rules & Validation (P17.11).

use kernel::data::{DataValue, DatasetId, QualityRuleId};
use platform_services::data::{DataQualityEngine, DataQualityRule, QualityRuleType};
use std::collections::BTreeMap;

#[test]
fn test_data_quality_rules_evaluation() {
    let mut engine = DataQualityEngine::new();
    let dataset_id = DatasetId::new("finance.transactions").unwrap();

    // Rule 1: 'account_id' must be non-null and non-empty
    engine.register_rule(DataQualityRule {
        id: QualityRuleId::new("rule-completeness-account").unwrap(),
        dataset_id: dataset_id.clone(),
        rule_type: QualityRuleType::Completeness {
            field: "account_id".to_string(),
        },
        severity: "CRITICAL".to_string(),
    });

    // Rule 2: 'amount' must be positive between 0.01 and 1,000,000.00
    engine.register_rule(DataQualityRule {
        id: QualityRuleId::new("rule-range-amount").unwrap(),
        dataset_id: dataset_id.clone(),
        rule_type: QualityRuleType::Range {
            field: "amount".to_string(),
            min: 0.01,
            max: 1_000_000.0,
        },
        severity: "ERROR".to_string(),
    });

    let mut r1 = BTreeMap::new();
    r1.insert(
        "account_id".to_string(),
        DataValue::String("ACC-100".to_string()),
    );
    r1.insert("amount".to_string(), DataValue::Float64(500.0));

    let mut r2 = BTreeMap::new();
    r2.insert("account_id".to_string(), DataValue::String("".to_string())); // Violates completeness
    r2.insert("amount".to_string(), DataValue::Float64(-20.0)); // Violates range

    let batch = vec![r1, r2];
    let results = engine
        .evaluate_records(&dataset_id, &batch)
        .expect("evaluation succeeds");

    assert_eq!(results.len(), 2);

    let completeness = results
        .iter()
        .find(|r| r.rule_id.as_str() == "rule-completeness-account")
        .unwrap();
    assert!(!completeness.passed);
    assert_eq!(completeness.violation_count, 1);

    let range = results
        .iter()
        .find(|r| r.rule_id.as_str() == "rule-range-amount")
        .unwrap();
    assert!(!range.passed);
    assert_eq!(range.violation_count, 1);
}
