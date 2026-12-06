# KELSON L14 — Platform Services Reconciliation RFC

Status: PROPOSED (design) · Date: 2026-12-06 · Scope: **architecture reconciliation only — no code**

Reconciles the proposed "L14 Platform Services" layer (12 domains S01–S12 + shared service
contracts) against what **already exists** in this workspace.

Binds to, does not supersede:
- `docs/superpowers/specs/2026-12-06-kelson-kernel-master-rfc.md` (kernel/System 1).
- `docs/superpowers/specs/2026-12-06-l14-platform-runtime-reconciliation.md` (runtime).
- `docs/architecture/constitution/v1/02-CAPABILITY-OWNERSHIP.csv` (6-system model).

The single rule: **map every S-domain to a real owner before proposing any implementation.**

---

## 1. Headline: L14-services is ~95% already built, and its "shared contract foundation" exists

The document proposes building L14-00 (shared contracts: capability descriptor, error
taxonomy, lifecycle, provider registry, conformance) *before* the domains. That foundation
already exists in **`platform/keel-adapter-kit`**:

| Doc concept (§17) | Existing code (`platform/keel-adapter-kit/`) |
|---|---|
| `ProviderDescriptor` (§17.1) | `AdapterManifest` (`manifest.rs:14`): `adapter{id,version,modes,implements}`, `capabilities: BTreeMap`, `limits`, `lifecycle`, `conformance`, `security`, `operations`, `resilience`, `credentials` |
| Error taxonomy (§17.2) | `FailureMode`, `FailureMode` classifications (`contract.rs`); `keel_foundation::AppError` |
| Consistency/durability/idempotency/ordering guarantees (§2, §17.3) | `ConsistencyGuarantee`, `OrderingGuarantee`, `DurabilityGuarantee`, `IdempotencyGuarantee`, `CancellationGuarantee`, `RetrySafety` (`contract.rs`) |
| Provider qualification (§21.2) | `ConformanceSpec` **and a working harness**: `conformance.rs` (`QualificationStatus`, `RuntimeQualification`, `ConformanceEvidence`, `build_evidence`, `load_workspace_manifests`, `write_workspace_evidence`) |
| Lifecycle (§3.1) | `LifecycleSpec` (`manifest.rs`), `lifecycle.rs` (`AdapterState`, `HealthStatus`, `ReadinessReport`, `HealthReport`, `DrainReport`) |

So L14-00 is **~80% done**. The doc's advice "don't build 12 folders first, prove one provider
end-to-end" is correct — and the repo has already proven many.

---

## 2. S01–S12 reconciliation

Legend: EXISTS = usable today · PARTIAL = real pieces, named gap · MISSING = no owner.

| ID | Domain | State | Owner (evidence) | Gap |
|---|---|---|---|---|
| S01 | Networking | **EXISTS** | `keel-http-client` (2k), `keel-http` (11k) incl. ingress/egress/TLS; 53 files | No unified egress-policy/DNS-rebinding guard (policy scattered) |
| S02 | Storage | **EXISTS** | `keel-storage` (1.2k): `StoragePort`, `ObjectWriter`, `TenantStoragePort`, `TenantStorageShard`, `DiskRegistry` | Block/file/object/blob families not split into the doc's distinct contracts; conditional-write/version metadata surface thin |
| S03 | Database | **EXISTS** | `adapters` (Postgres+MySQL, RLS, transactions, migrations), `keel-transaction`, `keel-query` | MySQL isolation model not separately documented vs PG RLS |
| S04 | Messaging | **EXISTS** | `keel-events` (1.2k), outbox/inbox across 125 files, `keel-jobs` (5.7k) | Delivery-guarantee taxonomy + dead-letter/quarantine not one explicit contract |
| S05 | Identity & Secrets | **EXISTS** | `keel-identity`, `keel-tokens`, `keel-integrity` (2.5k), `keel-elevation` | KMS-vendor adapters + secret-lease lifecycle not unified |
| S06 | Configuration & Feature State | **EXISTS** | `keel-configuration` (**5.5k**), `keel-feature-flags` (865) | No immutable `ConfigGeneration` + atomic activate/rollback (same gap as K07) |
| S07 | Service Discovery | **PARTIAL** | `keel-registry` (8k: manifests/graph), 201 files of registration | No unified service-endpoint registry with leases/fencing (doc §11) |
| S08 | Cache & Coordination | **EXISTS** | `keel-cache` (2.2k), distributed lock/lease/fencing in `adapters/coordination`, 304 files | Cache vs coordination contracts not explicitly separated |
| S09 | Artifacts | **EXISTS** | manifests/signature/provenance/SBOM across 214 files, `keel-integrity` | Unified artifact registry front-door (doc §13) absent |
| S10 | Backup & Recovery | **PARTIAL** | `keel-deployment` (8.3k), `control/activation/durable_recovery`, checkpoints | No service-level backup orchestration/restore-verify contract (doc §14) |
| S11 | Observability | **EXISTS** | `keel-metrics` (cost/prom/registry/slo), `keel-telemetry`, `keel-tracing`, `keel-logging` (4.1k) | Unified cross-domain diagnostic contract (K13) |
| S12 | Integrations | **PARTIAL** | `keel-notifications` (2.6k), `keel-http-client`, `keel-tools` | Connector registry + webhook verification + idempotency-per-provider (doc §16) |

