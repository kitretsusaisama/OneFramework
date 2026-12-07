# KELSON — Project and Framework Handbook

**Documentation set:** 28 November 2026  
**Scope:** the whole checked-in KELSON/KEEL workspace, not only KF23  
**Primary audience:** application developers, module authors, platform engineers, security reviewers, SREs and operators

KELSON is a Rust-based application framework and enterprise platform workspace. `keel` is the intended application-facing Rust facade; the workspace also contains its kernel, runtime, services, infrastructure adapters, control plane, release/trust tooling, WASM module system, command-line tools and conformance assets. This handbook explains how those parts relate and how people are expected to use them.

> **Evidence rule:** this handbook documents the current source tree. A declared interface, feature, example, migration or report is not proof that the complete path is integrated, compiled, deployed or production-qualified. Each page calls out important boundaries. Runtime claims require executable evidence from the pinned toolchain and the required external systems.

## Start here

| Your role | Recommended reading | What you will learn |
|---|---|---|
| New to KELSON | [Project overview](01-project-overview.md), [architecture](02-architecture-and-data-flow.md), [repository map](03-repository-map.md) | What the platform is, how it is divided and where things live |
| Application developer | [Getting started](04-getting-started.md), [application development](05-application-development.md), [configuration](19-configuration-reference.md) | How to create an application, configure boot and compose routes/providers |
| Domain/module author | [Modules and WASM](10-modules-extensions-and-wasm.md), [runtime execution](06-runtime-execution.md), [testing](16-testing-and-qualification.md) | How operations, manifests, contracts and modules fit together |
| API/backend developer | [HTTP and views](09-http-api-and-presentation.md), [identity and tenancy](07-identity-authorization-and-tenancy.md), [data and adapters](08-data-and-adapters.md) | Request admission, access checks, database boundaries and presentation contracts |
| AI/MCP developer | [AI, tools and MCP](11-ai-agents-tools-and-mcp.md), [security](15-security-model-and-threat-boundaries.md) | How AI tools reuse normal authorization and operation execution |
| Platform/control-plane engineer | [Control plane and generations](12-control-plane-and-runtime-generations.md), [release lifecycle](13-build-release-and-supply-chain.md), [KF roadmap](18-engineering-milestones.md) | Desired state, activation, rollout, provenance and runtime trust |
| Operator/SRE | [Operations](14-operations-and-deployment.md), [CLI](17-cli-and-engineering-workflows.md), [security](15-security-model-and-threat-boundaries.md) | Installation, health, rollback, troubleshooting and recovery |
| Security reviewer | [Security model](15-security-model-and-threat-boundaries.md), [qualification](16-testing-and-qualification.md), [KF23 encrypted artifacts](21-kf23-encrypted-artifacts.md) | Trust boundaries, failure modes, test evidence and known gaps |
| End-user/product owner | [User journeys](22-user-journeys-and-roles.md) | What the underlying application user, tenant admin and operator experience—and what is application-specific |

## Handbook contents

1. [Project overview and terminology](01-project-overview.md)
2. [Architecture, planes and end-to-end data flow](02-architecture-and-data-flow.md)
3. [Repository map and source-of-truth hierarchy](03-repository-map.md)
4. [Getting started and environment setup](04-getting-started.md)
5. [Application development and boot lifecycle](05-application-development.md)
6. [Runtime execution: commands, queries, transactions, jobs and workflows](06-runtime-execution.md)
7. [Identity, authorization, scope, ownership and tenancy](07-identity-authorization-and-tenancy.md)
8. [Data, persistence and infrastructure adapters](08-data-and-adapters.md)
9. [HTTP, APIs, validation, views and realtime presentation](09-http-api-and-presentation.md)
10. [Modules, extensions and WebAssembly](10-modules-extensions-and-wasm.md)
11. [AI agents, tools and MCP](11-ai-agents-tools-and-mcp.md)
12. [Control plane, runtime generations and no-rebuild model](12-control-plane-and-runtime-generations.md)
13. [Build, release, signing and software supply chain](13-build-release-and-supply-chain.md)
14. [Operations, deployment, scaling and recovery](14-operations-and-deployment.md)
15. [Security model and trust boundaries](15-security-model-and-threat-boundaries.md)
16. [Testing, conformance and qualification](16-testing-and-qualification.md)
17. [CLI and engineering workflows](17-cli-and-engineering-workflows.md)
18. [Engineering milestones KF00–KF23](18-engineering-milestones.md)
19. [Configuration reference](19-configuration-reference.md)
20. [Workspace package catalogue](20-workspace-package-catalogue.md)
21. [KF23 encrypted artifacts and key-agent protocol](21-kf23-encrypted-artifacts.md)
22. [User journeys and operating roles](22-user-journeys-and-roles.md)
23. [Glossary and troubleshooting](23-glossary-and-troubleshooting.md)
24. [Subsystem integration map](24-subsystem-integration-map.md)

## Documentation delivery and maintenance

See the [documentation completion report](DOCUMENTATION-COMPLETION-REPORT.md) for coverage, regeneration instructions, validation results and the limits of this handbook.

## Existing technical sources retained as deeper references

The handbook is the navigation layer; it does not replace focused specifications, ADRs, implementation reports or runbooks. Relevant existing sources include:

- `docs/architecture/constitution/v2/` — architecture constitution, ownership and decision process (draft status must be respected).
- `docs/engineering/` — KF00–KF15 engineering records and verification notes.
- `docs/architecture/` — KF18–KF22 architecture records.
- `docs/operations/` — KF18–KF22 rollout, trust and qualification procedures.
- `docs/runbooks/` and `runbooks/` — subsystem and operational procedures.
- `specs/` — runtime, security, contracts, build-system and release specifications.
- `KF23-IMPLEMENTATION-STATUS.md`, `KF23-HPKE-KEY-AGENT-PROTOCOL.md`, `KF23-KEY-LIFECYCLE-ROTATION-RUNBOOK.md` — current encrypted-artifact status, protocol and lifecycle runbook.
- `BACKLOG.md` — engineering acceptance backlog; use it for unresolved work, not as proof of delivery.

## Current source-verification snapshot

The snapshot used to write this handbook has 79 declared Cargo workspace members and 100 parseable non-template Cargo manifests. The repository-integrity preflight (KF-00) passed with zero blockers. It recorded warnings because Git metadata and the Rust toolchain were unavailable. The architecture-governance preflight (KF-01) remained blocked: 22 dependency-policy blockers and 181 warnings were reported, including unreviewed dependency edges, unapproved exceptions and missing owner/canonicality decisions. See [qualification](16-testing-and-qualification.md) for the distinction.

No claim is made here that the workspace compiles, the full test suite passes, or all external services are production-ready. The Rust toolchain is pinned to 1.92.0 and was not installed in the documentation environment.

## Documentation maintenance rules

- Link claims to source paths, tests, schemas, migrations or existing technical reports.
- Mark statements as **implemented in source**, **feature-gated**, **interface only**, **example-only**, **planned**, **NOT_RUN** or **qualified** where material.
- Never translate a trait into a provider implementation, an in-memory fake into a durable service, or a CI workflow into a passing CI run.
- Keep user-facing quickstarts aligned with checked-in examples; remove stale commands and sample configuration values.
- Update the package catalogue when workspace manifests change.
- Use the exact checked-in names (`keel-*`, `kelson-*`, KF identifiers); do not invent package aliases or milestones.
