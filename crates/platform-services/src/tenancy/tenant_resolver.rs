//! Tenant selection: a hint a client may offer, and the confirmation that makes
//! it authoritative.
//!
//! This module used to expose `resolve_from_header`, which read `x-tenant-id` and
//! handed back a valid `TenantId` with no identity binding and no membership check.
//! That is AGENTS.md §5.3's prohibited shape, and `cx.md` DEF-01 recorded why it is
//! worse than it looks: RLS then isolates *faithfully* for whichever tenant the
//! caller named, so the database does exactly what it was told with a premise nobody
//! verified. Deleting it is CX-2.1.
//!
//! The rule the replacement encodes: **no request metadata is an authority.** A
//! verified credential names the tenant; anything the client sends may only *select
//! among* the tenants that credential already grants. Absent, malformed, or
//! ungranted is rejected — never defaulted to.
//!
//! Membership itself is not decided here. `platform-services` may depend on nothing
//! but `kernel` (`deps-policy.toml [allow."platform-services"]`), so the store that
//! knows who belongs where lives in `keel-identity`, and the caller that consulted it
//! passes the result in as `verified`.

use kernel::error::AppError;
use kernel::identity::TenantId;
use std::collections::HashMap;
use uuid::Uuid;

/// Header names a client may use to say which of its tenants it means. Lower-cased,
/// because that is the normalisation `axum::http::HeaderMap` already applies; a
/// caller passing a hand-built map is expected to keep it in that form.
const SELECTION_HEADERS: [&str; 2] = ["x-tenant-id", "x-tenant"];

/// The tenant a request *asks for*. Never the tenant it gets.
///
/// `None` covers both "header absent" and "header unparseable": a malformed hint is
/// not a tenant, and there is nothing here to fail closed *against* — the authority
/// check happens in [`confirm`], which refuses a claim the credential does not back.
pub fn selection_hint(headers: &HashMap<String, String>) -> Option<TenantId> {
    SELECTION_HEADERS
        .iter()
        .find_map(|name| headers.get(*name))
        .and_then(|value| Uuid::parse_str(value.trim()).ok())
        .map(TenantId::from_uuid)
}

/// Confirm a hint against the tenant the verified credential carries.
///
/// This is the only path in the module that returns a `TenantId` anyone may act on,
/// and it never invents one: the answer is always `verified`, because that value came
/// from a session, a token, or an mTLS identity. A hint is therefore a constraint the
/// caller may add, and nothing more.
///
/// `verified` must itself be the tenant of a membership the identity layer granted;
/// this function cannot check that and does not claim to. A caller with no membership
/// store wired has no tenant authority to pass here, and should not be resolving a
/// tenant at all.
pub fn confirm(
    hint: Option<TenantId>,
    verified: Option<TenantId>,
) -> Result<TenantId, AppError> {
    let verified = verified.ok_or_else(|| {
        AppError::unauthorized(
            "tenant identity requires a verified credential; request metadata alone is not one \
             (AGENTS.md §5.3)",
        )
    })?;
    match hint {
        // The common case, and the reason this is not simply ignored: an explicit
        // claim that disagrees with the credential is a request to act outside the
        // caller's own grants. The tenant is not echoed back — the caller named it,
        // but an error string is copied into logs and traces that outlive the request.
        Some(claimed) if claimed != verified => Err(AppError::forbidden(
            "the requested tenant is not one the verified credential belongs to",
        )),
        Some(_) | None => Ok(verified),
    }
}

pub struct TenantResolver;

impl TenantResolver {
    /// The tenant a request may act as: `verified`, optionally narrowed by a hint.
    ///
    /// Renamed from `resolve_from_header`, which took the header as the answer.
    pub fn resolve(
        headers: &HashMap<String, String>,
        verified: Option<TenantId>,
    ) -> Result<TenantId, AppError> {
        confirm(selection_hint(headers), verified)
    }
}
