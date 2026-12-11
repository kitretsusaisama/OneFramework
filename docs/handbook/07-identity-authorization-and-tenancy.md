# 7. Identity, authorization, scope, ownership and tenancy

## 7.1 Separate security questions

EGHIL uses distinct concepts that should not be collapsed into one `user_id` check:

| Question | Concept | Typical source |
|---|---|---|
| Who authenticated? | Principal / credential / session | Identity provider or credential verifier |
| Who or what is acting? | Actor | User, service, delegated agent or system |
| Is the principal a member of this tenant/org? | Membership | Durable membership store |
| Which tenant is this operation scoped to? | Tenant context | Verified credential membership and explicit selection |
| Which resources may be accessed? | Scope | Scope graph and effective scope snapshot |
| Who owns the resource? | Ownership | Ownership graph / owner relationship |
| May this operation be performed? | Capability/policy | Policy engine and authorization snapshot |
| Does access require temporary elevation? | Elevation lease | Time-bounded, reasoned and audited grant |

These checks are related but not interchangeable. Tenant membership does not imply access to every resource; ownership does not automatically grant every operation; a valid session does not grant an unrestricted role.

## 7.2 Identity primitives

The source includes principals, actors, memberships, credentials and sessions. Identity-related packages include `platform/eghil-identity`, `platform/eghil-sessions`, `platform/eghil-tokens`, `platform/eghil-context`, and related contract packages. Password verification uses Argon2id configuration; token flows include hashed single-use TTL tokens and revocation paths. OAuth2 support exists in the repository examples/contracts; a deployed identity-provider integration still needs configuration and qualification.

Never store raw reset/verification tokens where only a one-way digest is required. Avoid logging access tokens, passwords, OTPs, session cookies, private keys or credential-bearing URLs.

## 7.3 Authentication is not tenant selection

A tenant identifier supplied by the client is not authoritative. The `your-app/apps/api` example makes this explicit:

1. An upstream authentication stage verifies a credential and inserts a trusted `TenantId` into request extensions.
2. Tenant middleware rejects the request with 401 if that verified context is absent.
3. An optional `x-tenant-id` header may constrain/select a tenant already granted to the credential.
4. If the header disagrees with the verified tenant, the request is rejected with 403.
5. The verified tenant is reinserted as the downstream authoritative value.

This is the correct security posture to preserve. A request that simply parses `x-tenant-id` into a tenant ID and opens a database tenant pool is vulnerable to cross-tenant access.

## 7.4 Authorization snapshots and revisions

The policy engine consumes an access snapshot containing principal/tenant membership status, capability set, conditions, scope paths, authorization revision, feature revision, module revision and validity metadata. Revisions let a running host know which policy/config/module view an allow decision belongs to.

A protected operation should not rely on a stale allow result after a relevant revocation, membership change, policy epoch advance or generation/fence change. Cache invalidation and snapshot validity are part of the security contract. An authorization snapshot is not a general-purpose bearer token; it must be bound to the authenticated execution context and checked at the operation boundary.

The policy source describes an allow decision as a conjunction of the relevant identity, membership, capability, scope/resource, status and revision conditions. A single matching role string is insufficient.

## 7.5 Scopes and ownership

Scopes describe the allowed region of a resource hierarchy (for example, a clinic, branch, department or record). Ownership describes the entity/actor that owns or is responsible for a resource. The same request may need both checks.

Avoid embedding authorization rules solely in route middleware. Keep a domain policy requirement near the operation plan and resource access so alternate transports (worker, CLI, MCP) cannot bypass it.

## 7.6 Delegation and elevation

Delegation allows one principal/agent to act under a bounded grant issued by an authority. A delegation grant should bind issuer, subject/agent, audience, permitted capabilities, resource/tenant scope, expiration, constraints and revocation state. The grant is not a reason to discard the original caller identity.

Elevation is a separate, time-bounded, audited permission for cross-plane or privileged operations. It should include reason, approver/dual-control when required, valid-from/expiry, target scope, operation list and immutable use/revoke events. Do not implement “support mode” as a permanent hidden superuser role.

## 7.7 Tenant data isolation

PostgreSQL tenant isolation combines database roles, Row-Level Security and transaction/session-bound tenant identity. MySQL tenant isolation uses schema/principal/pool routing and tenant-bound data-plane adapters; it is not equivalent to PostgreSQL RLS and needs its own review.

The platform notes currently state that MySQL tenant-plane work is a partial shipment and not accepted. Only reviewed tables should be tenant-accessible. New tables should default to platform-only until their ownership and tenant RLS/isolation contract has been approved. Missing tenant identity must fail closed.

## 7.8 Tenant lifecycle

A tenant lifecycle can include provisioning, plan/status changes, credential/pool enrollment, migration, suspension, drain, export, erasure and deprovisioning. These operations need:

- authenticated platform-level authority separate from tenant users;
- idempotent durable lifecycle records;
- explicit state transitions and retry/recovery semantics;
- tenant-scoped secret/connection isolation;
- bounded fan-out for tenant-specific migrations;
- immutable audit events and operator approvals for destructive work;
- data retention/legal hold and deletion propagation controls.

See `docs/engineering/KF10_TENANT_AUTHORITY_ISOLATION_LIFECYCLE.md` and the MySQL tenant migration shipment README for current implementation limits.

## 7.9 Production review checklist

- Authentication stage precedes tenant middleware.
- No header/body/query parameter is treated as proof of principal or tenant.
- Session/token expiry and revocation are checked.
- Membership status is current and tenant-specific.
- Capability and condition evaluation is centralized/reused by every transport.
- Scope and ownership are both enforced where applicable.
- Resource IDs are resolved within the authorized tenant boundary (BOLA protection).
- Elevated and delegated access is bound, expires and is audited.
- RLS/pool routing is tested with wrong tenant, missing tenant and wrong DB role.
- Cache, search, storage, jobs, exports and logs carry tenant partitioning consistently.