Net: **8 EXISTS, 4 PARTIAL (S05 secrets/KMS, S07 discovery, S10 backup, S12 integrations), 0 MISSING.**

---

## 3. The one genuine cross-cutting gap

**No unified `ProviderDescriptor` registry that spans domains.** Each crate declares its own
capabilities ad hoc (`keel-cache::capabilities()`, etc.), and `AdapterManifest` is not
registered anywhere queryable across domains. The doc's §17.1/§26 vision — a capability-
governed fabric where a consumer asks "who provides X with guarantee Y?" — has no single answer
surface.

**Owner:** `keel-adapter-kit` already owns the descriptor type; the gap is a **registry +
capability query** over the manifests it already defines. This is the smallest high-value slice.

**IMPLEMENTED (2026-12-06)** — `platform/keel-adapter-kit/src/registry.rs`:
`CapabilityRegistry` / `ProviderRef` index `Vec<AdapterManifest>` by id, port and truthy
capability; `from_manifests` rejects duplicate ids, `from_workspace` loads the shipped
`adapters/*/adapter.toml` (15 today), `providers_for_port` / `providers_with_capability`
answer "who provides X with guarantee Y?", and `ProviderRef::guarantees(port)` returns the
declared per-port guarantees. 4 unit tests, including one that indexes the real workspace
adapters and confirms `keel.persistence.postgres` implements `keel.port.transaction`.
Reuses `AdapterManifest` — no second descriptor. No new crate or dependency.

Everything else is: documented contract refinements (S02 storage families, S04 delivery
taxonomy, S05 KMS leases), or prerequisites already tracked elsewhere (S06↔K07 config
generations, S07 discovery↔L15, S11↔K13 diagnostics).

---

## 4. Ownership rules

- Provider **implementations** live per-domain (`keel-storage`, `adapters`, `keel-cache`, …),
  never in `keel-adapter-kit` (which is `adapter-support`: contracts, manifests, conformance,
  resilience primitives only).
- **Contracts** and the descriptor type live in `keel-adapter-kit` (and `keel-contracts` for
  cross-cutting ports like `AuthorizationPort`).
- Applications reach services **through L16/L17 facades**, never a provider SDK (doc §26).
- Kernel (`crates/kernel`) must never depend on any L14 crate (RF04 fence; enforced).
- No new `crates/platform-services/service-core/…` 12-folder tree until one provider is proven
  end-to-end (doc §24 itself says so).

---

## 5. Recommended vertical slices (doc order, re-pointed)

The doc's §24 sequence, mapped to what's real:

| Doc step | Here |
|---|---|
| L14-00 contracts | **Mostly EXISTS** in `keel-adapter-kit`; add the capability registry slice |
| L14-01 DB + storage | EXISTS (adapters, keel-storage); refine storage-family contracts |
| L14-02 identity + secrets | EXISTS; unify KMS/lease lifecycle |
| L14-03 configuration | EXISTS minus **ConfigGeneration** (K07) |
| L14-04 messaging | EXISTS; consolidate delivery/outbox contracts |
| L14-05 networking + discovery | EXISTS (http); discovery PARTIAL |
| L14-06 cache + coordination | EXISTS; split contracts |
| L14-07 artifacts | EXISTS; add registry front-door |
| L14-08 backup | PARTIAL; orchestration contract |
| L14-09 integrations | PARTIAL; connector registry |

---

## 6. Explicit non-goals

- No 12-domain folder scaffolding (the doc forbids it; §18 says "proposed logical layout, not
  a claim these paths exist").
- No parallel "service fabric" front door until a consumer needs one.
- No re-implementing provider semantics behind a lowest-common-denominator API (doc §7 itself
  warns against this).
- No code in this RFC; each slice gets its own spec → plan → TDD cycle.

---

## 7. Acceptance for this RFC

Every S-domain has a cited owner; the shared-contract foundation is confirmed to be
`keel-adapter-kit`; the one cross-cutting gap (capability registry) is **implemented**
(`registry.rs`, 4 tests green) as the first slice. Further slices (CLI listing, runtime
wiring, conformance-status join) are follow-ups, not part of this RFC.
