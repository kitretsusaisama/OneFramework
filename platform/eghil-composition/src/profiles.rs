//! Profile preset generators (`starter`, `saas`, `business`, `enterprise`, `P8.1.1d`).

use std::collections::BTreeMap;

use crate::schema::{
    AdapterRef, AdaptersSpec, ApplicationCompositionManifest, ApplicationMeta, CapabilitiesSpec,
    CapabilityKind, DeploymentSpec, DomainPacksSpec, ExtensionsSpec, ProfileKind, RuntimeSpec,
    SecuritySpec, TenantIsolationMode, ACM_SCHEMA_ID,
};

pub fn starter_manifest(
    id: impl Into<String>,
    name: impl Into<String>,
) -> ApplicationCompositionManifest {
    ApplicationCompositionManifest {
        schema: ACM_SCHEMA_ID.to_string(),
        application: ApplicationMeta {
            id: id.into(),
            name: name.into(),
            profile: ProfileKind::Starter,
        },
        capabilities: CapabilitiesSpec {
            required: vec![
                CapabilityKind::Http,
                CapabilityKind::Validation,
                CapabilityKind::Persistence,
                CapabilityKind::Migrations,
            ],
        },
        domain_packs: DomainPacksSpec::default(),
        adapters: AdaptersSpec {
            persistence: AdapterRef {
                provider: "eghil.persistence.postgres".to_string(),
            },
            cache: Some(AdapterRef {
                provider: "eghil.cache.memory".to_string(),
            }),
            mail: None,
            storage: Some(AdapterRef {
                provider: "eghil.storage.local".to_string(),
            }),
            messaging: None,
        },
        security: SecuritySpec {
            tenant_isolation: TenantIsolationMode::DatabaseRlsAndApplicationScope,
        },
        runtime: RuntimeSpec {
            staleness_deadline_secs: Some(300),
            ..Default::default()
        },
        secret_references: BTreeMap::from([("app_key".into(), "env:APP_KEY".into())]),
        deployment: DeploymentSpec {
            topology: Some("modular-monolith".into()),
            availability_class: Some("standard".into()),
        },
        extensions: ExtensionsSpec::default(),
    }
}

pub fn saas_manifest(
    id: impl Into<String>,
    name: impl Into<String>,
) -> ApplicationCompositionManifest {
    let mut m = starter_manifest(id, name);
    m.application.profile = ProfileKind::Saas;
    m.capabilities.required.extend([
        CapabilityKind::Identity,
        CapabilityKind::Tenancy,
        CapabilityKind::Authorization,
        CapabilityKind::Sessions,
        CapabilityKind::Audit,
        CapabilityKind::Limits,
    ]);
    m.adapters.cache = Some(AdapterRef {
        provider: "eghil.cache.redis".to_string(),
    });
    m.adapters.messaging = Some(AdapterRef {
        provider: "eghil.messaging.redis-streams".to_string(),
    });
    m
}

pub fn business_manifest(
    id: impl Into<String>,
    name: impl Into<String>,
) -> ApplicationCompositionManifest {
    let mut m = saas_manifest(id, name);
    m.application.profile = ProfileKind::Business;
    m.capabilities
        .required
        .extend([CapabilityKind::Workflow, CapabilityKind::Policy]);
    m.domain_packs.enabled = vec!["business-foundation.party".to_string()];
    m
}

pub fn enterprise_manifest(
    id: impl Into<String>,
    name: impl Into<String>,
) -> ApplicationCompositionManifest {
    let mut m = business_manifest(id, name);
    m.application.profile = ProfileKind::Enterprise;
    m.capabilities.required.push(CapabilityKind::Documents);
    m.deployment.availability_class = Some("ha-multi-zone".into());
    m
}
