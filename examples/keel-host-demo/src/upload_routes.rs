//! Tenant upload edge. Intake currently fails closed until trusted HTTP
//! ingress can supply a VerifiedTenantStorageHandle; physical disk access is
//! deliberately not reachable from this route.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use keel_foundation::TenantId;
use keel_http::{ResolvedSession, UploadLimits};

use crate::routes::AppState;

/// Row 19 (`[files]`): retained upload admission/quota configuration. It is
/// not used to authorize storage writes; the HTTP edge remains disabled until
/// durable tenant usage accounting and verified storage ingress are connected.
#[derive(Clone, Default)]
pub struct UploadPolicy {
    pub limits: UploadLimits,
    pub quota_bytes: u64,
    pub usage: Arc<Mutex<BTreeMap<TenantId, u64>>>,
}

impl UploadPolicy {
    /// The `[files]` section resolved into the edge posture.
    pub fn from_config(section: &keel_config::FilesSection) -> Self {
        Self {
            limits: UploadLimits {
                max_parts: section.max_parts,
                max_field_bytes: section.max_field_bytes,
                max_file_bytes: section.max_file_bytes,
                max_total_bytes: section.max_total_bytes,
                allowed_mime: section.allowed_mime.clone(),
            },
            quota_bytes: section.quota_bytes,
            usage: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// The tenant's stored-bytes total this boot.
    pub fn used_bytes(&self, tenant: TenantId) -> u64 {
        self.usage
            .lock()
            .expect("upload ledger")
            .get(&tenant)
            .copied()
            .unwrap_or(0)
    }

    /// Charge a completed ingest to the tenant.
    pub fn credit(&self, tenant: TenantId, bytes: u64) {
        *self
            .usage
            .lock()
            .expect("upload ledger")
            .entry(tenant)
            .or_default() += bytes;
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/uploads", post(upload))
        .with_state(state)
}

/// Tenant upload intake is intentionally disabled until the HTTP ingress can
/// provide a host-verified ExecutionContext and this route can resolve a
/// VerifiedTenantStorageHandle. The previous implementation wrote through a
/// caller-selected physical DiskRegistry port and used a principal-only key
/// prefix, which did not prove tenant isolation. Do not restore that fallback.
async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> impl IntoResponse {
    let (_identity, tenant) =
        match crate::graph_routes::resolve_identity(&state, &headers, session.as_deref()) {
            Ok(resolved) => resolved,
            Err(err) => return state.error_json(&err).into_response(),
        };
    if tenant.or(state.default_tenant_id).is_none() {
        let err = keel_foundation::AppError::unauthorized(
            "an authenticated tenant is required for uploads",
        );
        return state.error_json(&err).into_response();
    }

    let err = keel_foundation::AppError::not_implemented(
        "tenant uploads require a verified tenant storage context; physical disk access is disabled",
    );
    state.error_json(&err).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Row 19: `[files]` maps 1:1 into the edge posture, and the default
    /// section is the unlimited, crate-default posture.
    #[test]
    fn from_config_maps_every_field() {
        let section = keel_config::FilesSection {
            max_parts: 3,
            max_field_bytes: 1024,
            max_file_bytes: 2048,
            max_total_bytes: 4096,
            allowed_mime: vec!["text/csv".into()],
            quota_bytes: 4096,
        };
        let policy = UploadPolicy::from_config(&section);
        assert_eq!(policy.limits.max_parts, 3);
        assert_eq!(policy.limits.max_field_bytes, 1024);
        assert_eq!(policy.limits.max_file_bytes, 2048);
        assert_eq!(policy.limits.max_total_bytes, 4096);
        assert_eq!(policy.limits.allowed_mime, vec!["text/csv".to_string()]);
        assert_eq!(policy.quota_bytes, 4096);
        assert_eq!(policy.used_bytes(TenantId::new()), 0);

        let defaults = UploadPolicy::from_config(&keel_config::FilesSection::default());
        assert_eq!(defaults.quota_bytes, 0, "no quota by default");
        assert_eq!(defaults.limits.max_file_bytes, 8 * 1024 * 1024);
        assert_eq!(defaults.limits.max_total_bytes, 64 * 1024 * 1024);

        let tenant = TenantId::new();
        policy.credit(tenant, 17);
        assert_eq!(policy.used_bytes(tenant), 17, "the ledger credits");
        policy.credit(tenant, 5);
        assert_eq!(policy.used_bytes(tenant), 22, "and accumulates");
        assert_eq!(
            policy.used_bytes(TenantId::new()),
            0,
            "and stays per tenant"
        );
    }
}
