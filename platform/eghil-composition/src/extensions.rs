//! C0-C5 Extension, Override Precedence & Custom-Field Governance (`P8.2.1`).

use serde::{Deserialize, Serialize};

/// Canonical execution stages (`Doc1 §7.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionStage {
    Validation = 0,
    Authz = 1,
    Invariants = 2,
    ApprovedHooks = 3,
    Transition = 4,
    TxAndOutbox = 5,
    AfterCommitEffects = 6,
}

/// Six-level deterministic precedence hierarchy (`Doc1 §7.3`, `MNC-P8-2`).
/// Lower discriminant = higher priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrecedenceLevel {
    PlatformSafety = 0,
    DomainInvariants = 1,
    AppPolicy = 2,
    TenantOverlay = 3,
    PartnerExtension = 4,
    ObservationalHooks = 5,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionHook {
    pub id: String,
    pub version: String,
    pub stage: ExtensionStage,
    pub level: PrecedenceLevel,
    #[serde(default)]
    pub irreversible_side_effect: bool,
    #[serde(default)]
    pub widens_security_rule: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomFieldSpec {
    pub id: String,
    pub model: String,
    pub field_type: String,
    pub sensitivity: String,
    #[serde(default)]
    pub indexed: bool,
    #[serde(default)]
    pub api_exposed: bool,
    pub lifecycle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrecedenceTrace {
    pub hook_id: String,
    pub level: PrecedenceLevel,
    pub stage: ExtensionStage,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionConflict {
    pub code: String,
    pub hook_id: String,
    pub message: String,
}

/// Deterministically resolve extension hooks across all 6 precedence levels.
/// Independent of input registration order (`MNC-P8-2`).
pub fn resolve_extensions(
    hooks: &[ExtensionHook],
) -> Result<(Vec<ExtensionHook>, Vec<PrecedenceTrace>), Vec<ExtensionConflict>> {
    let mut conflicts = Vec::new();
    for h in hooks {
        if h.stage == ExtensionStage::TxAndOutbox && h.irreversible_side_effect {
            conflicts.push(ExtensionConflict {
                code: "CMP-019".into(),
                hook_id: h.id.clone(),
                message: format!(
                    "hook '{}' declares irreversible_side_effect inside TxAndOutbox stage (MNC-P8-2)",
                    h.id
                ),
            });
        }
        if h.level >= PrecedenceLevel::TenantOverlay && h.widens_security_rule {
            conflicts.push(ExtensionConflict {
                code: "CMP-020".into(),
                hook_id: h.id.clone(),
                message: format!(
                    "hook '{}' at {:?} cannot widen a platform security rule",
                    h.id, h.level
                ),
            });
        }
    }
    if !conflicts.is_empty() {
        return Err(conflicts);
    }

    let mut ordered = hooks.to_vec();
    ordered.sort_by(|a, b| {
        a.stage
            .cmp(&b.stage)
            .then_with(|| a.level.cmp(&b.level))
            .then_with(|| a.id.cmp(&b.id))
    });

    let trace = ordered
        .iter()
        .map(|h| PrecedenceTrace {
            hook_id: h.id.clone(),
            level: h.level,
            stage: h.stage,
            reason: format!(
                "ordered by stage={:?}, precedence_level={:?}, id={}",
                h.stage, h.level, h.id
            ),
        })
        .collect();

    Ok((ordered, trace))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_is_total_and_registration_order_independent() {
        let h1 = ExtensionHook {
            id: "obs.log".into(),
            version: "1".into(),
            stage: ExtensionStage::ApprovedHooks,
            level: PrecedenceLevel::ObservationalHooks,
            irreversible_side_effect: false,
            widens_security_rule: false,
        };
        let h2 = ExtensionHook {
            id: "plat.guard".into(),
            version: "1".into(),
            stage: ExtensionStage::ApprovedHooks,
            level: PrecedenceLevel::PlatformSafety,
            irreversible_side_effect: false,
            widens_security_rule: false,
        };
        let (a, _) = resolve_extensions(&[h1.clone(), h2.clone()]).unwrap();
        let (b, _) = resolve_extensions(&[h2, h1]).unwrap();
        assert_eq!(a, b);
        assert_eq!(a[0].id, "plat.guard");
        assert_eq!(a[1].id, "obs.log");
    }

    #[test]
    fn rejects_tx_irreversible_side_effect_and_tenant_security_widening() {
        let bad_tx = ExtensionHook {
            id: "bad.tx".into(),
            version: "1".into(),
            stage: ExtensionStage::TxAndOutbox,
            level: PrecedenceLevel::AppPolicy,
            irreversible_side_effect: true,
            widens_security_rule: false,
        };
        let bad_sec = ExtensionHook {
            id: "bad.tenant".into(),
            version: "1".into(),
            stage: ExtensionStage::Authz,
            level: PrecedenceLevel::TenantOverlay,
            irreversible_side_effect: false,
            widens_security_rule: true,
        };
        let errs = resolve_extensions(&[bad_tx, bad_sec]).unwrap_err();
        assert_eq!(errs.len(), 2);
        assert_eq!(errs[0].code, "CMP-019");
        assert_eq!(errs[1].code, "CMP-020");
    }
}
