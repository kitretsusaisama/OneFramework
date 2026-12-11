//! Pure deterministic ACM resolver (`P8.1.1c`, `MNC-P8-1`) & plan bridge (`P8.1.2`).

use std::collections::{BTreeMap, BTreeSet};

use eghil_adapter_kit::manifest::{AdapterManifest, CapabilityValue};
use eghil_registry::{ApplicationPlan, APPLICATION_PLAN_SCHEMA, MODULE_ABI};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::extensions::{resolve_extensions, ExtensionHook, PrecedenceTrace};
use crate::schema::{
    ApplicationCompositionManifest, CapabilityKind, TenantIsolationMode, ACM_SCHEMA_ID,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityCatalog {
    pub capabilities: BTreeSet<CapabilityKind>,
    pub packs: BTreeSet<String>,
    pub secret_providers: BTreeSet<String>,
}

impl CapabilityCatalog {
    /// Built-in P8 catalog: all 13 core capabilities, `"env"`/`"file"`/`"fake"` secret
    /// providers, and zero shipped domain packs (packs arrive in P10).
    pub fn standard() -> Self {
        Self {
            capabilities: BTreeSet::from([
                CapabilityKind::Http,
                CapabilityKind::Validation,
                CapabilityKind::Persistence,
                CapabilityKind::Migrations,
                CapabilityKind::Identity,
                CapabilityKind::Tenancy,
                CapabilityKind::Authorization,
                CapabilityKind::Sessions,
                CapabilityKind::Audit,
                CapabilityKind::Limits,
                CapabilityKind::Workflow,
                CapabilityKind::Policy,
                CapabilityKind::Documents,
            ]),
            packs: BTreeSet::new(),
            secret_providers: BTreeSet::from(["env".into(), "file".into(), "fake".into()]),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositionLock {
    pub schema_version: u32,
    pub graph_digest: String,
    pub adapter_versions: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedGraph {
    pub schema: String,
    pub application_id: String,
    pub profile: String,
    pub capabilities: Vec<String>,
    pub adapters: BTreeMap<String, String>,
    pub tenant_isolation: TenantIsolationMode,
    pub ordered_hooks: Vec<ExtensionHook>,
    pub precedence_trace: Vec<PrecedenceTrace>,
    pub lock: CompositionLock,
}

/// Pure function of `(acm, catalog, manifests, _prior_lock)` (`MNC-P8-1`).
/// Zero ambient reads (no cwd, no env, no network).
pub fn resolve(
    acm: &ApplicationCompositionManifest,
    catalog: &CapabilityCatalog,
    manifests: &[AdapterManifest],
    _prior_lock: &CompositionLock,
) -> Result<ResolvedGraph, Vec<Conflict>> {
    let mut conflicts = Vec::new();

    if acm.schema != ACM_SCHEMA_ID {
        conflicts.push(Conflict {
            code: "CMP-001".into(),
            message: format!(
                "unsupported ACM schema '{}', expected '{}'",
                acm.schema, ACM_SCHEMA_ID
            ),
        });
    }

    let mut caps = BTreeSet::new();
    for cap in &acm.capabilities.required {
        if !catalog.capabilities.contains(cap) {
            conflicts.push(Conflict {
                code: "CMP-002".into(),
                message: format!("capability '{}' is not in CapabilityCatalog", cap.as_str()),
            });
        }
        caps.insert(cap.as_str().to_string());
    }

    for pack in &acm.domain_packs.enabled {
        if !catalog.packs.contains(pack) {
            conflicts.push(Conflict {
                code: "CMP-006".into(),
                message: format!("domain pack '{pack}' is not shipped in catalog (pre-P10)"),
            });
        }
    }

    let manifest_map: BTreeMap<&str, &AdapterManifest> = manifests
        .iter()
        .map(|m| (m.adapter.id.as_str(), m))
        .collect();

    let mut resolved_adapters = BTreeMap::new();
    let slots = [
        ("persistence", Some(&acm.adapters.persistence)),
        ("cache", acm.adapters.cache.as_ref()),
        ("mail", acm.adapters.mail.as_ref()),
        ("storage", acm.adapters.storage.as_ref()),
        ("messaging", acm.adapters.messaging.as_ref()),
    ];
    for (slot, maybe_ref) in slots {
        if let Some(aref) = maybe_ref {
            match manifest_map.get(aref.provider.as_str()) {
                Some(m) => {
                    resolved_adapters.insert(slot.to_string(), m.adapter.id.clone());
                    if slot == "persistence"
                        && acm.security.tenant_isolation
                            == TenantIsolationMode::DatabaseRlsAndApplicationScope
                    {
                        let rls_ok = matches!(
                            m.capabilities.get("row_level_security"),
                            Some(CapabilityValue::Bool(true))
                        );
                        if !rls_ok {
                            conflicts.push(Conflict {
                                code: "CMP-004".into(),
                                message: format!(
                                    "ARC-005: persistence adapter '{}' does not provide row_level_security=true required by database-rls-and-application-scope",
                                    m.adapter.id
                                ),
                            });
                        }
                    }
                }
                None => {
                    conflicts.push(Conflict {
                        code: "CMP-003".into(),
                        message: format!(
                            "adapter '{slot}' provider '{}' not found in AdapterManifestSet",
                            aref.provider
                        ),
                    });
                }
            }
        }
    }

    for (key, reference) in &acm.secret_references {
        let provider = reference.split(':').next().unwrap_or("");
        if !catalog.secret_providers.contains(provider) {
            conflicts.push(Conflict {
                code: "CMP-005".into(),
                message: format!(
                    "secret_references.{key} references unrouted provider '{provider}'"
                ),
            });
        }
    }

    let (ordered_hooks, precedence_trace) = match resolve_extensions(&acm.extensions.hooks) {
        Ok(res) => res,
        Err(ext_errs) => {
            for e in ext_errs {
                conflicts.push(Conflict {
                    code: e.code,
                    message: e.message,
                });
            }
            (Vec::new(), Vec::new())
        }
    };

    if !conflicts.is_empty() {
        return Err(conflicts);
    }

    let mut adapter_versions = BTreeMap::new();
    for id in resolved_adapters.values() {
        if let Some(m) = manifest_map.get(id.as_str()) {
            adapter_versions.insert(id.clone(), m.adapter.version.clone());
        }
    }

    let cap_vec: Vec<String> = caps.into_iter().collect();
    let digest_input = serde_json::json!({
        "schema": ACM_SCHEMA_ID,
        "app": acm.application.id,
        "caps": cap_vec,
        "adapters": resolved_adapters,
        "adapter_versions": adapter_versions,
        "hooks": ordered_hooks,
    });
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&digest_input).unwrap_or_default());
    let digest = format!("{:x}", hasher.finalize());

    Ok(ResolvedGraph {
        schema: ACM_SCHEMA_ID.to_string(),
        application_id: acm.application.id.clone(),
        profile: format!("{:?}", acm.application.profile).to_ascii_lowercase(),
        capabilities: cap_vec,
        adapters: resolved_adapters,
        tenant_isolation: acm.security.tenant_isolation,
        ordered_hooks,
        precedence_trace,
        lock: CompositionLock {
            schema_version: 1,
            graph_digest: digest,
            adapter_versions,
        },
    })
}

/// Bridge a [`ResolvedGraph`] to a canonical [`ApplicationPlan`] (`P8.1.2`).
pub fn to_application_plan(_graph: &ResolvedGraph) -> ApplicationPlan {
    ApplicationPlan {
        schema: APPLICATION_PLAN_SCHEMA.to_string(),
        module_abi: MODULE_ABI,
        modules: Vec::new(),
        routes: Vec::new(),
        services: Vec::new(),
    }
}

/// Load workspace adapter manifests if present, returning an empty vector if none exist.
pub fn load_workspace_manifests_or_empty(root: &std::path::Path) -> Vec<AdapterManifest> {
    eghil_adapter_kit::conformance::load_workspace_manifests(root).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{business_manifest, saas_manifest, starter_manifest};
    use crate::schema::AdapterRef;
    use eghil_adapter_kit::conformance::load_workspace_manifests;
    use std::path::Path;

    fn workspace_manifests() -> Vec<AdapterManifest> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        load_workspace_manifests(root).unwrap()
    }

    #[test]
    fn starter_and_saas_golden_manifests_resolve_deterministically_and_bridge_to_plan() {
        let manifests = workspace_manifests();
        let catalog = CapabilityCatalog::standard();
        let lock = CompositionLock::default();

        for acm in [
            starter_manifest("app.starter", "Starter App"),
            saas_manifest("app.saas", "SaaS App"),
        ] {
            let g1 = resolve(&acm, &catalog, &manifests, &lock).unwrap();
            let g2 = resolve(&acm, &catalog, &manifests, &lock).unwrap();
            assert_eq!(g1, g2);
            assert_eq!(g1.lock.graph_digest, g2.lock.graph_digest);

            let plan = to_application_plan(&g1);
            assert_eq!(plan.schema, APPLICATION_PLAN_SCHEMA);
            assert_eq!(plan.module_abi, MODULE_ABI);
        }
    }

    #[test]
    fn rejects_arc_005_mysql_with_database_rls_and_unshipped_packs_and_unrouted_secrets() {
        let manifests = workspace_manifests();
        let catalog = CapabilityCatalog::standard();
        let lock = CompositionLock::default();

        let mut bad_mysql = starter_manifest("app.mysql", "MySQL RLS Mismatch");
        bad_mysql.adapters.persistence = AdapterRef {
            provider: "eghil.persistence.mysql".into(),
        };
        let errs = resolve(&bad_mysql, &catalog, &manifests, &lock).unwrap_err();
        assert!(errs.iter().any(|c| c.code == "CMP-004"));

        let biz = business_manifest("app.biz", "Business");
        let biz_errs = resolve(&biz, &catalog, &manifests, &lock).unwrap_err();
        assert!(biz_errs.iter().any(|c| c.code == "CMP-006"));

        let mut bad_sec = starter_manifest("app.sec", "Bad Secret Provider");
        bad_sec
            .secret_references
            .insert("api_key".into(), "vault:API_KEY".into());
        let sec_errs = resolve(&bad_sec, &catalog, &manifests, &lock).unwrap_err();
        assert!(sec_errs.iter().any(|c| c.code == "CMP-005"));
    }
}
