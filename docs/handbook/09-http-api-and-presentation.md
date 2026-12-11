# 9. HTTP, APIs, validation, views and realtime presentation

## 9.1 HTTP is an adapter, not the domain

`platform/eghil-http` supplies HTTP/presentation integration: request/response envelopes, middleware, CSRF, cookies, security headers, JWT/session paths, pagination, signed URLs, static files, uploads and view models. `platform/eghil-http-client` provides outbound HTTP client contracts/adaptation with deadlines, retry and redaction. The application host and host demo show how to mount route trees and operational endpoints.

Business authorization must not exist only in the route layer. Each route should resolve to a governed command/query or equivalent service contract so a worker, CLI or MCP transport cannot bypass the same operation rules.

## 9.2 Ingress sequence

1. Bound request body, headers, media type and connection behavior.
2. Normalize route/method and reject malformed paths.
3. Apply transport-level security policy (trusted proxy, TLS termination assumptions, security headers and CSRF on browser/web routes).
4. Authenticate credentials.
5. Establish the verified principal and tenant context.
6. Validate the payload at the boundary.
7. Resolve operation and policy.
8. Execute and translate safe errors to the expected response format.
9. Add correlation identifiers and emit audit/telemetry under redaction policy.

A web/API split may have different browser security needs. Do not apply browser CSRF cookies to machine APIs indiscriminately; do not disable CSRF for browser routes by mistake. The current config has explicit CSRF skip paths; keep them narrow and use provider signature verification for webhook exceptions.

## 9.3 Error responses

The HTTP package supports a standard response envelope and RFC 7807 `application/problem+json` behavior. Response format should be predictable for clients. A public error should disclose the safe category/status and correlation ID, not SQL text, stack traces, token values, provider credentials or internal policy details.

Development debug configuration must not leak into staging/production. Error rendering should be tested for both JSON and problem+json clients.

## 9.4 Request validation and API contracts

Use boundary validators and form/request models to validate types, lengths, formats, ranges, enums, cross-field invariants and unknown fields. Then revalidate business invariants inside the domain operation because a valid JSON object does not mean the requested state transition is permitted.

API contract governance is an explicit remaining issue in KF23.16: the current status reports no complete API registry/codegen/OpenAPI operation authorization inventory or BOLA/BFLA suite. Treat the API contract surface as needing additional governance rather than assuming every route is already described by the public API registry.

## 9.5 Cookies and session security

Session identity and browser cookies require secure attributes and rotation/revocation handling. The config sample contains a cookie-encryption flag deliberately off until consumers support sealed values. Do not switch cookie encryption on globally without verifying every producer/consumer and migration path. Production cookies should use secure transport, HttpOnly, appropriate SameSite policy and bounded lifetimes.

## 9.6 CSRF and security headers

The dev config notes that web-plane CSRF double-submit checks are intended to be always on, with explicit exact skip paths. The API plane should not be confused with the browser web plane. Security header configuration includes HSTS, `nosniff`, CSP and Referrer-Policy. HSTS must be used only where HTTPS is guaranteed, and CSP must be tuned to actual application assets/scripts. Avoid emitting contradictory headers at both edge and app layers.

## 9.7 Views and view models

`platform/eghil-views` uses an interpreted AST and JSON context with familiar template directives. The design deliberately avoids arbitrary PHP evaluation. A view binding associates a view name with a view model and declared field schema; only declared fields are governed by that schema. View model data should be explicitly assembled and classified, not passed wholesale from persistence entities.

The view layer should be treated as presentation: policy and data authorization must be enforced before the model reaches the renderer. For live views, the realtime transport is feature-gated; the facade's `realtime` feature forwards to the view live transport.

## 9.8 Static assets and uploads

Static asset serving must prevent path traversal, symlink/TOCTOU escape and accidental exposure of internal storage. Signed asset manifests and integrity policy are required for release assets. Uploads require maximum size, content validation, quarantine/scanning, ownership/tenant binding and cleanup policy. The current KF23 status lists gaps around full signed asset chains, quarantine scanning, CDN purge and platform-independent TOCTOU-safe open; do not imply those are complete.

## 9.9 Realtime transport

`platform/eghil-realtime` contains WebSocket/SSE-oriented broadcasting support. Realtime subscriptions must be bound to authenticated principal, tenant and resource scope. Reauthorize after membership/policy changes or use short-lived subscription grants with revocation. Do not rely on the channel name supplied by the client as an access check.

## 9.10 API production checklist

- Every route has an owner and documented method/path/request/response schema.
- Authentication and tenant context are installed before handlers.
- Operation policy is transport-independent.
- Validation and pagination are bounded.
- Errors are safe and stable.
- CSRF applies to browser unsafe methods.
- CORS, proxy and TLS assumptions are explicit.
- Upload/download and static file paths have traversal, size and scanning controls.
- Realtime channels enforce tenant/resource authorization.
- API inventory, OpenAPI, BOLA/BFLA and rate-limit tests exist before claiming governed API coverage.
