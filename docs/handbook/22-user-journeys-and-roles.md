# 22. User journeys and operating roles

KELSON is a framework/platform. It provides the backend trust and execution machinery; each application defines the actual screens, language, business rules and customer-facing journey. This page explains the journeys KELSON is intended to support and the responsibilities of each role without claiming that one universal UI ships in the repository.

## 22.1 End user journey through a KELSON application

A typical application-specific user journey can follow this sequence:

1. **Entry:** user opens a web/mobile client or calls an API.
2. **Sign-in:** credential/session/OAuth2 flow verifies the user and produces a principal identity.
3. **Tenant selection:** if the user belongs to several tenants, the UI may let them choose one; the backend validates it against verified membership.
4. **Capability discovery:** the application displays features/actions the user is allowed to use. The UI hint is not an authorization decision.
5. **Action:** user submits a request such as booking, payment, upload or update.
6. **Validation:** HTTP boundary validates shape; domain service validates state and business invariants.
7. **Authorization:** capability, membership, scope, ownership, tenant status and current policy revision are checked.
8. **Execution:** command runs under a transaction; audit and outbox intent are persisted where required.
9. **Response:** immediate result or durable operation ID/status is returned.
10. **Follow-up:** job/event/workflow updates status or sends notification; client refreshes/polls/realtime subscribes under authorization.
11. **Account controls:** session/device/token revocation, consent, export or deletion requests go through their dedicated governed operations.

## 22.2 Example: appointment booking

The reference appointments example defines `appointments.book` and `appointments.list`. It compiles a module manifest into a `PlatformGraph`, registers operations through a `CommandBus`, requires `appointments.book`/`appointments.list` capabilities and records a mutation/outbox message when booking.

A production appointment application would add:

- verified patient/clinic identity and tenant membership;
- clinician/branch/department scope;
- availability and capacity constraints enforced transactionally;
- idempotency key so double-tap/retry does not double-book;
- notification consent and delivery receipt handling;
- cancellation/no-show/refund rules in domain operations;
- audit retention and patient data classification;
- durable database and search adapters.

The checked-in example's in-memory appointment vector is only a reference implementation of the operation shape; it does not establish the above production guarantees.

## 22.3 Tenant administrator journey

A tenant administrator typically:

1. signs in and is authenticated as a principal;
2. is checked for active membership and administrative capability within one tenant;
3. manages tenant users/roles through identity/membership operations;
4. configures application-level resources and feature access;
5. views tenant data via scope-limited read models;
6. initiates exports or deletion under data governance policy;
7. reviews audit/event records they are permitted to see.

Tenant administrators must not be able to alter platform-wide trust roots, database roles, serving fleet membership or key-agent identities unless they separately hold platform operator authority.

## 22.4 Application developer journey

- Select `keel` facade and create a composition root.
- Define domain contracts and operations.
- Declare required capability and scope.
- Add routes or transport bindings.
- Connect concrete adapters.
- Add config and migrations.
- Build tests for normal, denied, duplicate, failure and concurrency paths.
- Add views/UI or a frontend client.
- Deploy using a signed release and monitor telemetry.

Read [application development](05-application-development.md) and [data adapters](08-data-and-adapters.md).

## 22.5 Module developer journey

- Define module name/version and domain ownership.
- Write a reviewed manifest.
- Implement operations through the host/guest contract.
- Add authorization metadata and schema validation.
- Write module unit and ABI/conformance tests.
- Build and sign the module artifact.
- Update package index/sidecar and compatibility declaration.
- Stage and activate through the runtime generation mechanism only after the host path is integrated.

Read [modules and WASM](10-modules-extensions-and-wasm.md).

## 22.6 Platform operator journey

- Bootstrap database roles and migrate schema.
- Configure secret manager and trust roots.
- Register application/release artifact and verify digest, signature, SBOM and provenance.
- Enroll serving node identity and required hardware evidence.
- Request canary deployment and observe node acknowledgements.
- Promote only after health and policy gates.
- Verify desired/observed generation convergence.
- Drain/rollback using durable control-plane operations.
- Retain evidence for audit and incident response.

Read [operations](14-operations-and-deployment.md) and [control plane](12-control-plane-and-runtime-generations.md).

## 22.7 Security administrator journey

A security operator manages distinct trust domains: release signing, fleet host identity, provider evidence, key-agent client certificates and recipient encryption keys. They should have separate approval and rotation runbooks per domain. They do not reuse a single administrative key or credential for all planes.

A certificate/key rotation should record old/new fingerprints or key digests, epoch transition, activation window, revocation point, dependent hosts/artifacts and rollback limitations. KF23 currently has source-level lifecycle support but lacks protected HSM/TEE operation and complete production qualification.

## 22.8 What the user actually sees

The end-user's UI depends on the application. The KELSON workspace includes an example host with route and view code, but does not prove it ships a universal production dashboard or admin console. A product team must still design and implement:

- onboarding and authentication UX;
- tenant/workspace selection UX;
- permissions and access-denied states;
- long-running operation status and retry messaging;
- notifications, consent and preference settings;
- account security/session management;
- accessibility, localization and mobile responsive layout;
- customer support and safe recovery paths.

The platform provides backend contracts and execution boundaries that those screens should call; it does not replace product design or end-to-end usability testing.
