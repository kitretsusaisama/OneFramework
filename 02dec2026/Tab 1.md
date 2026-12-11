# KELSON V9 — Production Engineering Specification

Nov 29, 2026 · @Vi

## 0. Status and authority

V9 turns V8's governance and qualification rules into concrete, testable engineering: types, protocols, schemas, algorithms and pass/fail gates. It supplements V8 and V6; it does not reprint them and does not override a ratified ADR, the existing `deps-policy.toml`, API registry, package-ownership register or constitution.

- **Status:** proposed engineering specification. No architecture-board ratification, source implementation or qualification evidence is claimed.
- **Baseline:** Increment 18 (`KELSON-One-Framework-Refactor-18.zip`) as audited in V8 §21: 79 members, 725 shipped edges, 0 static cycles, 0 of 79 owners approved, Cargo and rustc not run.
- **Precedence:** ratified records > V8 addendum > V9 > V6 retained material. Where V9 names a specific library or algorithm, it is a candidate that needs an ADR, not a decision.
- **Reading rule:** every code block is a normative shape (types, invariants, SQL semantics), not copy-paste-ready source. Names follow the repository's `keel-*` / `kelson` conventions and must be reconciled with actual module paths at implementation time.
- **What "more advanced" means here:** each V8 requirement that said *must be bounded*, *must be fenced* or *must be proven* now has the mechanism, the invariant, the failure test and the evidence artifact that would prove it.

Normative RFCs for every layer, down to element-level requirements: RFC Index

&#91;embedded content: architecture at a glance · layers, facade, authorities\]

Arrows point in the allowed dependency direction. The dashed link is the only way an authority reaches the framework: control publishes admitted generations; it never calls into request handling.

## 1. Gap analysis: where V8 stops short of production

V8 is correct about *what* must be true; it rarely says *how* it becomes true or *what artifact proves it*. Fourteen gaps block an RC-grade claim even if every V8 governance item closes.

| # | V8 requirement | What is still unspecified | Risk if left open | V9 § |
| --- | --- | --- | --- | --- |
| G1 | Trusted context must not be forgeable (§23.2) | Type-level mechanism; who may construct; how authority crosses `await`, threads and WASM | Any `pub` constructor or `Deserialize` derive re-opens RF15 | 2 |
| G2 | Activation has durable intent and fencing (§27.4) | Ledger schema, CAS statement, per-write fence check, ambiguity recovery | Split-brain activation; stale controller commits | 3 |
| G3 | Tests must target invariants (§34.3) | Which invariants, which checker, how interleavings are explored | Rare races only appear in production | 4 |
| G4 | Authorization is default-deny, explainable (§23.2) | Policy language, analyzer, delegation format, cache invalidation | Hand-rolled policy engine with unprovable semantics | 5 |
| G5 | RLS with non-owner role and pool reset (§28.2) | Exact DDL, GUC handling, reset statement, leak test | Tenant context survives connection reuse | 6 |
| G6 | At-least-once with idempotent effect (§27.5) | Table shapes, claim query, retention, ambiguous-outcome ledger | Duplicate payments, lost outbox rows | 7 |
| G7 | Bounded queues and fair scheduling (§27.1–27.2) | Limit algorithm, fairness discipline, retry budget, shed order | Metastable failure under retry storms | 8 |
| G8 | WASM budgets and isolation (§31) | Allocator strategy, instantiation path, Spectre posture, WIT world | Either slow (fresh instance per call) or leaky (shared state) | 9 |
| G9 | Provenance, SBOM, signatures (§30) | Builder isolation level, reproducibility controls, dependency audit trail | Unverifiable "SLSA" claim | 10 |
| G10 | Key lifecycle (§29.3) | Key hierarchy, algorithm agility, PQ migration path | Harvest-now-decrypt-later exposure; unrotatable roots | 11 |
| G11 | No unmeasured "fast" claim (§36) | Load-generation method, statistical gate, deterministic CI metric | Coordinated omission hides p99; noisy CI blocks or passes randomly | 12 |
| G12 | SLOs and alerting (§32.3) | Alert math, burn windows, error-budget policy | Pager fatigue or silent budget exhaustion | 13 |
| G13 | Failure domains (§33.1) | Blast-radius unit, tenant placement, control-plane-down behaviour | One bad tenant or deploy takes down all tenants | 14 |
| G14 | Canary and rollback (§30.6) | Promotion decision procedure, bake time, auto-rollback trigger | Human-judged canaries pass regressions | 15 |

Two further gaps are process, not mechanism: V8's dependency rules are checked by a pre-Cargo script but not by compiler-backed fitness functions (§16), and its evidence states have no machine-readable schema that CI can enforce (§17).

## 2. Authority as types: making forgery a compile error

Authority-bearing values are constructible only by the authority that issues them, and every mutation requires a value that proves authorization happened. This closes RF15 structurally instead of by review.

&#91;embedded content: authority chain · credential to tenant-scoped mutation\]

### 2.1 Placement

- **Kernel (L0)** holds only inert identifiers: `PrincipalId`, `TenantId`, `OperationId`, `GenerationId`, `FenceEpoch`, `Deadline`. None of them carries authority.
- **`keel-identity` (L1)** owns `VerifiedPrincipal` and is the only crate that can construct it.
- **`keel-policies` (L1)** owns `Grant<A, R>` and is the only crate that can construct it.
- **`keel-tenancy` (L1)** owns `TenantScope` and `TenantTx`.

This resolves the V8 §24.2 hypothesis for `identity/principal.rs`: the principal *reference* stays in Kernel; the *verified* principal moves to L1.

### 2.2 Normative shapes

```rust
// keel-identity
pub struct VerifiedPrincipal(Arc<Inner>);          // no pub fields, no Default
struct Inner {
    id: PrincipalId, issuer: IssuerId, audience: Audience,
    auth_method: AuthMethod, assurance: Assurance,
    issued_at: Instant, expires_at: Instant, session: Option<SessionId>,
}
impl VerifiedPrincipal {
    pub fn id(&self) -> PrincipalId { self.0.id }
    pub fn is_live(&self, now: Instant) -> bool { now < self.0.expires_at }
    pub(crate) fn mint(inner: Inner) -> Self { Self(Arc::new(inner)) } // only verifiers
}
// Deliberately NOT implemented: Deserialize, Default, From<PrincipalId>.

// keel-policies
pub struct Grant<A: Action, R: Resource> {
    principal: PrincipalId, tenant: TenantId, resource: R::Id,
    policy_rev: PolicyRevision, expires_at: Instant,
    _a: PhantomData<fn() -> A>,
}
pub trait Authorizer {
    fn authorize<A: Action, R: Resource>(
        &self, who: &VerifiedPrincipal, scope: &TenantScope, res: &R,
    ) -> Result<Grant<A, R>, Denied>;
}

// keel-tenancy
pub struct TenantScope { tenant: TenantId, membership_rev: Revision, _seal: Seal }
pub struct TenantTx<'s> { /* wraps sqlx::Transaction; set_config already applied */ }

// Application repository port: mutation requires proof of authorization
trait OrderRepo {
    async fn update(&self, tx: &mut TenantTx<'_>, g: &Grant<Write, Order>, o: &Order)
        -> Result<(), RepoError>;
}
```

### 2.3 Operation context and lifecycle typestate

```rust
pub struct OpCtx<'g> {
    pub op: OperationId, pub deadline: Deadline, pub cancel: CancellationToken,
    pub generation: &'g PinnedGeneration,     // borrow ties ctx lifetime to the pin
    pub fence: FenceEpoch, pub trace: TraceContext,  // trace = correlation only
}

pub struct Host<S> { state: S }
impl Host<Configured> { pub fn validate(self) -> Result<Host<Validated>, BootError> }
impl Host<Validated>  { pub async fn start(self) -> Result<Host<Ready>, BootError> }
impl Host<Ready>      { pub async fn drain(self, by: Deadline) -> Host<Stopped> }
```

Transitions consume `self`, so a host cannot be both `Ready` and `Draining`, and readiness cannot be reported from a `Validated` value.

### 2.4 Rules that make the types meaningful

- Authority is passed explicitly as a parameter. No task-locals or thread-locals for principal, tenant or grant: `tokio::spawn` would silently drop or leak them.
- A `Grant` is checked again at effect time for `expires_at` and `policy_rev`; holding a grant across a long `await` does not extend it.
- Crossing a process boundary uses a signed `PrincipalAssertion` (issuer, audience, expiry, nonce), re-verified on receipt into a fresh `VerifiedPrincipal`.
- WASM guests never receive authority values; the host keeps them and passes an opaque, per-call handle index (§9).
- `Debug` on authority types prints ids only; secrets and tokens never implement `Debug` or `Display`.

### 2.5 Proof obligations

| Obligation | Mechanism | Evidence |
| --- | --- | --- |
| No external construction of `VerifiedPrincipal`, `Grant`, `TenantScope` | `trybuild` compile-fail cases in `conformance/public-api` | Test report, one case per constructor path including `serde_json::from_str` |
| No `Deserialize` on authority types | Fitness function over rustdoc JSON (§16) | CI job output listing zero offenders |
| Every repository mutation takes a `Grant` | Fitness function over public trait signatures | Same |
| Expired grant rejected at effect time | Unit + property test with controlled clock | Test report |
| Authority not propagated via task-local | `clippy::disallowed_methods` on `tokio::task_local!` inside L1 security crates | Clippy log |

## 3. Runtime generation activation protocol

Activation is a single compare-and-swap on a durable head row, guarded by a database-issued fencing epoch; everything else is preparation or reconciliation. The protocol tolerates controller crash, lost acknowledgement, duplicate requests and stale leaders.

### 3.1 Invariants

| Id | Invariant | Enforced by |
| --- | --- | --- |
| A1 | At most one active head per application | `active_head` primary key |
| A2 | `head_seq` strictly increases; generations are never reused | CAS increments; `generation_id` sequence |
| A3 | A commit succeeds only with the current, unexpired fence epoch | Fence predicate inside the CAS statement |
| A4 | Every request and job observes exactly one generation for its lifetime | `PinnedGeneration` borrowed by `OpCtx` (§2.3) |
| A5 | No node serves a generation absent from the committed ledger | Node admission checks head before swap |
| A6 | Rollback is a new activation to an older verified generation; `head_seq` still increases | No `UPDATE` that lowers `head_seq` or `fence.epoch` |
| A7 | A retried request with the same `activation_id` never produces a second commit | `activation_id` is the idempotency key |

### 3.2 Durable schema (PostgreSQL, control database)

```sql
CREATE TABLE control.fence (
  scope        text PRIMARY KEY,                 -- e.g. 'app:<uuid>'
  epoch        bigint NOT NULL CHECK (epoch > 0),
  holder       text NOT NULL,                    -- controller instance id
  lease_until  timestamptz NOT NULL              -- set from DB clock only
);

CREATE TABLE control.generation (
  generation_id   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  app_id          uuid   NOT NULL,
  plan_digest     bytea  NOT NULL,
  bundle_digest   bytea  NOT NULL,              -- host + module set + config snapshot
  abi_profile     text   NOT NULL,
  evidence_digest bytea  NOT NULL,              -- §17 evidence record
  created_at      timestamptz NOT NULL DEFAULT now(),
  UNIQUE (app_id, plan_digest, bundle_digest)
);

CREATE TABLE control.activation (
  activation_id   uuid PRIMARY KEY,             -- client-chosen idempotency key
  app_id          uuid   NOT NULL,
  from_generation bigint,
  to_generation   bigint NOT NULL REFERENCES control.generation,
  fence_epoch     bigint NOT NULL,
  state           text   NOT NULL CHECK (state IN
                    ('intent','committed','aborted','superseded')),
  rollout_scope   jsonb  NOT NULL,
  requested_by    text   NOT NULL,
  reason          text   NOT NULL,
  updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE control.active_head (
  app_id         uuid PRIMARY KEY,
  generation_id  bigint NOT NULL REFERENCES control.generation,
  activation_id  uuid   NOT NULL REFERENCES control.activation,
  fence_epoch    bigint NOT NULL,
  head_seq       bigint NOT NULL
);

CREATE TABLE control.node_ack (
  activation_id     uuid NOT NULL REFERENCES control.activation,
  node_id           text NOT NULL,
  node_incarnation  uuid NOT NULL,              -- new on every process start
  observed_gen      bigint NOT NULL,
  state             text NOT NULL CHECK (state IN ('staged','serving','failed','quarantined')),
  detail_digest     bytea,
  acked_at          timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (activation_id, node_id, node_incarnation)
);
```

### 3.3 Fence acquisition and the commit CAS

```sql
-- Acquire or renew leadership; DB clock is the only time source.
UPDATE control.fence
   SET epoch = epoch + 1, holder = $me, lease_until = now() + $ttl
 WHERE scope = $scope AND (lease_until < now() OR holder = $me)
RETURNING epoch;

-- Commit (single transaction, SERIALIZABLE or with row locks):
UPDATE control.active_head h
   SET generation_id = $to, activation_id = $act,
       fence_epoch = $epoch, head_seq = h.head_seq + 1
 WHERE h.app_id = $app
   AND h.generation_id = $expected_from
   AND EXISTS (SELECT 1 FROM control.fence f
                WHERE f.scope = $scope AND f.epoch = $epoch
                  AND f.holder = $me AND f.lease_until > now())
RETURNING h.head_seq;
UPDATE control.activation SET state = 'committed', updated_at = now()
 WHERE activation_id = $act AND state = 'intent';
```

Zero rows from the CAS means one of three things, resolved by re-reading `active_head`: the head already carries `$act` (a previous attempt committed: return success), another activation won (return `Conflict` with the winner), or the fence was lost (step down, never retry with the old epoch).

### 3.4 Controller procedure

1. Insert `activation` with `state='intent'` using the caller's `activation_id`. A duplicate key returns the existing row.
2. Verify the target generation's evidence (signature, provenance, ABI, policy) against current trust roots; revocation since registration aborts.
3. Drive canary nodes to `staged` (§15). Staging never touches the serving pointer.
4. Run the commit CAS. On timeout, re-read; never mint a new `activation_id`.
5. Publish the new head on a notification channel (`LISTEN/NOTIFY` or equivalent). Nodes that miss it converge by periodic head polling.
6. Reconcile `node_ack` until every in-scope incarnation reports `serving` or is quarantined. Convergence is a measured outcome (`NR-FLEET`), not an assumption.

### 3.5 Serving-node procedure

1. Observe a head newer than the local one; fetch the bundle by digest, never by tag.
2. Verify digest, signature identity, provenance, ABI and capability grants locally (defence in depth against a compromised controller).
3. Instantiate and run readiness probes pinned to the candidate.
4. Swap the serving handle (`ArcSwap<Generation>`). New requests call `load_full()` and hold the `Arc` for their lifetime.
5. Ack `serving` with `node_incarnation` and observed generation.
6. Retire the old generation when its strong count reaches one, or quarantine stragglers after the drain deadline and record which operations were cancelled.

A node that cannot verify the head stays on its last verified generation and acks `failed`; it never serves an unverified candidate to look converged. A state-machine diagram of §3.4–3.5 appears under §4, where the same states are model-checked.

## 4. Formal verification and deterministic simulation

Every protocol whose failure is silent (activation, leases, outbox relay, sagas) gets a model-checked specification and a deterministic simulation suite that replays any failing seed bit-for-bit. Ordinary tests stay, but they cannot find the interleavings that break these protocols.

### 4.1 Verification ladder

| Target | Technique | Tool candidates | Scope | Cadence |
| --- | --- | --- | --- | --- |
| Activation, fencing, leases, outbox relay, saga | Model checking of a protocol spec: safety (A1–A7, §7 invariants) and liveness under fairness | TLA+ with TLC or Apalache; Quint; P | 2–4 nodes, 2 controllers, message loss, duplication, crash-restart | On every PR touching the protocol |
| `ArcSwap` serving handle, cancellation, admission semaphores | Exhaustive interleaving of small concurrent programs | `loom` | Kernel and runtime primitives | Every PR |
| Kernel parsers, digest canonicalisation, budget arithmetic, any `unsafe` | Bounded model checking | `kani` | Pure functions, ≤ a few hundred lines each | Every PR |
| Undefined behaviour | Interpreter checks | `miri`, sanitizers on nightly | Every `unsafe` block | Every PR |
| Repositories, policy cache, idempotency ledger | State-machine property testing against a reference model | `proptest` with state-machine tests | Per adapter | Every PR |
| Whole control plane + serving nodes | Deterministic simulation (single thread, seeded RNG, virtual clock, simulated network and disk) | `turmoil`; `madsim`; hybrid via libc time/entropy overrides | Multi-node scenarios with nemesis | 500 seeds per PR, 50k nightly (calibrate to runner budget) |
| Real cluster with real PostgreSQL | Fault injection with history checking | Jepsen-style harness; Elle-style transaction anomaly checker | PG kill, partition, pause, disk full | Nightly and pre-RC |

### 4.2 Deterministic simulation contract

- **Determinism is tested, not assumed.** Each seed runs twice; the hash of the event trace must match, or the run fails as `NON_DETERMINISTIC`.
- **All entropy and time go through ports.** `Clock`, `Rng`, `Net`, `Fs` are Kernel/runtime ports; production binds real implementations, simulation binds simulated ones. Direct `Instant::now()`, `rand::thread_rng()` or `std::collections::HashMap` with random state inside simulated crates is a fitness-function failure (§16).
- **Fakes are qualified, not trusted.** The in-simulation database is an in-memory implementation of the same repository and lease ports, and must pass the identical conformance suite that real PostgreSQL passes. A semantic gap between fake and real is a conformance bug.
- **Nemesis menu:** drop, delay, duplicate and reorder messages; partition any subset; kill and restart a process with a new incarnation; pause a process past its lease; fail a disk write after it is acknowledged by the OS but before fsync.
- **Oracles check invariants continuously**, not only at test end: A1–A7, "no duplicate business effect", "no cross-tenant read", "every accepted request completes or is observably cancelled".
- **Failing seeds are artifacts.** A failure emits seed, binary digest, scenario and minimized trace; the seed becomes a permanent regression case.

### 4.3 Spec-to-code linkage

A model only helps if the code still matches it. Two controls:

1. **Trace validation:** simulation runs export protocol events in the spec's vocabulary; a checker confirms each recorded trace is a behaviour the spec allows.
2. **Change coupling:** a PR that modifies `crates/control/src/rollout/**`, `generation/**` or the lease code must modify `specs/runtime/*.tla` (or the chosen spec language) or carry a reviewed waiver stating why the protocol is unchanged.

### 4.4 What this does not cover

Model checking proves the model, not the binary. Simulation explores many interleavings, not all. Neither replaces real-PostgreSQL integration tests, because isolation-level and locking behaviour can only be confirmed against the engine itself.

The activation state machines that these specs check:

&#91;embedded content: activation lifecycle · controller row and serving node\]

Only the CAS moves the head; nodes follow the committed head and never self-promote. A node that fails verification keeps serving its last verified generation.

## 5. Authorization engine and delegation

Adopt an analyzable, formally modelled policy language behind the `Authorizer` port instead of a hand-rolled engine, and use attenuable signed tokens for delegation to workers, services and agents. Both are candidates requiring ADR-AUTHZ-01 and ADR-AUTHZ-02.

### 5.1 Policy language: Cedar as the primary candidate

Cedar is open source, written in Rust, and supports RBAC and ABAC idioms. Its authorizer and validator have executable formal models in Lean with mechanized proofs, including that a satisfied `forbid` always produces deny and that the validator is sound with respect to type errors ([AWS](https://aws.amazon.com/blogs/opensource/lean-into-verified-software-development), [Disselkoen et al. 2024](https://arxiv.org/abs/2407.01688)). KELSON gets those properties without maintaining its own proofs, and keeps the port so the engine stays replaceable.

```cedar
// Tenant boundary: a hard forbid that no permit can override
forbid (principal, action, resource)
unless { resource has tenant && resource.tenant == context.verified_tenant };

// Role-based write inside the tenant
permit (principal in Role::"order-editor", action == Action::"order:update", resource)
when  { resource.status != "closed" };

// High-risk action requires recent step-up
forbid (principal, action == Action::"payment:refund", resource)
unless { context.auth_assurance >= 2 && context.auth_age_secs < 300 };
```

`context.verified_tenant` comes from `TenantScope`, never from request input. The tenant `forbid` is a platform policy that applications cannot remove.

### 5.2 Policy lifecycle as a D1 artifact

1. **Validate** against the entity schema; an invalid policy set is rejected before signing.
2. **Test** with a golden decision suite: per role and resource class, the expected allow or deny. A change that flips any golden case needs an explicit fixture update in the same PR.
3. **Analyze** permissiveness: compare old and new policy sets for requests newly allowed. Use the language's SMT-based analysis where available (confirm current tooling in the ADR); otherwise, differential evaluation over a generated request corpus.
4. **Shadow** the new revision in production: evaluate both, enforce the old one, log every divergence for a bake period (§15).
5. **Activate** through the §3 protocol; the decision log records the policy revision per decision.

### 5.3 Relationships and hierarchy

Model Platform → Tenant → Facility → Department as an entity hierarchy evaluated with `in`. Load only the entities a request needs, bounded by count and depth. A Zanzibar-style relationship service (SpiceDB, OpenFGA) is deferred until measured graph size or write rate exceeds what per-request entity loading handles; adopting one later means adding its consistency token to `OpCtx`.

### 5.4 Decision cache and revocation

| Risk class | Cache | Maximum staleness | On freshness unknown |
| --- | --- | --- | --- |
| Read, low sensitivity | Yes | Bounded, configured per deployment | Serve from cache within bound |
| Write | Yes, with revision check | Must match current `membership_rev` and `policy_rev` | Re-evaluate |
| Privileged (refund, export, admin, role change) | No | Zero | Deny |

Cache key: `(principal, tenant, action, resource, policy_rev, entity_rev, membership_rev)`. Revocation increments `membership_rev` and publishes an invalidation; the bound above caps exposure if the message is lost. Engine error, missing entity or schema mismatch always yields deny.

### 5.5 Delegation: attenuable tokens for workers, services and agents

Biscuit is the candidate format. Any holder of the root public key can verify a token, a holder can attenuate it offline by appending signed blocks, and a block cannot be removed or replaced without breaking the signature ([biscuit-rust](https://github.com/eclipse-biscuit/biscuit-rust)).

```datalog
// Authority block, minted by keel-identity for a job
right("tenant:7f3a", "order", "read");
right("tenant:7f3a", "order", "update");
audience("keel-worker");

// Attenuation appended by the agent runtime before a tool call
check if time($t), $t <= 2026-11-29T21:00:00Z;
check if operation("read"), resource($r), $r.starts_with("order/2026/");
```

Rules: a token can only narrow authority; the verifier always intersects token rights with the live Cedar decision, so revoking a role revokes delegated work; tokens carry audience and expiry; revocation identifiers are checked against a revocation list; agent model output can never append a block, only the host runtime can.

&#91;embedded content: delegation flow · mint, attenuate, verify, intersect\]

### 5.6 Acceptance

- Golden decision suite passes with zero unexplained flips.
- Fuzzed requests: no allow without a matching `permit`, every satisfied `forbid` denies.
- Revocation test: a revoked role stops privileged actions immediately and cached reads within the configured bound.
- Delegation test: an attenuated token used outside its resource prefix, audience or expiry is denied; a token with a stripped block fails verification.

## 6. Tenant data plane

Tenant isolation in PostgreSQL rests on four mechanisms that must all hold: a non-owner runtime role without `BYPASSRLS`, a restrictive tenant policy on every table with `FORCE ROW LEVEL SECURITY`, transaction-local tenant context that fails closed when unset, and tenant-scoped keys and constraints. A catalog query proves the first two on every migration.

&#91;embedded content: tenant request path · scope, transaction, RLS, pool\]

### 6.1 Roles

```sql
CREATE ROLE eghil_owner    NOLOGIN;                        -- owns schemas and tables
CREATE ROLE eghil_migrator LOGIN IN ROLE eghil_owner;       -- migration job only
CREATE ROLE eghil_app      LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;
CREATE ROLE eghil_worker   LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;
GRANT USAGE ON SCHEMA app TO eghil_app, eghil_worker;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA app TO eghil_app, eghil_worker;
-- No role used by a serving or worker process owns a table or holds BYPASSRLS.
```

### 6.2 Fail-closed tenant context

```sql
CREATE FUNCTION keel.current_tenant() RETURNS uuid
LANGUAGE sql STABLE AS $$
  SELECT nullif(current_setting('keel.tenant_id', true), '')::uuid
$$;
-- Unset or reset setting -> NULL -> `tenant_id = NULL` is never true -> zero rows, writes rejected.
```

`TenantTx::begin` issues `SELECT set_config('keel.tenant_id', $1, true)` as the first statement of every transaction. The third argument makes it transaction-local, so `COMMIT` or `ROLLBACK` clears it before the connection returns to the pool. Session-level `SET` is forbidden by a fitness function (§16). After a transaction ends, the setting reads as an empty string rather than NULL, which is why `nullif` is required.

### 6.3 Table template

```sql
CREATE TABLE app.orders (
  tenant_id    uuid NOT NULL,
  order_id     uuid NOT NULL,
  customer_id  uuid NOT NULL,
  status       text NOT NULL,
  version      bigint NOT NULL DEFAULT 0,          -- optimistic concurrency
  PRIMARY KEY (tenant_id, order_id),
  FOREIGN KEY (tenant_id, customer_id)
    REFERENCES app.customers (tenant_id, customer_id)  -- no cross-tenant references
);
ALTER TABLE app.orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.orders FORCE  ROW LEVEL SECURITY;

-- Restrictive: ANDed with every other policy, so no future permissive policy can widen it
CREATE POLICY tenant_isolation ON app.orders AS RESTRICTIVE FOR ALL
  TO eghil_app, eghil_worker
  USING      (tenant_id = keel.current_tenant())
  WITH CHECK (tenant_id = keel.current_tenant());

-- At least one permissive policy is required for any row to be visible
CREATE POLICY app_access ON app.orders AS PERMISSIVE FOR ALL
  TO eghil_app, eghil_worker USING (true) WITH CHECK (true);
```

Every unique constraint and index leads with `tenant_id`. This keeps queries tenant-local and stops a unique-violation error from revealing that a value exists in another tenant.

### 6.4 Catalog proof (runs after every migration, must return zero rows)

```sql
SELECT c.relname
  FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'app' AND c.relkind IN ('r','p')
   AND (NOT c.relrowsecurity OR NOT c.relforcerowsecurity
        OR NOT EXISTS (SELECT 1 FROM pg_policy p
                        WHERE p.polrelid = c.oid
                          AND p.polname = 'tenant_isolation'
                          AND NOT p.polpermissive));
-- And: SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname IN ('eghil_app','eghil_worker') -> all false
```

### 6.5 Cross-tenant and administrative paths

Cross-tenant work (support access, platform reporting) runs in a separate process with its own role. Its restrictive policy checks membership in `keel.approved_tenants()`, a transaction-local array set only from an audited, time-bounded approval record. No path uses a superuser or `BYPASSRLS` role, including backups' verification queries and exports.

### 6.6 Beyond SQL

| Store | Isolation mechanism | Constructed only by |
| --- | --- | --- |
| Cache | Key prefix `t:{tenant_id}:` via `TenantKey` newtype | `TenantScope::cache_key()` |
| Object storage | Prefix per tenant plus provider policy conditions on that prefix | Storage adapter |
| Search and vectors | Mandatory tenant filter or per-tenant namespace injected by adapter | Search adapter, never caller |
| Events and jobs | Tenant in signed envelope; worker re-establishes `TenantScope` from it | `keel-tenancy` |
| Telemetry | Pseudonymous tenant id in traces and logs only, never in metric labels | Telemetry layer |

### 6.7 Crypto-shredding for deletion

Sensitive columns and objects use envelope encryption with a per-tenant data key wrapped by a KMS key. Tenant deletion destroys the wrapped data key, which renders that tenant's data unreadable in every backup copy. This makes deletion compatible with immutable backups; legal review must confirm it meets each jurisdiction's erasure obligations.

### 6.8 Mandatory tests (real PostgreSQL, runtime roles only)

1. **Pool leak:** transaction A sets tenant X and commits; transaction B on the same physical connection skips `set_config`; B sees zero rows and its insert fails.
2. **Cancellation leak:** cancel A mid-statement and mid-commit; repeat test 1.
3. **Upsert:** `INSERT … ON CONFLICT DO UPDATE` cannot update another tenant's row.
4. **Side channel:** inserting a duplicate key value that exists only in another tenant succeeds.
5. **Role audit:** the whole suite asserts `current_user` is `eghil_app` or `eghil_worker` with `rolbypassrls = false`.

MySQL has no row-level security, so it needs a separate isolation design (database-per-tenant or tenant-bound credentials) and its own suite. Until that passes, tenant-isolated features are declared PostgreSQL-only.

## 7. Durable execution

KELSON promises at-least-once delivery with idempotent effects, implemented with five tables: outbox, inbox, aggregate cursor, idempotency ledger and job queue, plus an external-call ledger for side effects outside the database. Every lease carries an epoch that the completing write must match.

&#91;embedded content: outbox to inbox · two dedupe points\]

### 7.1 Outbox and relay

```sql
CREATE TABLE app.outbox (
  tenant_id      uuid   NOT NULL,
  event_id       uuid   NOT NULL,                  -- UUIDv7
  aggregate_type text   NOT NULL,
  aggregate_id   uuid   NOT NULL,
  aggregate_seq  bigint NOT NULL,                  -- per-aggregate order
  event_type     text   NOT NULL,
  schema_version int    NOT NULL,
  payload        jsonb  NOT NULL,
  created_at     timestamptz NOT NULL DEFAULT now(),
  published_at   timestamptz,
  PRIMARY KEY (tenant_id, event_id),
  UNIQUE (tenant_id, aggregate_type, aggregate_id, aggregate_seq)
) PARTITION BY RANGE (created_at);
CREATE INDEX ON app.outbox (created_at) WHERE published_at IS NULL;
```

The business write and the outbox insert share one `TenantTx`. A relay process owns a set of partitions of `hash(aggregate_id) mod P`, each held by a fenced lease, so one aggregate is always published by one relay in sequence order. The relay uses a dedicated `eghil_relay` role whose policies grant `SELECT` and `UPDATE` on `app.outbox` only.

```sql
SELECT tenant_id, event_id, payload FROM app.outbox
 WHERE published_at IS NULL AND abs(hashtext(aggregate_id::text)) % $p = ANY($owned)
 ORDER BY aggregate_id, aggregate_seq
 LIMIT $batch FOR UPDATE SKIP LOCKED;
-- publish to broker, then:
UPDATE app.outbox SET published_at = now()
 WHERE (tenant_id, event_id) = ANY($ids)
   AND $lease_epoch = (SELECT epoch FROM control.fence WHERE scope = $partition_scope);
```

A crash between publish and update republishes the batch; consumers absorb it through the inbox.

### 7.2 Inbox and ordering

```sql
CREATE TABLE app.inbox (
  tenant_id   uuid NOT NULL, consumer text NOT NULL, event_id uuid NOT NULL,
  received_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, consumer, event_id)
) PARTITION BY RANGE (received_at);

CREATE TABLE app.aggregate_cursor (
  tenant_id uuid NOT NULL, consumer text NOT NULL, aggregate_id uuid NOT NULL,
  last_seq  bigint NOT NULL,
  PRIMARY KEY (tenant_id, consumer, aggregate_id)
);
```

In one transaction the consumer inserts into `inbox` with `ON CONFLICT DO NOTHING`. No row inserted means a duplicate: acknowledge and stop. Otherwise it compares `aggregate_seq` to `last_seq`: equal-or-lower is a duplicate, exactly `last_seq + 1` applies the effect and advances the cursor, higher parks the message for retry. The broker is acknowledged only after commit.

### 7.3 API idempotency ledger

```sql
CREATE TABLE app.idempotency (
  tenant_id uuid NOT NULL, principal_id uuid NOT NULL,
  operation text NOT NULL, idem_key text NOT NULL,
  request_digest  bytea NOT NULL,
  state text NOT NULL CHECK (state IN ('in_progress','completed','failed_permanent')),
  locked_until    timestamptz,
  response_status int, response_body bytea,
  expires_at      timestamptz NOT NULL,
  PRIMARY KEY (tenant_id, principal_id, operation, idem_key)
);
```

| Existing row | Same digest | Different digest |
| --- | --- | --- |
| None | Insert `in_progress`, execute | n/a |
| `in_progress`, lock live | Reject: retry later | Reject: key conflict |
| `in_progress`, lock expired | Take over with new lock, execute | Reject: key conflict |
| `completed` | Replay stored response | Reject: key conflict |
| `failed_permanent` | Replay stored error | Reject: key conflict |

The key is scoped to tenant, principal and operation, so one client cannot replay or probe another's key.

### 7.4 Job queue with fenced leases

```sql
-- Claim (dispatcher role, job table only)
UPDATE app.job j
   SET state = 'leased', lease_owner = $worker, lease_epoch = j.lease_epoch + 1,
       lease_until = now() + $ttl, attempts = j.attempts + 1
 WHERE (j.tenant_id, j.job_id) IN (
       SELECT tenant_id, job_id FROM app.job
        WHERE state = 'ready' AND run_after <= now()
        ORDER BY priority, run_after
        LIMIT $n FOR UPDATE SKIP LOCKED)
RETURNING j.tenant_id, j.job_id, j.lease_epoch, j.payload;

-- Complete: same TenantTx as the job's business writes
UPDATE app.job SET state = 'done'
 WHERE tenant_id = $t AND job_id = $id
   AND lease_epoch = $epoch AND lease_until > now();
-- 0 rows => lease lost => roll back the whole transaction, including business writes
```

A sweeper returns expired leases to `ready` with exponential backoff and jitter, and moves jobs past `max_attempts` to `dead` with the last error class. Permanent errors (validation, authorization, unsupported ABI) go to `dead` immediately. Each job re-establishes `TenantScope` and re-verifies its delegated token (§5.5) before touching business tables.

### 7.5 External side effects and ambiguous outcomes

```sql
CREATE TABLE app.external_call (
  tenant_id uuid NOT NULL, call_id uuid NOT NULL,
  provider text NOT NULL, provider_idem_key text NOT NULL,
  request_digest bytea NOT NULL,
  state text NOT NULL CHECK (state IN ('prepared','sent','confirmed','failed','unknown')),
  last_checked_at timestamptz,
  PRIMARY KEY (tenant_id, call_id),
  UNIQUE (provider, provider_idem_key)
);
```

1. Insert `prepared` in the same transaction as the business intent.
2. Send with the provider's idempotency key, derived from `call_id` and stable across retries.
3. Timeout or connection loss marks `unknown`. A reconciler queries the provider by key and resolves to `confirmed` or `failed`.
4. Providers with no lookup API route `unknown` to an operator queue. The call is never resent under a new key.

### 7.6 Retention and bloat

Inbox rows outlive the broker's maximum redelivery window plus the replay window. Idempotency rows outlive the longest documented client retry horizon. High-churn tables are time-partitioned and expired by dropping partitions, not by `DELETE`, which avoids vacuum debt on hot tables.

### 7.7 Invariants checked in simulation (§4) and on real PostgreSQL

- No committed outbox row is lost; every committed event is delivered at least once.
- No business effect is applied twice for one `event_id`, idempotency key or `call_id`.
- Per-aggregate effects apply in `aggregate_seq` order.
- A worker whose lease epoch is stale commits nothing.

## 8. Overload control

The runtime admits work through a fixed pipeline of limits, so overload is converted into fast, attributable rejections before it becomes queueing, memory growth or a retry storm. The design target is to prevent metastable failure: a state where retries and timeouts keep a system overloaded after the original trigger has gone.

### 8.1 Admission pipeline (order matters)

```rust
ServiceBuilder::new()
    // Stage A: protects the process before any identity is known
    .layer(IngressLimits::new(limits))              // bytes, headers, JSON depth, decompression ratio
    .layer(DeadlineLayer::from_header(max_budget))  // establish remaining budget first
    .layer(PriorityClassifier::new(routes))         // P0..P3 from route metadata, not client input
    .layer(SourceRateLimit::new(per_source))        // per source only: a tenant id is just a claim here
    .layer(AdaptiveConcurrency::gradient(cfg))      // global limit tracks latency
    // Identity
    .layer(Authenticate::new(issuers))              // VerifiedPrincipal
    .layer(ResolveTenantScope::new(tenancy))        // TenantScope from verified membership
    // Stage B: protects tenants from each other, keyed on the verified tenant
    .layer(TenantRateLimit::token_bucket(quotas))   // per-tenant rate
    .layer(TenantConcurrency::cap(share))           // per-tenant in-flight cap
    .layer(DeadlineAwareQueue::codel(target, iv))   // fair queue, shed by sojourn time
    .layer(Authorize::new(authorizer))              // Grant exists before any handler runs
    .service(router);
```

Per-tenant limits sit after authentication because a tenant id before verification is only a claim, and keying a limit on it would let an anonymous caller spend another tenant's quota. RFC-0102 (EXE-DSP-010, EXE-ADM-013) is normative for this order.

Each layer rejects with a typed reason (`rate`, `tenant_concurrency`, `global_limit`, `queue_sojourn`, `deadline_infeasible`) that maps to a bounded metric label and to a response telling the caller whether to retry.

&#91;embedded content: admission pipeline · seven checks with typed rejections\]

### 8.2 Mechanisms

| Mechanism | Rule | Why |
| --- | --- | --- |
| Priority classes | P0 health and control, P1 interactive writes, P2 interactive reads, P3 background. Shed P3, then P2, then P1. P0 has its own small reserved budget | Keeps the system operable while saturated |
| Per-tenant fairness | Deficit round robin across tenants inside each class; any tenant capped at a configured share of global concurrency unless capacity is idle | Noisy neighbour cannot starve others; capacity is not wasted |
| Adaptive global limit | Gradient-style: limit grows while latency stays near the observed minimum, shrinks as it rises; AIMD as fallback | A static limit is wrong after every hardware or code change |
| Queue discipline | Drop when queue sojourn exceeds a target for an interval (CoDel); serve newest first when overloaded | Old requests are likely already abandoned by the caller |
| Deadline feasibility | Reject at admission when remaining budget is below the route's estimated service time | Do not start work that cannot finish |
| Deadline propagation | Pass *remaining* budget, not an absolute timestamp; subtract elapsed time and a safety margin at each hop | Hosts' clocks differ |
| Retry budget | Retries ≤ a fixed fraction of requests per client over a sliding window; one retry owner per hop | Caps amplification to a constant factor |
| Overload signal | An overloaded server answers "do not retry"; intermediate layers propagate it instead of retrying | Stops retries multiplying across layers |
| Bulkheads | Separate DB pools per priority class; pool acquire timeout below request deadline | Background work cannot exhaust interactive connections |
| Circuit breakers | Per dependency; half-open admits a bounded number of probes | Fail fast while a dependency recovers |
| Brownout | Optional features (enrichment, recommendations) switch off by feature flag under pressure | Preserves core path goodput |

All limit values are configuration with safe defaults and per-deployment calibration from load tests (§12). None is hard-coded.

### 8.3 Overload qualification tests

1. **Metastability:** inject a 10× latency increase on the database for 60 s, then remove it. Pass when goodput returns to baseline within a target recovery time, total retries stay inside the budget, and memory returns to its pre-test band.
2. **Noisy neighbour:** one tenant sends 20× its quota. Pass when other tenants' p99 latency stays within an agreed tolerance of baseline and all excess is rejected with `rate` or `tenant_concurrency`.
3. **Thundering herd:** all clients reconnect at once after a node restart. Pass when admission sheds to the limit without process restart or OOM.
4. **Priority inversion:** saturate P3 background work. Pass when P1 latency is unaffected and P0 health checks never fail.
5. **Deadline honesty:** with a 50 ms remaining budget, no downstream call is issued with a longer timeout.

Targets for recovery time and tolerances are set per service profile from baseline measurement, then frozen into the profile.

## 9. WASM extension runtime

Use a fresh instance per call from a pre-allocated pool, with import resolution done once at admission. This keeps V8's isolation property (no state shared between calls) while removing the instantiation cost that V8 §3.2.10 flagged, and turns an ungranted capability into an admission failure instead of a runtime check.

&#91;embedded content: WASM runtime · admission once, instantiate per call\]

### 9.1 Engine configuration

| Setting | Choice | Rationale |
| --- | --- | --- |
| Instance allocation | Pooling allocator with fixed maxima for instances, memories, tables and stacks | Pre-allocated slots avoid per-instantiation `mmap` and its process-wide lock ([Wasmtime](https://docs.wasmtime.dev/api/wasmtime/struct.PoolingAllocationConfig.html)) |
| Memory initialisation | Copy-on-write heap images | Initial data is copied only when a guest writes it ([Wasmtime](https://docs.wasmtime.dev/examples-fast-instantiation.html)) |
| Import resolution | `InstancePre` built once per (artifact digest, grant set) | Type-checking and import lookup leave the request path |
| Compiled code cache | Key = artifact digest + runtime version + engine config hash + target | Never key by module name or semantic version |
| CPU bound | Fuel (deterministic budget) and epoch interruption (wall clock), both set | They bound different things; neither substitutes for the other |
| Memory bound | Store limits for memory and table growth, plus process or container limit | Store limits do not cover embedder allocations |
| Platform | Linux first for high-density D2 | The pooling allocator reserves about 4 GiB of virtual memory per linear-memory slot by default and is less tuned on Windows |

The pooling allocator's maxima are fixed at engine creation, so pool sizing is a capacity-planning input (§12), and pool exhaustion is a typed `global_limit` rejection, not an error.

### 9.2 Contract: a versioned WIT world

```wit
package keel:extension@2.0.0;

interface types {
  resource tenant-handle;                    // opaque; host keeps the authority
  record op-ctx { op-id: string, tenant: borrow<tenant-handle>, deadline-ms: u32 }
  variant host-error { denied, not-found, timeout, quota, internal }
}
interface kv   { use types.{host-error};
  get: func(key: string) -> result<option<list<u8>>, host-error>;
  put: func(key: string, value: list<u8>) -> result<_, host-error>; }
interface http { use types.{host-error};
  fetch: func(req: outbound-request) -> result<response, host-error>; }  // allowlisted egress only

world handler {
  import kv;
  import http;
  import log;
  export handle: func(ctx: types.op-ctx, input: list<u8>) -> result<list<u8>, string>;
}
```

The linker for a module contains only the interfaces its grant set allows. A module that imports `http` without an `http` grant fails at `InstancePre` creation during admission, so it never reaches a serving generation. Every host function still re-checks tenant, grant revision and deadline per call, because grants can be revoked while a generation is active.

### 9.3 Trust tiers

| Tier | Example | Placement |
| --- | --- | --- |
| First-party signed | KELSON or customer platform-team modules | In-process pool, shared engine |
| Third-party signed, vetted | Marketplace or partner modules | In-process pool, separate engine and stricter budgets |
| Untrusted or mutually distrusting tenants | Tenant-authored code | Out-of-process worker per trust domain, OS sandbox (seccomp or equivalent), no shared address space |

WASM bounds checks and guard pages contain memory access, but co-locating mutually distrusting tenants in one address space leaves speculative side-channel risk. The out-of-process tier exists for that case; ADR-WASM-02 decides the default.

### 9.4 ABI policy

- **ABI v1** (core module, WASI Preview 1) is frozen: bug fixes only, deprecation date set by ADR.
- **ABI v2** (Component Model, `keel:extension@2.x`) is the target, experimental until the producer and runtime compatibility matrix passes.
- Newer WASI async features stay opt-in profiles until the exact toolchain and runtime pair is qualified.
- A host refuses an artifact whose world version is outside its declared compatible range; there is no fallback between ABIs.

### 9.5 Qualification

- **Hostile-module suite:** infinite loop (fuel and epoch both trip), memory growth to limit, table growth, deep recursion, oversized output, host-call flood, re-entrant host call, undeclared import, malformed component metadata, revoked grant mid-call, tenant handle reuse after call end.
- **Isolation:** a module writes a marker in call N; call N+1 for another tenant cannot observe it.
- **Density and latency:** report p50/p99 instantiate-plus-call for a no-op handler, maximum concurrent instances per node, and RSS per instance, on the reference hardware profile.

## 10. Software supply chain

Target SLSA Build Level 3 for every published artifact, prove it with bit-for-bit rebuilds on two independent builders, and distribute through a TUF repository whose targets carry Sigstore signatures and attestations. Claim a level only after an assessment of the actual builder; a provenance file alone is not a level.

&#91;embedded content: supply chain · source to three verifiers\]

### 10.1 Build platform requirements (Build L3)

- Ephemeral, isolated runners; no state shared between builds; no network after dependency fetch.
- Provenance generated by the platform, not by user-defined build steps, and signed with credentials those steps cannot read.
- Release workflow files protected by branch rules and two-person review; changes to them are themselves release events.
- `build.rs` scripts and proc-macros are inventoried as build-time code execution and reviewed with the same bar as runtime code.

### 10.2 Reproducibility controls for Rust

| Variable | Control |
| --- | --- |
| Toolchain | `rust-toolchain.toml` pins exact version, components and targets |
| Dependencies | `cargo build --locked`; vendored sources or a checksummed mirror |
| Absolute paths in binaries | `trim-paths` if stable on the pinned toolchain, otherwise `--remap-path-prefix` in `RUSTFLAGS` |
| Timestamps | `SOURCE_DATE_EPOCH` from the commit; archives with sorted entries, fixed mtime, uid and gid |
| Environment leakage | Fixed locale and timezone; allow-listed environment variables only |
| Verification | Build on two independent builders; digests must match; mismatch blocks release and runs `diffoscope` |

### 10.3 Dependency governance

- **`cargo-deny`:** licence allow-list, banned crates, duplicate-version budget, RustSec advisories, allowed registries and git sources.
- **`cargo-vet`:** every new crate or version needs an audit record or an imported audit from a trusted organisation; unaudited deltas fail CI.
- **`cargo-auditable`:** embed the resolved dependency list in each binary so deployed artifacts can be scanned after new advisories appear.
- **Canonical SBOM:** one format per release profile (CycloneDX recommended for tooling breadth; ADR-SC-01 decides), generated from the exact build's resolved graph.

### 10.4 Distribution and trust

| Layer | Mechanism | Key custody |
| --- | --- | --- |
| Repository metadata | TUF roles: root, targets, snapshot, timestamp | Root offline, threshold signing (for example 2 of 3 on HSMs); timestamp online with short expiry |
| Artifact signature | Sigstore keyless signing by the release workflow identity | No long-lived key; identity pinned in policy |
| Attestations | SLSA provenance, SBOM, vulnerability summary, test evidence digest (§17) | Attached to the artifact digest as referrers |
| Storage | OCI registry, fetched by digest only | Mirrors must preserve referrers or fail verification |

Verification policy, evaluated by the CLI installer, the control plane at admission and the serving node before staging:

```yaml
policy: kelson-release
subject: oci://<registry>/kelson/runtime@sha256:<digest>
require:
  signature:
    issuer:  https://token.actions.githubusercontent.com      # or the chosen CI's OIDC issuer
    subject: https://github.com/<org>/kelson/.github/workflows/release.yml@refs/tags/v*
  provenance:
    predicateType: https://slsa.dev/provenance/v1
    builder.id:    <approved builder id>
    source:        git+https://github.com/<org>/kelson@refs/tags/v*
  sbom:          { format: cyclonedx }
  vulnerability: { max_unwaived: high, waivers: approved-exceptions.yaml }
  tuf:           { repository: <url>, min_root_version: <n> }
```

A valid signature from any other identity is a denial. Placeholders in angle brackets are filled by ADR-SC-02.

### 10.5 Qualification

Each must be rejected before execution: one byte changed in the artifact; correct signature from a different workflow; missing or mismatched provenance; SBOM absent; revoked signer; TUF metadata rolled back to an older version; stale timestamp (freeze attack); mirror that dropped referrers; mixed snapshot (targets from one version, snapshot from another).

## 11. Cryptography, keys and post-quantum readiness

Every key has one purpose, one custodian and a tested rotation path; every signed structure names its algorithm from an allow-list; and TLS adopts hybrid post-quantum key exchange now, because recorded traffic can be decrypted later. Post-quantum signatures wait for production-grade library support.

### 11.1 Key hierarchy

| Key | Purpose | Algorithm now | Custody | Rotation | Post-quantum path |
| --- | --- | --- | --- | --- | --- |
| TUF root | Trust anchor for distribution | Ed25519 or ECDSA P-256 (HSM support decides) | Offline HSMs, threshold | Scheduled and on compromise | Hybrid with ML-DSA once tooling supports it |
| Release signature | Artifact signing | Sigstore keyless, ephemeral certificate | None long-lived | Per build | Follows Sigstore |
| Token issuer | Principal assertions, Biscuit roots | Ed25519 | KMS, never in serving hosts | Overlapping key sets with `kid` | ML-DSA when stable in the chosen libraries |
| Workload identity | mTLS between processes | ECDSA P-256 short-lived X.509 | Workload API, rotated automatically | Hours | Certificate signatures follow PKI ecosystem |
| Tenant data keys | Envelope encryption, crypto-shredding (§6.7) | AES-256-GCM | Wrapped by KMS key | On schedule and on suspected exposure | Symmetric; AES-256 retains margin |
| Audit chain | Tamper evidence | SHA-256 hash chain, signed checkpoints | Audit service key in KMS | Per checkpoint epoch | ML-DSA checkpoints when stable |
| Database credentials | Runtime roles (§6.1) | Short-lived dynamic credentials (candidate) | Secret provider | Minutes to hours | n/a |

### 11.2 TLS post-quantum key exchange

rustls offers the hybrid `X25519MLKEM768` group with the aws-lc-rs provider; the `prefer-post-quantum` feature makes it the highest-priority group ([rustls docs](https://docs.rs/crate/rustls/latest/source/src/manual/defaults.rs)). ML-KEM-768 is standardized in FIPS 203, and the hybrid hedges against a flaw in either half.

- Enable it for internal mTLS first, where both peers are KELSON-controlled.
- For public ingress, keep classical X25519 in the offered list and monitor handshake failures, because the larger key share can break intolerant middleboxes.
- Pure ML-KEM stays off by default; ML-DSA signatures remain experimental in the rustls ecosystem and are not used for production trust anchors yet.

### 11.3 Algorithm agility rules

- Every signed or encrypted structure carries an algorithm identifier; verifiers accept only the policy's allow-list, never whatever a header claims.
- Key identifiers are content-derived and travel with signatures, so overlap windows during rotation need no guesswork.
- A FIPS build profile using the aws-lc FIPS module is available for regulated deployments; ADR-CRYPTO-02 confirms the validation certificate's scope before any FIPS claim.

### 11.4 Implementation rules

- No custom cryptography. Use reviewed crates only: `rustls`, `aws-lc-rs`, `ring` where already present, `ed25519-dalek`, `subtle` for constant-time comparison, `zeroize` for secrets.
- AES-GCM with random 96-bit nonces is limited per key well below the birthday bound; rotate data keys on a message-count threshold, or use AES-GCM-SIV where nonce reuse is plausible.
- Secrets never implement `Debug`, `Display` or `Serialize`; they are zeroized on drop.
- Randomness comes from the OS CSPRNG through the Kernel `Rng` port, which simulation replaces (§4).

### 11.5 Drills

Run each at least once per release train in staging and record evidence: issuer-key rotation with live sessions; issuer-key compromise (revoke, rotate, force re-authentication); TUF timestamp-key rotation; TUF root rotation with a threshold ceremony; restoring a tenant's data after KMS-key rotation; and confirming that a shredded tenant's backup is unreadable.

## 12. Performance engineering and benchmark methodology

Performance claims come from open-loop load generation with full latency histograms, gated in CI by deterministic instruction counts and by statistically tested wall-clock runs on isolated hardware. Optimisations such as PGO, alternative allocators or LTO are adopted only when this pipeline shows a gain on representative workloads.

### 12.1 Measurement rules

- **Open loop, not closed loop.** Closed-loop generators wait for a response before sending the next request, so a stall suppresses the very samples that would expose it (coordinated omission). Use constant-arrival-rate generation and record every latency into an HDR histogram.
- **Curves, not points.** Report latency percentiles across a sweep of offered load and identify the knee. The headline number is the maximum throughput at which the profile's latency SLO still holds.
- **Tail percentiles need sample counts.** p99.9 requires well over a thousand samples per interval to mean anything; report sample counts beside every percentile.
- **Warm and cold reported separately**, including first request after a generation swap (§3) and first WASM call after admission (§9).
- **Every result is an evidence record (§17):** source digest, toolchain, features, hardware profile, kernel, allocator, data set size, arrival rate, duration, raw histogram.

### 12.2 Three CI lanes

| Lane | Measures | Environment | Gate |
| --- | --- | --- | --- |
| Instruction counts | Instructions, cache accesses for hot-path micro-benchmarks | Callgrind-based harness (for example `iai-callgrind`) on any runner | Change above a small per-benchmark threshold fails; deterministic, so no noise allowance |
| Wall-clock micro | `criterion` benchmarks | Dedicated isolated runner, CPU frequency pinned, no co-tenants | Bootstrap confidence interval or Mann-Whitney U across repeated runs; fail only on a significant regression above threshold |
| Macro load | End-to-end profiles from V8 §36 and V3 §3.5.4 | Reference hardware with real PostgreSQL | Nightly; regressions open an incident-style ticket with flame graphs attached |

### 12.3 Capacity arithmetic

Size every pool and limit with Little's law, then add headroom for failover and bursts:

```latex
L = \lambda \cdot W \qquad N_{\text{db pool}} \approx \lambda_{\text{db}} \cdot W_{\text{db}} \cdot (1 + h)
```

Here λ is arrival rate, W is time in system, and h is headroom. Example: 2,000 queries per second at 4 ms each with 50% headroom needs about 12 connections per node; the pool must also fit within the database's connection limit summed across all nodes and roles.

### 12.4 Build and runtime levers (adopt only with evidence)

| Lever | Expected effect | Caveat |
| --- | --- | --- |
| Profile-guided optimisation and post-link layout | Better branch and code layout on hot paths | Needs representative profiles; profiles become versioned build inputs, which affects reproducibility (§10) |
| `lto = "fat"`, `codegen-units = 1` | Cross-crate inlining | Longer builds; measure gain per profile |
| Alternative global allocator | Lower contention and fragmentation under many threads | Behaviour varies by workload; compare RSS and tail latency, not only throughput |
| `panic = "abort"` | Smaller binary, no unwinding cost | Rejected for serving hosts: request-level panic isolation needs unwinding |
| Zero-copy bodies (`Bytes`), borrowed deserialization | Fewer allocations per request | Lifetimes leak into APIs; keep at the transport edge |
| Runtime tuning (worker threads, blocking pool size) | Predictable latency under mixed load | Must be set from measurement per hardware profile |

### 12.5 Production profiling

Run low-overhead sampling profiling continuously in production, exposed only to authenticated operators. Attach a flame graph to every performance regression ticket, and compare it with the same profile from the last good release.

## 13. Observability and SLO alerting

Page only on fast error-budget burn measured over two windows at once, ticket on slow burn, and never page on causes. Latency SLOs are expressed as the fraction of requests under a threshold, so they burn budget exactly like errors do.

### 13.1 SLO definition (per service profile, versioned with the service)

```yaml
slo: orders-api-interactive
sli:
  good:  'http_server_request_duration_seconds_bucket{route_class="P1",le="0.3",outcome!="server_error"}'
  total: 'http_server_request_duration_seconds_count{route_class="P1"}'
objective: 0.999          # set from baseline and product need, not copied from this example
window: 30d
exclusions: [ planned_maintenance_with_notice ]
owner: orders-team
error_budget_policy: policies/error-budget.md
```

Rejections from admission control (§8) count as bad events unless the client exceeded its own quota; otherwise shedding would hide an outage.

### 13.2 Burn-rate alerts

Burn rate is the observed bad-event ratio divided by the budget (1 − objective). For a 30-day window, the SRE Workbook's multiwindow configuration is the starting point ([Workbook](https://sre.google/workbook/alerting-on-slos/)):

| Severity | Long window | Short window | Burn rate | Budget spent when it fires |
| --- | --- | --- | --- | --- |
| Page | 1 h | 5 min | 14.4 | 2% |
| Page | 6 h | 30 min | 6 | 5% |
| Ticket | 3 d | 6 h | 1 | 10% |

Both windows must exceed the threshold: the long window proves significance, the short window proves it is still happening, so alerts also reset quickly after recovery.

```promql
(
  slo:bad_ratio:rate1h{slo="orders-api-interactive"}  > (14.4 * 0.001)
 and
  slo:bad_ratio:rate5m{slo="orders-api-interactive"}  > (14.4 * 0.001)
)
```

Low-traffic services get synthetic probes or longer windows; a burn-rate alert on a handful of requests per hour pages on noise.

### 13.3 Error-budget policy

- Budget exhausted over the window: non-urgent feature releases to that service stop; the next sprint's top priority is the reliability cause.
- Exceptions require a named approver and expire.
- Budget consumption is reviewed in the release readiness review (§17).

### 13.4 Telemetry pipeline

| Concern | Mechanism |
| --- | --- |
| Instrumentation | OpenTelemetry API in L1; exporters are adapters |
| Trace sampling | Tail-based at the collector: keep every error and every trace above the latency threshold, sample the rest |
| Metric to trace linkage | Exemplars on latency histograms carry trace ids |
| Cardinality | Metric names and label sets live in a registry; a fitness function (§16) fails any new label not in it or any label sourced from user input |
| Redaction | Attribute allow-list at the SDK; secrets and raw identifiers rejected before export |
| Back-pressure | Bounded export queues; telemetry is dropped, never allowed to block a request |

### 13.5 KELSON-specific golden signals

Beyond rate, errors and duration per route class and utilisation and saturation per resource, every node exports: current and draining generations, activation stage durations, admission rejections by reason, lease losses, outbox relay lag, inbox parked messages, dead-letter counts, WASM pool occupancy and traps, and authorization deny rate by policy revision. Each has an owner and either a dashboard panel or a ticket-level alert; none pages directly.

### 13.6 Security audit is a separate stream

Audit records go to an append-only, hash-chained log with signed checkpoints (§11), separate retention and separate read access. For privileged actions, the audit append is part of the precondition: if it cannot be made durable, the action fails closed. Diagnostic telemetry may drop data under pressure; audit may not.

## 14. Cells, shuffle sharding and disaster recovery

For multi-tenant production, deploy KELSON as a set of identical, independent cells, each a complete modular-monolith stack serving a subset of tenants. A bad deploy, poison tenant or database failure then affects one cell, not the platform. The single-node and replicated-monolith profiles from V8 §22.4 remain valid; a cell is a replicated monolith plus its own data stores.

### 14.1 Cell contract

- **Contents:** serving nodes, workers, outbox relay, PostgreSQL primary and replicas, cache, object-storage prefix range. Nothing in a cell calls another cell on the request path.
- **Size cap:** maximum tenants and maximum load per cell, set from capacity tests (§12). When a cell reaches the cap, a new cell is created; cells are never grown past it.
- **Routing:** a thin global router reads a placement directory (`tenant_id → cell_id, placement_epoch`). It holds no business logic and no tenant data.
- **Deployment:** releases move through cells in waves (§15), starting with an internal-tenants cell.

### 14.2 Static stability

The data plane keeps serving correctly when the control plane, the placement directory or the release repository is unavailable:

| Dependency down | Data-plane behaviour |
| --- | --- |
| Control plane | Nodes keep their last verified generation; no activations; alerts fire |
| Placement directory | Router serves from its last-known map; new tenants cannot be placed |
| Policy distribution | Cached decisions within the §5.4 staleness bounds; privileged actions denied once freshness is unknown |
| Release repository | No new artifacts; running generations unaffected |

Configuration is propagated as full snapshots on a fixed schedule (constant work) rather than as deltas on change, so propagation load does not spike during an incident.

### 14.3 Shuffle sharding for shared pools

Where a component is shared across tenants inside a cell (out-of-process WASM workers, egress proxies), assign each tenant a random subset of k workers out of n. With n = 8 and k = 2 there are 28 distinct pairs, so a tenant that poisons its own pair fully overlaps with only about 1 in 28 other tenants; the rest keep at least one healthy worker. Choose n and k per component from the failure mode being contained.

```latex
\text{distinct shards} = \binom{n}{k} \qquad \binom{8}{2} = 28
```

### 14.4 Tenant migration between cells

1. Copy the tenant's rows from source to target cell (snapshot plus change stream).
2. Catch up until replication lag is below a threshold.
3. Raise the tenant's `placement_epoch`; the source cell's `TenantTx` rejects writes carrying the old epoch.
4. Drain the remaining changes, verify row counts and checksums per table.
5. Flip the directory entry; the router follows. The source answers stragglers with a redirect.
6. Keep the source copy read-only for a rollback window, then delete with crypto-shredding (§6.7).

The write pause is limited to steps 3–5 and is measured per migration.

### 14.5 Disaster recovery

- **Backups:** continuous WAL archiving plus periodic base backups per cell, encrypted, copied to a separate account or region with immutability.
- **Region failure:** promote the cross-region replica; fence the old primary by revoking its runtime credentials and advancing the cell's fence epoch before routing writes to the new primary; failback is a separate planned operation.
- **Restore drill:** each cell, on a fixed cadence, restores into an isolated environment and runs the §6.8 isolation suite, table checksums and an end-to-end journey. A backup counts only after this drill passes.
- **Objectives:** RPO and RTO are set per data class and recorded in the service profile; the drill measures them and the result is evidence (§17).

The topology at a glance:

&#91;embedded content: cell topology · router, directory, cells, control plane\]

Cell 0 carries internal tenants and receives every release first (§15.1). Dashed links carry desired state only; cells keep serving when they break.

## 15. Progressive delivery and automated canary analysis

Every change, from a D0 flag to a D3 host binary, moves through the same waves, and promotion between waves is decided by a statistical comparison against a fresh baseline, not by a person reading dashboards. A failed comparison triggers rollback through the §3 protocol without waiting for approval.

&#91;embedded content: rollout waves · analysis gate and outcomes\]

### 15.1 Waves

| Wave | Scope | Minimum bake | Promotion gate |
| --- | --- | --- | --- |
| 0 | Internal-tenants cell | Until required sample count is reached | Canary analysis pass, no SLO alert |
| 1 | Canary slice of one customer cell (one node or a small traffic share) | Sample count, and one daily peak for high-risk changes | Canary analysis pass |
| 2 | One full customer cell | Sample count | No fast-burn alert, analysis pass |
| 3 | A tenth of cells | Sample count | Same |
| 4 | Half of cells | Sample count | Same |
| 5 | All cells | n/a | Post-release review |

Bake time is defined by the number of requests needed for the analysis to have adequate statistical power at that cell's traffic, so quiet cells bake longer in wall-clock time. Risk class (§17.2) can add waves, never remove them.

### 15.2 Canary analysis

- **Baseline:** a fresh deployment of the *current* version on the same number of nodes, started with the canary, so cache warmth and uptime do not bias the comparison.
- **Metrics:** bad-event ratio, latency histogram, CPU, memory, plus KELSON signals: authorization deny rate, admission rejections, WASM traps, lease losses, outbox lag.
- **Test:** per metric, a non-parametric comparison (Mann-Whitney U) with a declared direction of harm and a minimum effect size. Each metric yields pass, marginal or fail; any critical metric failing fails the wave.
- **Action:** fail triggers automatic rollback (a new activation to the prior generation); marginal pauses for a human decision with a time limit, after which it rolls back.

### 15.3 Guardrails across waves

- A fast-burn page in any cell running the new version pauses the whole rollout.
- An exhausted error budget (§13.3) blocks starting new rollouts to that service.
- Rollouts start only when the owning team's on-call is staffed; a change freeze calendar is enforced by the control plane, with named-approver overrides.

### 15.4 Deploy is not release

New behaviour ships dark behind a D0 feature flag and is enabled per tenant cohort, reusing the same waves. Every flag has an owner and an expiry date; a fitness function (§16) fails the build when an expired flag is still referenced.

### 15.5 Rollback by change class

| Change | Rollback path | Expected time |
| --- | --- | --- |
| D0 config, flags, routes | New activation to previous snapshot | Seconds, no restart |
| D1 policies, workflows | New activation; in-flight workflows stay pinned to their definition version | Seconds |
| D2 WASM module | New activation to previous module digest | Seconds, no host rebuild |
| D3 host binary | Redeploy previous signed artifact through the same waves, faster bakes | Minutes |
| Schema expand | Old code tolerates new schema, so no database rollback needed | n/a |
| Schema contract or destructive data change | Forward fix only, declared before rollout; requires backup and restore evidence | n/a |

A change whose rollback path is "forward fix only" is labelled as such in its release record before wave 0 starts.

## 16. Architecture fitness functions in CI

Every architectural rule in V8 and V9 becomes an automated check backed by compiler output (Cargo metadata, rustdoc JSON, Clippy) or the live database catalog, with a known-bad fixture proving the check can fail. These checks reuse the existing authorities (`deps-policy.toml`, `keel-analyzer`, `api-registry.toml`) instead of creating new ones.

&#91;embedded content: CI gate stages · PR to release\]

### 16.1 Rule catalogue

| # | Rule | Source of truth | Check | Stage |
| --- | --- | --- | --- | --- |
| F1 | Dependency direction and allowlist | `deps-policy.toml` + `keel-analyzer` class matrix | `keel-analyzer` over `cargo metadata --locked` (the pre-Cargo script stays as a fast pre-flight) | PR |
| F2 | Kernel dependency closure | Kernel allowlist file | Diff of `cargo tree -e normal -p kernel` against the allowlist | PR |
| F3 | Public API matches registry | `platform/keel-contracts/api-registry.toml` | rustdoc JSON public surface (for example `cargo-public-api`) diffed against the registry | PR |
| F4 | SemVer compatibility of stable APIs | Last released version | `cargo-semver-checks` | PR to release branches |
| F5 | Authority types are unforgeable (§2.5) | Listed authority types | rustdoc JSON: no `Deserialize`, `Default` or public constructor; `trybuild` compile-fail suite | PR |
| F6 | Repository mutations require a `Grant` | Port traits in application and platform crates | rustdoc JSON signature scan | PR |
| F7 | No ambient time, entropy or session SQL | `clippy.toml` | `disallowed_methods` and `disallowed_types` (below) | PR |
| F8 | `unsafe` only where inventoried | Unsafe inventory | `#![forbid(unsafe_code)]` in every crate not on the inventory | PR |
| F9 | RLS on every tenant table (§6.4) | PostgreSQL catalog | Catalog query after migrations; must return zero rows | PR with migrations |
| F10 | Safe migrations | Migration files | PostgreSQL migration linter (for example `squawk`): `lock_timeout` set, indexes `CONCURRENTLY`, destructive DDL needs an approval marker | PR with migrations |
| F11 | Metric labels registered (§13.4) | Metric registry | Scan instrument definitions; reject unregistered labels | PR |
| F12 | No expired feature flags (§15.4) | Flag registry | Reference scan against expiry dates | Nightly and release |
| F13 | Protocol code changes carry spec changes (§4.3) | Path rules | Changed-path check, waiver file reviewed | PR |
| F14 | Dependency audit | `deny.toml`, `supply-chain/` | `cargo-deny`, `cargo-vet` | PR |
| F15 | Generated apps build outside the workspace | Templates | `kelson new` per profile into a temp dir, `cargo build --locked` without path dependencies | PR touching facade or templates |
| F16 | Documentation code compiles | Docs and rustdoc | Doctests and docs example crate | PR |

### 16.2 Example: Clippy configuration for F7

```toml
# clippy.toml (workspace)
disallowed-methods = [
  { path = "std::time::Instant::now",       reason = "use kernel Clock port" },
  { path = "std::time::SystemTime::now",    reason = "use kernel Clock port" },
  { path = "rand::thread_rng",              reason = "use kernel Rng port" },
  { path = "tokio::task::spawn_blocking",   reason = "use runtime BlockingPool with budget" },
]
disallowed-types = [
  { path = "std::collections::HashMap",     reason = "use DeterministicMap in simulated crates" },
]
```

The clock and RNG adapter crates are the only places allowed `#[allow(clippy::disallowed_methods)]`, and F1 confirms no other crate depends on them directly.

### 16.3 Rules for the rules

- Each check has an owner, a fixture that must fail, and a fixture that must pass; the fixtures run in CI so a silently broken check is itself a failure.
- Waivers live in one file per rule, each with owner, reason, scope and expiry; expired waivers fail the build.
- A check that has run in warning mode for one release train either becomes blocking or is deleted.

## 17. Production readiness review and evidence schema

A release is ready when every claim its risk class requires has a current, signed evidence record in `PASS` or unexpired `RISK_ACCEPTED_WITH_EXPIRY`. Readiness is computed from records, never from a weighted score or a narrative, and evidence goes stale automatically when its inputs change.

### 17.1 Evidence record

Each record is attached to the artifact as a signed attestation (§10.4).

```json
{
  "schema": "urn:kelson:evidence:v1",
  "evidence_id": "01JDX…",
  "claim": "V9-A3",                       "status": "PASS",
  "subject": {
    "source_commit": "<sha>",              "artifact_digest": "sha256:<…>",
    "toolchain": "rustc <exact version>",  "target": "x86_64-unknown-linux-gnu",
    "features": ["enterprise","postgres"], "config_digest": "sha256:<…>"
  },
  "inputs_closure_digest": "sha256:<digest of every file and dependency the claim depends on>",
  "environment": { "hardware_profile": "ref-m1", "os": "<kernel>", "postgres": "<version>" },
  "procedure": { "command": "cargo xtask sim --scenario activation --seeds 500",
                 "harness_version": "<digest>", "seed_range": [1, 500] },
  "results": { "summary": "0 invariant violations, 0 non-deterministic seeds",
               "artifacts": [{"name":"trace-index.json","digest":"sha256:<…>"}] },
  "limitations": ["Simulated database; real-PostgreSQL run is V9-A3-pg"],
  "produced_by": "<builder identity>",
  "started_at": "…", "ended_at": "…"
}
```

Status uses the V8 vocabulary; staleness is a flag CI derives, not a stored status. When CI computes a different `inputs_closure_digest` for the same claim, the record becomes `STALE` and stops counting.

### 17.2 Change risk classes

| Class | Examples | Required beyond the standard PR checks |
| --- | --- | --- |
| R0 | Documentation, comments | Doctests (F16) |
| R1 | Additive, non-sensitive code | Fitness functions, unit and contract tests |
| R2 | Behaviour change on a hot or user-visible path | R1 plus instruction-count and macro performance lanes, canary analysis |
| R3 | Security, tenancy, data model, protocol, cryptography, release pipeline | R2 plus model check or simulation (§4), real-PostgreSQL isolation suite, threat-model update, second reviewer from the owning security or data group, extra canary wave |

The class is declared in the PR and verified by changed-path rules; a mismatch fails the PR.

### 17.3 Production readiness review (per service profile entering GA)

- [ ] Accountable owner, reviewer and staffed on-call rotation recorded in the package register
- [ ] SLOs defined and burn-rate alerts live (§13); error-budget policy accepted by the owning team
- [ ] Capacity test at target load plus failover headroom, with pool and limit sizes derived (§12.3)
- [ ] Overload suite passed (§8.3)
- [ ] Each dependency classified (readiness-required, operation-required, optional) with tested behaviour when it is down (§14.2)
- [ ] Threat model current; R3 security evidence present
- [ ] Data classification, retention and deletion path documented and tested
- [ ] Restore drill passed within stated RPO and RTO (§14.5)
- [ ] Rollback path for the release declared and rehearsed (§15.5)
- [ ] Runbooks for the top failure modes executed by someone other than their author
- [ ] All required evidence records current; open risk acceptances have owner and expiry

### 17.4 Readiness computation

`ready(release, profile) = ∀ claim ∈ required(profile, max risk class in release): latest(claim).status ∈ {PASS, RISK_ACCEPTED_WITH_EXPIRY ∧ not expired} ∧ not STALE`

The control plane evaluates this before wave 0 (§15.1) and records the decision with the evidence set's digest.

## 18. Execution plan: V9 increments inside V8's phases

V9 adds no new phases; it gives each V8 phase concrete increments and an evidence-based exit. Start with the evidence schema and fitness functions, because they are cheap and every later increment depends on them, then close the forgeable-principal blocker (RF15) before any runtime work.

&#91;embedded content: roadmap · V8 phases with V9 increments and exit gates\]

Sections 20–25 slot into the same phases: the private registry (§24) is part of the V8-04 golden path, the no-rebuild pipeline (§20) closes in V8-07, and licences, self-healing and the threat-model review (§21, §23, §24) close in V8-08.

| V8 phase | V9 increments | Exit evidence |
| --- | --- | --- |
| V8-00 Baseline truth | Evidence schema v1 and closure-digest tool (§17.1); record the baseline audit itself as evidence | Baseline guard, Cargo metadata and toolchain stored as records with closure digests |
| V8-01 Governance closure | Risk classes and changed-path rules (§17.2); waiver files and rule ownership (§16.3); open the ADRs in §19 | ADRs filed with owners; risk class enforced on PRs |
| V8-02 Graph and TCB | F1–F8 blocking (§16.1); Clippy port rules (§16.2); move verified principal to `keel-identity` (§2.1) | Each rule's must-fail fixture fails; Kernel closure diff empty |
| V8-03 Single boot and runtime path | Typestate host and `OpCtx` (§2.3); `ArcSwap` serving handle; admission layers for ingress, deadline and global limit (§8.1) | `loom` suite for handle swap and cancellation; boot, ready, drain tests |
| V8-04 External golden path | F15 and F16; instruction-count CI lane (§12.2) | Generated app builds outside workspace for every profile |
| V8-05 Identity and tenancy | Authority types and compile-fail suite (§2.5); Cedar behind `Authorizer` with golden suite (§5); RLS template, catalog proof and leak tests (§6) | §5.6 and §6.8 pass on real PostgreSQL as runtime roles |
| V8-06 Durable execution | Outbox, inbox, idempotency, job and external-call tables (§7); simulation harness with qualified fake database (§4.2); lease and relay specs | §7.7 invariants hold in 50k-seed simulation and on real PostgreSQL; nightly fault-injection run clean |
| V8-07 No-rebuild extensions | Activation ledger and CAS (§3) with model-checked spec; pooling WASM runtime and WIT world (§9); delegated job tokens (§5.5) | A1–A7 model-checked and simulated; hostile-module suite passes; `NR-BUILD`, `NR-RESTART` measured separately |
| V8-08 Release and operations | Build L3 pipeline, reproducible builds, TUF distribution (§10); key drills and hybrid PQ mTLS (§11); burn-rate alerts (§13); cells and restore drill (§14); canary analysis (§15); PRR (§17.3) | First service profile passes the computed readiness check |

### 18.1 First three increments

1. **V9-0 Evidence schema** (R1): JSON schema, closure-digest tool, CI job that marks stale records. Unblocks honest status for everything after it.
2. **V9-1 Fitness functions F1–F8** (R1): mostly wiring of existing `keel-analyzer` and `deps-policy.toml` into compiler-backed checks, plus Clippy configuration and must-fail fixtures.
3. **V9-2 Unforgeable authority types** (R3): move `VerifiedPrincipal` to `keel-identity`, add `Grant` and `TenantScope`, migrate consumers behind a compatibility shim, and land the compile-fail suite. This is the structural close of RF15.

Each increment follows the master prompt's discover-design-challenge-implement-verify loop and ships its own evidence records.

## 19. Risks, rejected alternatives and required ADRs

The largest risk in V9 is not technical: it is building the rigour before the golden path works, which would make KELSON correct but unadoptable. Sequencing in §18 and the risk classes in §17.2 exist to prevent that.

### 19.1 Risks

| Risk | Effect if it happens | Mitigation |
| --- | --- | --- |
| Type-level authority makes application code verbose | Regresses the Laravel/Next.js-style developer experience V6 promises | Facade extractors obtain `Grant` and `TenantTx` for handlers; track time-to-first-app as a release metric |
| Specs drift from code | Model checks prove an imaginary protocol | Small specs, trace validation, change coupling (§4.3) |
| Formal-methods skills gap | Specs never written or never maintained | Limit to four protocols; train two owners per spec; budget time in V8-06/07 |
| Simulation needs all I/O behind ports | Large refactor stalls delivery | Start with control plane and job runtime only; extend as code is touched |
| External policy engine governance | Upstream direction diverges from KELSON needs | Port abstraction, pinned version, golden suite portable to another engine |
| Cells add operations overhead | Small deployments pay for complexity they do not need | Cells are a profile; one cell equals today's replicated monolith |
| Hybrid PQ key exchange breaks old middleboxes | Handshake failures at public ingress | Internal first, classical group kept in offer list, failure monitoring |
| Pooling allocator's virtual-memory reservation | Conflicts with strict container or overcommit settings | Size pool from capacity tests; document required host settings; on-demand allocator fallback |
| Non-deterministic dependency build scripts | Two-builder reproducibility fails | Track per crate; patch, vendor or replace; time-boxed waiver |
| Evidence system becomes paperwork | Engineers bypass it | Records generated by CI, readiness computed, no manual status fields |

### 19.2 Alternatives considered and rejected

| Alternative | Why rejected |
| --- | --- |
| Hand-written policy engine | Semantics would be unproven and unanalysable; Cedar already has proofs for the properties needed |
| JWT for delegated authority | No offline attenuation; holders cannot narrow a token without the issuer |
| A consensus service (Raft cluster) for activation | The control database is already required; a CAS with fencing on it gives the needed safety with one less system. Revisit if control-database availability becomes the limit |
| Broker transactions as "exactly once" | Covers only broker-to-broker flows; external effects still need idempotency and reconciliation |
| Fresh WASM instance without pooling | Correct but slow; pooling with copy-on-write gives the same isolation faster |
| Native dynamic libraries for plugins | Rust ABI is unstable; no memory isolation |
| Percentile-threshold alerts | Noisy on spikes, silent on slow burns; burn-rate alerts replace them |
| Microservice per capability | Contradicts V8's modular-monolith default; cells give blast-radius control without per-capability network hops |

### 19.3 ADRs to open

| ADR | Decision | Section |
| --- | --- | --- |
| ADR-AUTH-01 | Placement of authority types; verified principal leaves Kernel | §2 |
| ADR-PROTO-01 | Specification language: TLA+, Quint or P | §4 |
| ADR-SIM-01 | Simulation framework: turmoil, madsim or a hybrid | §4 |
| ADR-AUTHZ-01 | Cedar as policy language behind `Authorizer` | §5 |
| ADR-AUTHZ-02 | Biscuit as delegation token format | §5.5 |
| ADR-DATA-01 | Restrictive RLS template and role model as mandatory | §6 |
| ADR-WASM-02 | Default trust tier and out-of-process sandbox | §9.3 |
| ADR-SC-01 | Canonical SBOM format | §10.3 |
| ADR-SC-02 | Signer identities, builder id and TUF key ceremony | §10.4 |
| ADR-CRYPTO-01 | Post-quantum rollout order | §11.2 |
| ADR-CRYPTO-02 | FIPS build profile and its validation scope | §11.3 |
| ADR-CELL-01 | Cell profile, size cap and placement directory | §14 |
| ADR-REL-01 | Canary statistics, effect sizes and wave plan | §15 |

ADRs added by §20–§25:

| ADR | Decision | Section |
| --- | --- | --- |
| ADR-NR-01 | D1 plan IR shape and step budgets; D2 state-schema migration contract | §20.3, §20.4 |
| ADR-HEAL-01 | Remediation catalogue, rate limits and anti-flapping thresholds | §21 |
| ADR-PERF-01 | Runtime threading model and request-scoped allocation | §22.2 |
| ADR-DIST-01 | Editions, entitlements and which parts are source-available | §24 |
| ADR-DIST-02 | C-ABI boundary of the binary core; per-customer sealing and watermark | §24.1, §24.4 |

## 20. No-rebuild architecture

Every runtime change becomes a signed, content-addressed artifact of a declared class; the host compiles it into an executable form while preparing a candidate generation, publishes that generation through the §3 protocol, and pins it per request. D0, D1 and D2 changes therefore reach production without rebuilding or restarting the host; D3 (native Rust) always takes the normal build and wave path.

### 20.1 Classes, artifacts and execution

| Class | Artifact | Compiled at prepare into | Executes as | Host rebuild | Process restart |
| --- | --- | --- | --- | --- | --- |
| D0 typed data | Config, feature flags, route manifests, tenant overlays (schema-validated) | Immutable snapshot: precomputed route table, flag bitsets, typed config structs | Lookups on the pinned snapshot | No | No |
| D1 constrained plans | Cedar policies, decision tables, workflow definitions | Validated policy set; workflow plan IR (state table with bounded steps) | Built-in evaluators | No | No |
| D2 sandboxed components | WASM components (ABI v2) | Native code via Wasmtime ahead-of-time compile, cached by digest + engine config; `InstancePre` per grant set | Pooled instance per call (§9) | No | No |
| D3 native | Rust host, native adapters, toolchain or dependency changes | Normal reproducible build (§10) | New host binary | Yes | Yes, rolled through waves (§15) |

A D0 change cannot enable behaviour that is not compiled into the host: a flag or route that names an unknown handler fails admission. Database schema changes are never D0–D2; they are migrations with their own wave (§15.5).

### 20.2 Classification: proposed by tooling, decided by admission

- `kelson dev` and CI classify a change from the semantic diff and propose the class (V8 §3.2.3 rules: unknown or mixed is D3).
- Admission ignores file paths. It decides from the artifact's media type, signed manifest, schema or ABI version and requested grants. A manifest that claims D0 but carries executable bytes is rejected as a class mismatch.
- Every activation records the class, both decisions and any disagreement as evidence (§17).

### 20.3 D1 plans are bounded by construction

Workflow definitions compile to a plan IR: a finite state table, typed transitions, a step budget per instance and only host-provided actions. There is no general loop, no recursion and no I/O outside declared actions, so evaluation always terminates and replays deterministically. Each running workflow instance pins its definition version; moving in-flight instances to a new definition is an explicit migration, never implicit.

### 20.4 State across no-rebuild changes

- **D2 modules hold no state between calls.** Durable state goes through the host `kv` interface, namespaced by module id and declared state-schema version.
- **State schema changes** ship with the module as a `migrate` export. It runs as a fenced job (§7.4) against the expanded schema before the new module's generation is activated, following expand, migrate, verify, contract.
- **Rollback** to an earlier module works while the expanded state is still readable by it; the module manifest declares which state versions it reads, and admission refuses a rollback target that cannot read current state.

### 20.5 Developer loop

```text
$ kelson dev
✓ orders.cedar changed            class D1  validated, golden 42/42   gen 118 → 119   no rebuild
✓ modules/tax (WASM) rebuilt      class D2  digest sha256:9c1f…   ABI keel:extension@2.1   gen 119 → 120   no rebuild
✓ config/flags.toml changed       class D0  schema ok   gen 120 → 121   no rebuild
↻ src/modules/orders/domain.rs    class D3  incremental build → restart (native code changed)
```

The local loop uses the same admission and activation code as production, with a development trust root instead of the release key, so behaviour seen locally is the behaviour that ships.

### 20.6 Fleet propagation and the emergency lane

D0–D2 activations move through the §15 waves like any other change. One exception: flags declared as kill switches use a pre-approved fast lane that skips bake time but not signing, admission, audit or fencing, so an operator can disable a failing feature across all cells in one activation.

### 20.7 What is measured per activation

| Guarantee | Evidence recorded |
| --- | --- |
| `NR-BUILD` | Host binary digest identical before and after; no compiler invocation on the serving host |
| `NR-RESTART` | Node incarnation id unchanged |
| `NR-INTERRUPTION` | Error ratio and latency histogram during cutover compared with the preceding window (§15.2 test) |
| `NR-FLEET` | Time from commit to the last in-scope `serving` ack; stragglers listed |

The decision path for any change:

&#91;embedded content: no-rebuild decision path · one decision, one rejection exit\]

A rejected candidate leaves the active generation unchanged; both paths end in the same §3 activation.

## 21. Self-healing runtime

KELSON heals by reconciling observed state back to declared state at five levels (task, subsystem, process, node, cell), each with a bounded, audited remediation that is verified after it runs. Automation never weakens a security control, never acts on more than one cell at a time, and pages a human when its own remediation stops working.

### 21.1 Supervision levels

| Level | Supervisor | Detects | Remediation | Limit |
| --- | --- | --- | --- | --- |
| Task (request, job) | Runtime executor | Panic, deadline, cancellation | Request: panic caught at the request boundary, typed 500, counter. Job: retry or dead-letter (§7.4) | Per-route panic-rate alert |
| Subsystem in a process | Supervisor tree (outbox relay, workers, node agent, exporters) | Task exit, missed heartbeat | Restart with exponential backoff and jitter; past the intensity limit, mark the capability degraded | At most R restarts in window T, then stop and report |
| Process | Orchestrator (container platform, systemd) | Liveness failure, OOM kill | Restart with a new incarnation; leases from the old one expire and are fenced | Platform restart back-off |
| Node | Control plane | Missing acks, persistent errors, drift from committed head | Re-run node agent reconcile; then quarantine, drain and replace | One node at a time per cell |
| Cell | Control plane | Fast-burn SLO alert concentrated in one cell | Pause rollouts, automatic rollback of the last change, shed lower priority classes | One cell at a time; tenant evacuation needs approval |

### 21.2 Remediation catalogue

| Trigger | Automatic action | Verified by | Escalates when |
| --- | --- | --- | --- |
| WASM trap rate above threshold for one module | Quarantine the module: new activation without it, or route disabled | Trap rate back to zero, route error ratio normal | Owner paged on every quarantine |
| Leak probe or protocol error on a pooled connection | Evict connection, refill pool | Next acquire clean | Repeats within window |
| Worker lease expires | Another worker claims after expiry; stale worker fenced (§7.4) | Job completes once | Same job dead-lettered |
| Outbox relay lag above threshold | Restart relay partition, rebalance partition leases | Lag trending down | Lag still rising after restart |
| Canary regression | Automatic rollback (§15.2) | Metrics return to baseline | Rollback fails or regresses again |
| Sustained memory growth without load growth | Drain and recycle the process; capture heap profile | RSS back in band | Second recycle in window |
| Workflow step past its timeout | Retry step; then run compensation | Workflow reaches a terminal state | Compensation fails: operator queue |
| Workload certificate near expiry | Re-issue through the workload API | New certificate in use | Re-issue fails before a safety margin |
| Node serving a generation other than the committed head | Node agent reconcile (§3.5) | Ack matches head | Repeated failure: quarantine node |
| Poison message | Park after max attempts | Consumer progresses | Parked count above threshold |

### 21.3 Guardrails on automation

- **Rate limits:** each action has a maximum frequency per scope (per module, node and cell), set in configuration.
- **Blast radius:** an automated action touches at most one cell; only declared kill-switch flags act fleet-wide (§20.6).
- **Hands off security:** remediation never disables or relaxes authentication, authorization, RLS, signature verification, audit or encryption. Security signals only escalate.
- **Audited and signed:** every action is a control-plane operation with reason, trigger evidence and result, recorded like an activation.
- **Anti-flapping:** the same remediation firing repeatedly without passing verification stops itself and pages.
- **Static stability:** if the remediation engine is down, the system stays correct; it just stops healing (§14.2).

### 21.4 Health model

Health is reported per capability, and readiness per route class: a degraded capability removes only the routes that depend on it.

```rust
// crates/runtime/src/supervise/mod.rs
pub enum Health { Ok, Degraded { reason: &'static str, since: MonoInstant }, Failed { reason: &'static str } }

pub struct RestartPolicy { pub max_restarts: u32, pub window: Duration, pub base: Duration, pub cap: Duration }

pub trait Supervised: Send + 'static {
    fn name(&self) -> &'static str;
    fn affects(&self) -> &'static [RouteClass];          // readiness removed for these on Failed
    fn run(self: Box<Self>, ctx: SupervisedCtx) -> BoxFuture<'static, Exit>;
}

pub async fn supervise(make: impl Fn() -> Box<dyn Supervised>, p: RestartPolicy, h: HealthRegistry) {
    let mut recent = RestartWindow::new(p.window);
    loop {
        let child = make();
        let (name, affects) = (child.name(), child.affects());
        match child.run(SupervisedCtx::new(&h)).await {
            Exit::Shutdown => return,
            Exit::Crashed(reason) => {
                if recent.record_and_count(h.clock().now()) > p.max_restarts {
                    h.set(name, Health::Failed { reason }, affects);   // stop restarting; escalate
                    return;
                }
                h.set(name, Health::Degraded { reason, since: h.clock().now() }, affects);
                h.sleep(backoff_with_jitter(p.base, p.cap, recent.len(), h.rng())).await;
            }
        }
    }
}
```

### 21.5 Qualification

Each catalogue row has a fault-injection scenario (§4.1, nightly) that measures time to heal and checks the verification condition; results are evidence records. A separate scenario takes a shared dependency down for several minutes and asserts that healing does not amplify the outage: no restart storms, retries within budget, recovery without operator action once the dependency returns.

The healing loop:

&#91;embedded content: self-healing loop · observe, decide, act, verify\]

## 22. Speed and efficiency

KELSON gets fast by moving work off the request path, not by micro-tuning it: everything that can be decided while preparing a generation is compiled into it, so a request does a bounded number of lookups, one authorization evaluation and one database transaction. Overhead is measured as the difference from a bare baseline, never as an absolute number on a favourable benchmark.

### 22.1 Request-path budget

| Stage | Work left on the request path | Moved off the path to |
| --- | --- | --- |
| Generation pin | One atomic load | Node agent publish (§3.5) |
| Routing | Precomputed table lookup, no allocation | Generation prepare (D0 compile) |
| Authentication | Signature check, or a cache hit keyed by token hash until expiry | Issuer keys prefetched and rotated in background |
| Tenant scope | Membership cache hit validated by revision | Revocation invalidation (§5.4) |
| Authorization | One Cedar evaluation over a bounded entity slice, or a revision-checked cache hit | Policy set compiled at prepare |
| Database | One pooled connection, prepared statement from the per-connection cache, tenant-leading index | Pool warm-up; statement preparation |
| Serialization | Borrowed deserialization into pre-sized buffers | Schema compiled at prepare |
| Telemetry | Per-core counters and a span handle | Batched asynchronous export (§13.4) |
| WASM call (D2) | Instantiate from pool slot, run | Ahead-of-time compile, `InstancePre` (§9) |

### 22.2 Techniques

- **Request coalescing:** concurrent cache misses for the same tenant-scoped key share one load (single flight), so an expired hot key cannot stampede the database.
- **Batching:** the outbox relay and inbox consumers commit in batches; job claims take several rows per query (§7).
- **Streaming:** large bodies stream with back-pressure instead of being buffered whole.
- **Threading:** Tokio's work-stealing runtime by default; CPU-heavy work (compression, bulk crypto, large JSON) goes to a bounded blocking pool. Thread-per-core designs are evaluated only for a specific ingress workload with evidence (ADR-PERF-01).
- **Contention:** sharded maps instead of global locks; per-core counters instead of a shared atomic on hot paths.
- **Request-scoped arenas:** a bump allocator for parsing-heavy routes is a candidate, adopted only if the instruction-count lane (§12.2) shows a gain.
- **Cost:** pools and instance counts sized with Little's law (§12.3); per-tenant metering of CPU time, queries and egress feeds quotas and capacity planning.

### 22.3 Efficiency budgets

| Budget | Definition | How the number is set |
| --- | --- | --- |
| Framework overhead | KELSON handler latency minus a bare Axum + SQLx handler doing the same query, same hardware | Measured at baseline; regression gate thereafter |
| Allocations per request | Count on the reference routes, from the instruction-count lane | Baseline, then a ceiling per route |
| CPU per request | Busy time per request at a fixed arrival rate below the knee | Baseline per profile |
| Cold activation | Commit to first served request on a new generation | Measured per class (D0, D1, D2) |
| Memory per idle tenant | RSS growth per 1,000 additional idle tenants | Baseline; must stay sub-linear |

No target number is written into V9 before the baseline exists; each budget becomes binding when its first evidence record is accepted.

### 22.4 Reference: single-flight tenant cache

```rust
// crates/runtime/src/cache/single_flight.rs
pub struct TenantCache<V: Clone + Send + Sync + 'static> {
    entries: DashMap<TenantKey, (V, Revision, MonoInstant)>,
    inflight: DashMap<TenantKey, Arc<tokio::sync::OnceCell<Result<V, LoadError>>>>,
    ttl: Duration,
    clock: Arc<dyn Clock>,
}

impl<V: Clone + Send + Sync + 'static> TenantCache<V> {
    pub async fn get_or_load<F, Fut>(&self, key: TenantKey, rev: Revision, load: F) -> Result<V, LoadError>
    where F: FnOnce() -> Fut, Fut: Future<Output = Result<V, LoadError>> {
        let now = self.clock.now();
        if let Some(e) = self.entries.get(&key) {
            if e.1 == rev && now.saturating_since(e.2) < self.ttl { return Ok(e.0.clone()); }
        }
        let cell = self.inflight.entry(key.clone()).or_default().clone();   // one loader per key
        let out = cell.get_or_init(load).await.clone();
        if let Ok(v) = &out { self.entries.insert(key.clone(), (v.clone(), rev, now)); }
        self.inflight.remove(&key);
        out
    }
}
```

`TenantKey` can only be built from a `TenantScope` (§6.6), so a cache entry can never be read under another tenant's scope.

## 23. Threat model

Every threat below maps to a named control in this specification and to a test whose result is an evidence record; a threat with no test is an open risk, not a mitigated one. The model is organised by STRIDE (spoofing, tampering, repudiation, information disclosure, denial of service, elevation of privilege) across six trust boundaries.

### 23.1 Trust boundaries

1. Internet → ingress (untrusted requests, tokens, webhooks)
2. Serving process → database (tenant context, runtime roles)
3. Host → WASM guest (extension code, possibly third-party)
4. Control plane → serving nodes (desired state, activations)
5. CI and build → release repository (artifacts, signatures)
6. Vendor → customer (registries, licence, binary components)

### 23.2 Threat register

| Id | Boundary | STRIDE | Scenario | Control | Test |
| --- | --- | --- | --- | --- | --- |
| T-01 | 1 | S | Forged or replayed token | Issuer, audience, expiry and nonce checks; only `keel-identity` mints principals (§2) | Auth negative suite, compile-fail suite |
| T-02 | 1 | T | Request smuggling or parser confusion | One HTTP parser, ingress limits (§8.1) | Fuzzing, malformed-request corpus |
| T-03 | 1, 2 | E | Tenant id substituted in a request | `TenantScope` from verified membership; restrictive RLS (§6) | §6.8 tests 1–5 |
| T-04 | 1 | E | Erroring policy skipped, turning a forbid into an allow | Deny on any evaluation error (Appendix C.3) | Fuzzed policy and entity inputs |
| T-05 | 2 | I | Cache entry read under another tenant | `TenantKey` built only from `TenantScope` (§6.6, §22.4) | Property test over keys |
| T-06 | 2 | I | Unique-violation reveals another tenant's value | Tenant-leading unique constraints (§6.3) | §6.8 test 4 |
| T-07 | 2 | E | Worker writes after losing its lease | Lease epoch checked in the completing write (§7.4) | Simulation, real PostgreSQL |
| T-08 | 4 | T, E | Stale controller commits an activation | Fenced CAS (§3) | Model check, simulation |
| T-09 | 4 | S | Process impersonates a node in acks | Workload identity over mTLS; incarnation id (§11) | Impersonation test |
| T-10 | 3 | E | Guest calls an ungranted host interface | Linker built per grant set; per-call re-check (§9.2) | Hostile-module suite |
| T-11 | 3 | D | Guest exhausts CPU or memory | Fuel, epoch deadline, store limits, pool maxima (§9.1) | Hostile-module suite |
| T-12 | 5 | T | Tampered artifact, rollback or freeze attack | TUF metadata, Sigstore identity, provenance (§10) | §10.5 rejection suite |
| T-13 | 6 | I | Licensed binary redistributed | Per-customer sealed delivery and signed watermark (§24) | Watermark extraction test |
| T-14 | 6 | D | Vendor licence service unavailable | Offline licence; production never stopped (§24.3) | Licence-service outage drill |
| T-15 | 1 | D | Retry storm or noisy tenant | Admission pipeline, retry budget, fair queuing (§8) | §8.3 suite |
| T-16 | 4 | R | Operator denies a privileged action | Hash-chained audit, fail-closed append (§13.6) | Tamper and gap detection test |
| T-17 | 4 | E, D | Automation used to relax controls, or flapping | Guardrails and anti-flapping (§21.3) | Flapping and guardrail scenarios |
| T-18 | 1 | E | Prompt injection drives an agent tool beyond its rights | Host-only attenuation; intersection with live policy (§5.5) | Delegation tests |
| T-19 | All | I | Secret in logs, traces or errors | Attribute allow-list; secrets lack `Debug` (§11.4, §13.4) | Canary-secret scan of all telemetry |

### 23.3 Process

- Every R3 change (§17.2) updates the register or states why no threat changed.
- Test names carry the threat id (`t03_tenant_substitution_*`) so the evidence index shows coverage per threat.
- An external penetration test against a reference application runs before the first GA profile and after major architecture changes; findings enter this register.

## 24. Proprietary distribution, licensing and encryption

Distribute KELSON as a licensed commercial framework that installs the way Laravel Nova or a private Go module does: developers authenticate once, then the normal package manager (Cargo) fetches the framework from an authenticated registry. The proprietary core ships as binary components, the license is a signed file verified offline, and encryption protects the delivery channel and stored artifacts. Encryption cannot hide code from the machine that has to run it, so intellectual-property protection rests on binary-only delivery of the core, the license contract and per-customer leak tracing.

### 24.1 How each part ships

| Component | Form | Channel | Protection |
| --- | --- | --- | --- |
| `kelson` CLI | Signed native binary | Installers, winget, Homebrew, apt/rpm repo, offline bundle | TUF metadata + Sigstore signature (§10) |
| `keel` facade, SDK, macros | Rust source crates under a commercial licence | Authenticated private Cargo registry | Per-customer, short-lived registry credentials; licence terms; watermarked index metadata |
| Proprietary runtime core (activation engine, admission, no-rebuild loader) | Prebuilt static library per target behind a C ABI, plus an open thin Rust wrapper crate | Same registry, as target-specific artifacts | Binary only; stripped symbols; per-customer build watermark |
| Enterprise extensions (connectors, policy packs, console plug-ins) | Signed WASM components (ABI v2) | Authenticated OCI registry | Binary only; per-customer encrypted delivery (§24.4) |
| Control plane, enterprise console | Signed container images and binaries | Authenticated OCI registry | Binary only; image signatures and admission policy |
| Blueprints | Signed template bundles | CLI blueprint catalog | Signature; generated code belongs to the customer |

Rust has no stable ABI, so a precompiled Rust library (`rlib`) only links with the exact compiler that built it. Crates that applications compile against must therefore ship as source; the proprietary core crosses a deliberately narrow C ABI (`extern "C"`, opaque handles, no panics across the boundary) so it can ship as a binary that works with any supported toolchain. ADR-DIST-02 decides exactly which modules sit behind that boundary.

### 24.2 Install experience

```bash
kelson auth login                       # browser/device-code sign-in; token stored in OS keychain
kelson license activate                 # fetches the org's signed licence file
kelson new orders --profile saas        # writes registry config below; builds with plain Cargo
cd orders && cargo build --locked       # Cargo calls the kelson credential provider
```

```toml
# orders/.cargo/config.toml (generated)
[registries.kelson]
index = "sparse+https://crates.<vendor-domain>/index/"
credential-provider = "kelson credential"      # CLI implements Cargo's credential-provider protocol

# orders/Cargo.toml
[dependencies]
keel = { version = "1", registry = "kelson", features = ["postgres", "saas"] }
```

The registry's `config.json` sets `auth-required: true`, so Cargo sends credentials for index reads, downloads and API calls; Cargo requires a credential provider for authenticated registries ([Cargo docs](https://doc.rust-lang.org/cargo/reference/registry-authentication.html)). In CI, the job exchanges its OIDC identity for a registry token valid for minutes; no long-lived secret sits in CI settings.

|  | Laravel Nova | Go private modules | KELSON |
| --- | --- | --- | --- |
| Package manager | Composer | `go` command | Cargo |
| Private source channel | Private Satis repository; account email and licence key as HTTP credentials ([Nova docs](https://nova.laravel.com/docs/v5/installation)) | Private `GOPROXY` with `GOPRIVATE` / `GONOSUMDB`; `GOAUTH` from Go 1.24 | Sparse registry with `auth-required`, credential provider, OIDC tokens in CI |
| Runtime licence check | Licence key plus registered production URL; local and staging domains exempt | None | Offline signed licence; development environments exempt; no kill switch |
| Integrity | `composer.lock` hashes | `go.sum` and checksum database | `Cargo.lock` checksums; TUF + Sigstore for binaries |

### 24.3 Licence file

```json
{
  "licence_id": "lic_01JDY…",
  "licensee":   { "org_id": "org_…", "name": "<customer>" },
  "edition":    "enterprise",
  "entitlements": ["no-rebuild-d2", "cells", "enterprise-connectors", "fips-profile"],
  "limits":     { "production_cells": 20 },
  "production_domains": ["*.customer.example"],
  "valid_from": "2026-12-01T00:00:00Z",
  "valid_until": "2027-12-01T00:00:00Z",
  "grace_days": 30,
  "alg": "ed25519", "key_id": "lk-2026-1",
  "signature": "<base64>"
}
```

- **Verification:** the `keel-license` crate verifies the signature offline at boot against a vendor key distributed through the TUF repository (§10.4), so key rotation needs no new binary.
- **Enforcement points:** the control plane refuses new activations and `kelson deploy` for missing entitlements or after the grace period; enterprise WASM components declare the entitlement they need and fail admission without it.
- **What never happens:** a running production generation is never stopped, throttled or degraded by licence state, and no request-path call to the vendor exists. Expiry produces warnings, then blocks *changes*, never *service*. This keeps the V6 rule against undocumented kill switches.
- **Development:** local, test and staging environments are exempt, as with Nova's local-domain exemption.
- **Telemetry:** usage reporting is opt-in and documented field by field.

### 24.4 Encryption: where it helps and where it cannot

| Layer | Mechanism | Protects against |
| --- | --- | --- |
| In transit | TLS 1.3 with hybrid post-quantum key exchange (§11.2) | Network interception, recorded-traffic attacks |
| At rest in vendor registries | Envelope encryption with KMS-wrapped data keys | Storage compromise at the vendor |
| Per-customer delivery of binary components | Artifact encrypted with a random content key; content key sealed to the customer org's public key with HPKE (RFC 9180) | Mirror or cache leakage; redistribution of the downloaded blob |
| On the customer's machine | Decrypted once into the customer's verified artifact store, then signature-checked | n/a: from here it is executable code the licensee can inspect |

Rejected: runtime "packers" that decrypt code in memory at start-up. They defeat reproducible builds, provenance and signature checks on what actually runs, crash symbolication and memory-safety tooling, and they add attack surface while stopping only casual inspection.

### 24.5 IP protection that works

- Ship the differentiating core only as binaries (C-ABI static library, WASM components, service images); keep the facade as licensed source so applications compile normally.
- Strip symbols from released binaries; publish separate symbol files to licensed customers' crash tooling under the same licence.
- Embed a signed per-customer build watermark (licence id in a dedicated section, covered by the artifact signature) to trace leaked binaries.
- Rely on the commercial licence and audit rights for enforcement; avoid heavy obfuscation, which breaks debuggability for paying customers.
- Customers still receive SBOMs and provenance for proprietary artifacts; enterprise buyers require them and §10 applies unchanged.

ADR-DIST-01 (editions, entitlements, which parts are source-available) and ADR-DIST-02 (C-ABI boundary of the binary core) are added to §19.3.

The distribution topology:

&#91;embedded content: distribution topology · vendor channels and customer verifiers\]

## 25. Methodology: building projects on KELSON

A product built on KELSON moves through seven stages from problem to production, and each stage produces artifacts the framework checks, so teams follow the method by using the tool rather than by reading a process document. Business rules that change often are placed in the cheapest change class that can express them, which is what lets products evolve without rebuilds.

### 25.1 Seven stages

| Stage | Team produces | `kelson` command | Gate to the next stage |
| --- | --- | --- | --- |
| 1. Frame | Problem, users, service profile: SLO, data classes, tenancy model | `kelson new <app> --profile <p>` | Owner named; `observability/slo.yaml` filled |
| 2. Model the domain | Bounded contexts as modules; aggregates, invariants, events | `kelson generate module <name>` | Module boundaries reviewed; no cross-module table access |
| 3. Secure by design | Actions and resources, Cedar policies with golden cases, data classification, threat entries | `kelson generate policy`, `kelson check --security` | Golden suite passes; threat entries for R3 areas |
| 4. Build vertical slices | Route → use case → repository → migration → tests, one slice at a time | `kelson generate route`, `kelson generate migration --tenant-table` | Generated isolation tests pass on PostgreSQL |
| 5. Make it durable | Domain events via outbox, jobs, idempotent commands, workflows | `kelson generate job \| event \| workflow` | Duplicate, crash and retry tests pass |
| 6. Extend without rebuild | D0 flags and tables, D1 policies and workflows, D2 modules | `kelson module new`, `kelson dev` | Admission passes; class recorded |
| 7. Operate | Dashboards, runbooks, readiness review, staged rollout | `kelson package`, `kelson deploy --environment staging`, `kelson release promote` | PRR passes (§17.3) |

Stage 7 feeds stage 1: SLO burn, incidents and usage data reopen the service profile at each planning cycle.

### 25.2 Choosing where a business rule lives

| The rule… | Changed by | Place it in | Why |
| --- | --- | --- | --- |
| Is a value: price list, limit, toggle, tenant setting | Operations or product, often | D0 config or flag | Schema-checked, no code review needed |
| Is logic over facts: eligibility, approval routing, access | Compliance or product, regularly | D1 Cedar policy, decision table or workflow | Analyzable, testable with golden cases, no rebuild |
| Is custom computation per tenant or partner | Partner or customer engineers | D2 WASM module | Sandboxed, versioned, revocable |
| Is a core invariant of the domain | Engineering, rarely | D3 Rust in the domain module | Type-checked, fastest, reviewed |

When in doubt, start in D3 and move a rule outward once its change frequency is known; moving inward later is harder because other teams come to depend on the dynamic form.

### 25.3 Module design rules

- One module per bounded context; it owns its tables and migrations.
- Modules talk through application services in-process, or through events when the caller does not need the answer now. No module reads another's tables.
- Aggregates stay small: one transaction changes one aggregate; cross-aggregate effects go through events.
- Every command declares its idempotency key scope; every query declares whether it may read a lagging read model.
- Each module lists its owner in `application.toml`; CI rejects changes without an owner review.

### 25.4 Teams

A platform team owns KELSON upgrades, cells, the control plane and shared policies. Product teams own modules end to end, including their SLOs and on-call. Upgrades of the framework follow the same waves as product releases (§15), led by the platform team.

### 25.5 Project maturity levels

| Level | Shape | Required beyond the previous level |
| --- | --- | --- |
| P1 Prototype | Single node, development licence | Golden path builds; isolation tests pass |
| P2 Production | One cell, PostgreSQL, D0 and D1 changes | PRR, restore drill, burn-rate alerts |
| P3 Scaled | Several cells, D2 extensions, tenant migration | Overload suite, simulation evidence, canary analysis |
| P4 Regulated | FIPS profile, strict data residency | External penetration test, key drills, audit export |

### 25.6 Definition of done for a feature

- [ ] Use case, policy and golden cases committed
- [ ] Migration generated from the tenant template; catalog proof passes
- [ ] Unit, isolation and idempotency tests pass
- [ ] Events and jobs covered by duplicate and crash tests
- [ ] Change class recorded; risk class declared on the PR
- [ ] Dashboards and alerts updated for new routes
- [ ] Rolled through waves with canary analysis passing

The seven stages as a loop:

&#91;embedded content: project methodology · seven stages with a feedback loop\]

## 26. References

Sources opened for V9 on 29 November 2026. V8 Appendix A remains the reference list for NIST, OWASP, SLSA, Sigstore, OCI, SPIFFE, OpenTelemetry, PostgreSQL row security and Cargo; it is not repeated here.

- [Lean into verified software development (AWS Open Source Blog)](https://aws.amazon.com/blogs/opensource/lean-into-verified-software-development) — Cedar's Lean models and proofs, including forbid-overrides-permit and validator soundness
- [How We Built Cedar: A Verification-Guided Approach (arXiv 2407.01688)](https://arxiv.org/abs/2407.01688) — verification-guided development, differential testing
- [Eclipse Biscuit, Rust implementation](https://github.com/eclipse-biscuit/biscuit-rust) — public-key verification, offline attenuation, Datalog checks
- [rustls defaults manual](https://docs.rs/crate/rustls/latest/source/src/manual/defaults.rs) — `X25519MLKEM768` with aws-lc-rs and the `prefer-post-quantum` feature
- [rustls-post-quantum crate](https://docs.rs/rustls-post-quantum/latest/) — ML-KEM moved into rustls 0.23.22; ML-DSA remains experimental
- [Wasmtime: tuning for fast instantiation](https://docs.wasmtime.dev/examples-fast-instantiation.html) — pooling allocator, copy-on-write heap images, `InstancePre`
- [Wasmtime `PoolingAllocationConfig`](https://docs.wasmtime.dev/api/wasmtime/struct.PoolingAllocationConfig.html) — fixed maxima, virtual-memory reservation, Windows tuning caveat
- [turmoil](https://github.com/tokio-rs/turmoil) — deterministic simulation of hosts, network and filesystem in one thread
- [madsim](https://github.com/madsim-rs/madsim) — deterministic simulator runtime, determinism check
- [Deterministic simulation testing for async Rust (S2)](https://s2.dev/blog/dst) — combining turmoil with libc-level time and entropy control
- [Google SRE Workbook: Alerting on SLOs](https://sre.google/workbook/alerting-on-slos/) — multiwindow, multi-burn-rate alert parameters

Named tools without a link above (`loom`, `kani`, `miri`, `proptest`, `trybuild`, `criterion`, `iai-callgrind`, `cargo-deny`, `cargo-vet`, `cargo-auditable`, `cargo-semver-checks`, `cargo-public-api`, `squawk`, TLA+, Quint, P, SpiceDB, OpenFGA) are candidates whose current versions and fitness must be confirmed in the relevant ADR before adoption.

## Appendix A. Project details

KELSON is a Rust enterprise application framework delivered as a CLI, a single public facade crate and versioned blueprints, built on a three-layer architecture and run as a modular monolith by default. The facts below come from the Increment 18 baseline and V6/V8; items marked *open* need a maintainer decision.

### A.1 Identity and scope

| Field | Value |
| --- | --- |
| Product | KELSON |
| Developer CLI | `kelson` (`tooling/kelson-cli`) |
| Public Rust facade | `keel` (`framework/keel`) |
| Blueprints | `minimal`, `api`, `worker`, `saas`, `modular-monolith`, `enterprise` (`tooling/keel-templates`) |
| Architecture | L0 Kernel → L1 Framework/Platform → L2 Application; authorities for build, signing, control, serving and governance kept separate |
| Default topology | Governed modular monolith; cells (§14) as the multi-tenant production profile |
| Change classes | D0 typed data, D1 constrained plans, D2 sandboxed components, D3 native code |
| Reference database | PostgreSQL; MySQL qualified separately |
| Extension runtime | Wasmtime 36.0.19 pinned in the workspace; ABI v1 core module (WASI Preview 1), ABI v2 Component Model experimental |
| Language | Rust, edition 2021, `rust-version = 1.92` in the baseline; MSRV and edition move is an ADR (*open*) |
| Specification status | V6 master plan, V8 architecture, V9 engineering: all proposed, none ratified |
| Owning organisation and licence | Workspace declares Apache-2.0 and MIT files; owning organisation *open* |

### A.2 Baseline facts (Increment 18, static audit)

| Measure | Value |
| --- | --- |
| Workspace members / exclusions | 79 / 20 |
| Umbrella crates | 9: `kernel`, `runtime`, `platform-services`, `application`, `build`, `control`, `release`, `adapters`, `testkit` |
| Shipped dependency edges | 725 (342 internal, 383 external) |
| Static internal cycles | 0 |
| Package owners approved | 0 of 79 |
| Transitional exceptions approved | 0 of 16 |
| Historical findings resolved | 0 of 7 |
| Cargo metadata, compile, tests | Not run in the audit environment |
| Known blockers carried forward | RF11 dispatch, RF12 executable-byte attestation, RF14 live dual-DB, RF15 forgeable principal, RF16 executable no-rebuild, RF17 cross-version qualification |

### A.3 Target platform matrix (proposed; nothing qualified yet)

| Target | Role | Tier |
| --- | --- | --- |
| Linux x86\_64 (glibc) | Serving, workers, control plane, CI | 1 |
| Linux aarch64 (glibc) | Serving, workers | 1 |
| Linux x86\_64 (musl, static) | CLI, minimal images | 2 |
| macOS aarch64 | CLI, local development | 2 |
| Windows x86\_64 | CLI, local development | 2 |
| PostgreSQL | Reference database; supported major versions *open* | 1 |
| MySQL 8.4 | Non-tenant-isolated features until §6 MySQL design passes | 3 |

Tier 1 means every release gate runs on it; tier 2 means build and smoke tests; tier 3 means best effort with declared gaps.

### A.4 Accountable roles (all *open*)

| Role | Owns in V9 |
| --- | --- |
| Kernel maintainer | §2 Kernel types, F2, F8 |
| Security owner | §2, §5, §11, R3 reviews, threat models |
| Data owner | §6, §7, F9, F10, restore drills |
| Runtime owner | §3, §8, §9, simulation suite |
| Release owner | §10, §15, evidence pipeline (§17) |
| SRE owner | §12, §13, §14, PRR |
| Architecture board | ADRs in §19.3, waivers, ratification |

### A.5 Glossary

| Term | Meaning |
| --- | --- |
| Generation | Immutable bundle of plan, modules, config and policy that serves requests (§3) |
| Fence epoch | Database-issued, monotonically increasing number that every privileged write must match |
| `Grant` | Proof value that authorization was evaluated for one action on one resource (§2) |
| `TenantScope` / `TenantTx` | Verified tenant membership / transaction with tenant context set (§6) |
| Cell | Independent full stack serving a subset of tenants (§14) |
| Evidence record | Signed, input-bound result that supports a claim (§17) |
| Risk class R0–R3 | Change category that decides required gates (§17.2) |

## Appendix B. Repository structure

V9 adds files inside the existing workspace layout; it creates no new top-level crates and moves nothing. `+` marks a new path, `~` an extended one, and unmarked paths already exist in Increment 18. Final module names must be reconciled with actual source during V8-02.

### B.1 Tree of V9 additions

```text
kelson/
├── clippy.toml                          + F7 disallowed methods and types (§16.2)
├── deny.toml                            ~ licences, bans, advisories, sources
├── deps-policy.toml                       F1 authority (unchanged role)
├── supply-chain/                        + cargo-vet: audits.toml, imports.lock, config.toml
├── crates/
│   ├── kernel/src/
│   │   ├── id/fence.rs                  + FenceEpoch, GenerationId
│   │   ├── time/clock.rs                ~ Clock port (real + simulated)
│   │   ├── time/deadline.rs             ~ Deadline, remaining-budget arithmetic
│   │   └── rng.rs                       + Rng port
│   ├── runtime/src/
│   │   ├── host/typestate.rs            + Host<Configured|Validated|Ready|Stopped>
│   │   ├── generation/handle.rs         + ServingHandle (ArcSwap), PinnedGeneration
│   │   ├── generation/node_agent.rs     + §3.5 observe, verify, stage, swap, ack
│   │   ├── admission/                   + §8 layers
│   │   │   ├── ingress.rs  deadline.rs  priority.rs
│   │   │   ├── tenant_rate.rs  tenant_concurrency.rs
│   │   │   └── adaptive.rs  codel.rs  reject.rs
│   │   └── wasm/                        + engine.rs, pool.rs, instance_pre_cache.rs
│   ├── control/src/
│   │   ├── fence.rs                     + acquire, renew, step down
│   │   ├── activation/                  + ledger.rs, cas.rs, controller.rs, reconcile.rs
│   │   └── rollout/                     + waves.rs, canary_analysis.rs, freeze.rs
│   ├── release/src/verify/              + policy.rs, tuf.rs, sigstore.rs, evidence.rs
│   ├── adapters/src/database/postgres/
│   │   ├── tenant_tx.rs                 + set_config, guards, leak probe
│   │   └── durable/                     + outbox.rs, inbox.rs, jobs.rs, idempotency.rs, external_call.rs
│   └── testkit/src/sim/                 + harness.rs, fake_db.rs, nemesis.rs, oracles.rs
├── platform/
│   ├── keel-identity/src/               + verified_principal.rs, assertion.rs
│   ├── keel-policies/src/               + grant.rs, authorizer.rs, cedar_engine.rs,
│   │                                      decision_cache.rs, delegation.rs
│   ├── keel-tenancy/src/                + scope.rs, tenant_key.rs
│   └── keel-wasm/wit/                   + keel-extension.wit (world v2)
├── database/
│   ├── migrations/postgres/             + 0100_roles.sql, 0101_tenant_fn.sql, 0102_durable.sql
│   ├── control/                         + 0001_control_schema.sql (§3.2)
│   └── rls/                             ~ templates/tenant_table.sql, checks/catalog_proof.sql
├── policies/                            + Cedar: schema.cedarschema, platform/*.cedar, golden/*.json
├── specs/runtime/                       + activation.tla, lease.tla, outbox.tla (+ .cfg)
├── conformance/
│   ├── public-api/compile-fail/         + one case per authority constructor path
│   ├── fitness/{must_fail,must_pass}/   + fixtures for F1–F16
│   └── evidence/schema/evidence-v1.json + §17.1
├── observability/                       + slo/*.yaml, rules/burn-rate.yaml, metrics-registry.toml
├── distribution/                        + tuf/ (metadata, ceremony runbook), policy/kelson-release.yaml
├── xtask/src/                           ~ sim.rs, evidence.rs, fitness.rs, repro.rs
└── .github/workflows/                   ~ pr.yml, nightly.yml, release.yml
```

### B.2 Responsibilities of the key new files

| Path | Layer | Owner role | Responsibility | Verified by |
| --- | --- | --- | --- | --- |
| `crates/kernel/src/id/fence.rs` | L0 | Kernel maintainer | Non-zero, monotonic epoch newtype | Kani, property tests |
| `crates/runtime/src/generation/handle.rs` | L1 | Runtime owner | Lock-free swap and per-request pin | `loom` |
| `crates/runtime/src/admission/*` | L1 | Runtime owner | Ordered limits with typed rejections | §8.3 suite |
| `crates/control/src/activation/cas.rs` | Authority: control | Runtime owner | The only code that moves `active_head` | TLA+ model, simulation, real PG |
| `crates/adapters/src/database/postgres/tenant_tx.rs` | L1 adapter | Data owner | Transaction-local tenant context | §6.8 leak tests |
| `crates/adapters/src/database/postgres/durable/*` | L1 adapter | Data owner | Outbox, inbox, jobs, idempotency, external calls | §7.7 invariants |
| `platform/keel-identity/src/verified_principal.rs` | L1 | Security owner | Sole constructor of verified principals | Compile-fail suite |
| `platform/keel-policies/src/grant.rs` | L1 | Security owner | Sole constructor of grants | Compile-fail suite |
| `platform/keel-policies/src/cedar_engine.rs` | L1 | Security owner | `Authorizer` over Cedar, deny on any error | Golden suite, fuzzing |
| `platform/keel-wasm/wit/keel-extension.wit` | L1 contract | Runtime owner | Versioned extension world | Producer/consumer matrix |
| `database/rls/checks/catalog_proof.sql` | Data | Data owner | Zero-row proof of RLS coverage | F9 |
| `specs/runtime/activation.tla` | Spec | Runtime owner | Model of §3 | TLC or Apalache in CI |
| `crates/testkit/src/sim/fake_db.rs` | Test | Runtime owner | In-memory ports with PG semantics | Same conformance suite as real PG |
| `conformance/evidence/schema/evidence-v1.json` | Governance | Release owner | Evidence contract | Schema validation in CI |
| `distribution/policy/kelson-release.yaml` | Authority: release | Release owner | Verification policy | §10.5 rejection suite |

## Appendix C. Reference code

The code in C.1–C.5 is reference implementation for review: it fixes semantics, invariants and signatures, and compiles in shape but has not been built against the Increment 18 workspace. Treat it as the starting point for V9-0 to V9-2, not as merged source.

### C.1 Kernel primitives

Inert identifiers have public constructors because they carry no authority (§2.1). Time is read only through the `Clock` port so simulation can replace it.

```rust
// crates/kernel/src/id/mod.rs
macro_rules! opaque_id {
    ($name:ident) => {
        #[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(transparent)]
        pub struct $name(uuid::Uuid);
        impl $name {
            pub const fn from_uuid(u: uuid::Uuid) -> Self { Self(u) }
            pub const fn as_uuid(&self) -> uuid::Uuid { self.0 }
        }
    };
}
opaque_id!(PrincipalId);
opaque_id!(TenantId);
opaque_id!(OperationId);
opaque_id!(ActivationId);
```

```rust
// crates/kernel/src/id/fence.rs
use core::num::NonZeroU64;
use crate::error::KernelError;

/// Database-issued fencing epoch. Totally ordered; never decremented.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct FenceEpoch(NonZeroU64);

impl FenceEpoch {
    /// Adapters call this with the value returned by the fence UPDATE (§3.3).
    pub fn from_db(raw: i64) -> Result<Self, KernelError> {
        u64::try_from(raw).ok().and_then(NonZeroU64::new).map(Self)
            .ok_or(KernelError::invalid("fence_epoch", "must be > 0"))
    }
    pub const fn get(self) -> u64 { self.0.get() }
    pub fn is_superseded_by(self, other: FenceEpoch) -> bool { other > self }
}

/// Monotonic generation number; never reused (§3.1 A2).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct GenerationId(NonZeroU64);
impl GenerationId {
    pub fn from_db(raw: i64) -> Result<Self, KernelError> {
        u64::try_from(raw).ok().and_then(NonZeroU64::new).map(Self)
            .ok_or(KernelError::invalid("generation_id", "must be > 0"))
    }
    pub const fn get(self) -> u64 { self.0.get() }
}
```

```rust
// crates/kernel/src/time/clock.rs
use core::time::Duration;

/// Nanoseconds since an arbitrary, process-local origin. Never goes backwards.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonoInstant(u64);

impl MonoInstant {
    pub const fn from_nanos(n: u64) -> Self { Self(n) }
    pub fn saturating_add(self, d: Duration) -> Self {
        let add = u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
        Self(self.0.saturating_add(add))
    }
    pub fn saturating_since(self, earlier: Self) -> Duration {
        Duration::from_nanos(self.0.saturating_sub(earlier.0))
    }
}

/// Wall time is for display and audit only. Leases and fences use the database clock.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WallTime { pub unix_nanos: i128 }

pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> MonoInstant;
    fn wall(&self) -> WallTime;
}

/// Entropy port; production binds the OS CSPRNG, simulation a seeded generator.
pub trait Rng: Send + Sync + 'static {
    fn fill(&self, dst: &mut [u8]);
    fn next_u64(&self) -> u64 {
        let mut b = [0u8; 8];
        self.fill(&mut b);
        u64::from_le_bytes(b)
    }
}
```

```rust
// crates/kernel/src/time/deadline.rs
use core::time::Duration;
use super::clock::{Clock, MonoInstant};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Deadline { at: MonoInstant }

impl Deadline {
    pub fn after(clock: &dyn Clock, budget: Duration) -> Self {
        Self { at: clock.now().saturating_add(budget) }
    }
    /// Zero once the deadline has passed.
    pub fn remaining(&self, clock: &dyn Clock) -> Duration {
        self.at.saturating_since(clock.now())
    }
    pub fn is_expired(&self, clock: &dyn Clock) -> bool { self.remaining(clock).is_zero() }

    /// Budget for a downstream hop (§8.2): remaining minus margin, capped; None if nothing is left.
    pub fn child_budget(&self, clock: &dyn Clock, margin: Duration, cap: Duration) -> Option<Duration> {
        let r = self.remaining(clock).checked_sub(margin)?;
        (!r.is_zero()).then(|| r.min(cap))
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;
    struct Fixed(u64);
    impl Clock for Fixed {
        fn now(&self) -> MonoInstant { MonoInstant::from_nanos(self.0) }
        fn wall(&self) -> crate::time::clock::WallTime { unimplemented!() }
    }
    #[kani::proof]
    fn child_budget_never_exceeds_parent() {
        let (start, budget, later, margin, cap): (u64, u64, u64, u64, u64) =
            (kani::any(), kani::any(), kani::any(), kani::any(), kani::any());
        kani::assume(later >= start);
        let d = Deadline::after(&Fixed(start), Duration::from_nanos(budget));
        if let Some(child) = d.child_budget(&Fixed(later), Duration::from_nanos(margin), Duration::from_nanos(cap)) {
            assert!(child <= d.remaining(&Fixed(later)));
            assert!(child <= Duration::from_nanos(cap));
        }
    }
}
```

The real `SystemClock` and OS-backed `Rng` live in `crates/runtime`, the only places allowed to call `Instant::now` or the OS RNG (F7).

### C.2 Serving handle, generation pinning and admission

One writer (the node agent) publishes generations; any number of request tasks pin the current one with a single atomic load. Pins are counted so draining waits on a notification instead of polling.

```rust
// crates/runtime/src/generation/handle.rs
use arc_swap::ArcSwap;
use parking_lot::Mutex;
use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering::*}};
use tokio::sync::Notify;

pub struct Generation {
    pub id: GenerationId,
    pub activation: ActivationId,
    pub head_seq: u64,                       // ordering key; rollback still increases it
    pub fence: FenceEpoch,
    pub routes: Arc<RouteTable>,
    pub modules: Arc<ModuleSet>,
    pub policy: Arc<PolicySnapshot>,
    pub config: Arc<ConfigSnapshot>,
    pins: AtomicUsize,
    draining: AtomicBool,
    idle: Notify,
}

/// Held for the whole life of one request or job (§3.1 A4).
pub struct PinnedGeneration(Arc<Generation>);

impl PinnedGeneration {
    fn new(g: Arc<Generation>) -> Self { g.pins.fetch_add(1, AcqRel); Self(g) }
}
impl std::ops::Deref for PinnedGeneration {
    type Target = Generation;
    fn deref(&self) -> &Generation { &self.0 }
}
impl Drop for PinnedGeneration {
    fn drop(&mut self) {
        if self.0.pins.fetch_sub(1, AcqRel) == 1 && self.0.draining.load(Acquire) {
            self.0.idle.notify_waiters();
        }
    }
}

pub struct ServingHandle { current: ArcSwap<Generation>, writer: Mutex<()> }

impl ServingHandle {
    pub fn pin(&self) -> PinnedGeneration { PinnedGeneration::new(self.current.load_full()) }

    /// §3.5 step 4. Accepts only the committed head, and only forward in head_seq.
    pub fn publish(&self, next: Arc<Generation>, head: &CommittedHead)
        -> Result<Arc<Generation>, PublishError>
    {
        let _w = self.writer.lock();
        if next.activation != head.activation_id || next.id != head.generation_id {
            return Err(PublishError::NotCommittedHead);
        }
        let prev = self.current.load_full();
        if next.head_seq <= prev.head_seq { return Err(PublishError::NotNewer); }
        self.current.store(next);
        Ok(prev)
    }
}

pub enum DrainOutcome { Retired, Quarantined { pins_left: usize } }

pub async fn drain(old: Arc<Generation>, deadline: Deadline, clock: &dyn Clock) -> DrainOutcome {
    old.draining.store(true, Release);
    loop {
        let notified = old.idle.notified();             // register before checking
        tokio::pin!(notified);
        notified.as_mut().enable();
        if old.pins.load(Acquire) == 0 { return DrainOutcome::Retired; }
        let Some(left) = deadline.child_budget(clock, Duration::ZERO, Duration::MAX) else {
            return DrainOutcome::Quarantined { pins_left: old.pins.load(Acquire) };
        };
        let _ = tokio::time::timeout(left, notified).await;  // simulated time under §4
    }
}
```

```rust
// crates/runtime/src/admission/reject.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject { Ingress, Rate, TenantConcurrency, GlobalLimit, QueueSojourn, DeadlineInfeasible }

pub enum RetryAdvice { After(Duration), NotBefore(Duration), DoNotRetry }

impl Reject {
    pub const fn metric_label(self) -> &'static str {
        match self {
            Self::Ingress => "ingress", Self::Rate => "rate",
            Self::TenantConcurrency => "tenant_concurrency", Self::GlobalLimit => "global_limit",
            Self::QueueSojourn => "queue_sojourn", Self::DeadlineInfeasible => "deadline_infeasible",
        }
    }
    /// Overload rejections tell clients and intermediate hops not to retry immediately (§8.2).
    pub fn advice(self, refill: Duration) -> RetryAdvice {
        match self {
            Self::Rate | Self::TenantConcurrency => RetryAdvice::After(refill),
            Self::GlobalLimit | Self::QueueSojourn => RetryAdvice::NotBefore(refill * 4),
            Self::Ingress | Self::DeadlineInfeasible => RetryAdvice::DoNotRetry,
        }
    }
}
```

```rust
// crates/runtime/src/admission/adaptive.rs
/// Gradient-style concurrency limit (§8.2). Parameters come from load tests, not constants.
pub struct GradientLimit {
    limit: f64, min_limit: f64, max_limit: f64,
    min_rtt: WindowedMin,          // minimum RTT over a sliding window, reset periodically
    smoothing: f64,                // 0 < s <= 1
    queue_allowance: f64,          // headroom so the limit can probe upward
}

impl GradientLimit {
    pub fn on_sample(&mut self, rtt: Duration, inflight: usize, dropped: bool, now: MonoInstant) {
        if dropped {
            self.limit = (self.limit * 0.9).max(self.min_limit);
            return;
        }
        let rtt = rtt.as_secs_f64().max(1e-6);
        let min_rtt = self.min_rtt.update(rtt, now);
        if (inflight as f64) < self.limit / 2.0 { return; }   // app-limited: do not grow
        let gradient = (min_rtt / rtt).clamp(0.5, 1.0);
        let target = self.limit * gradient + self.queue_allowance;
        self.limit = ((1.0 - self.smoothing) * self.limit + self.smoothing * target)
            .clamp(self.min_limit, self.max_limit);
    }
    pub fn current(&self) -> usize { self.limit as usize }
}

pub struct AdaptiveGate { inflight: AtomicUsize, limit: Mutex<GradientLimit>, clock: Arc<dyn Clock> }

pub struct Permit { gate: Arc<AdaptiveGate>, start: MonoInstant, dropped: bool }

impl AdaptiveGate {
    pub fn try_acquire(self: &Arc<Self>) -> Result<Permit, Reject> {
        let lim = self.limit.lock().current();
        if self.inflight.fetch_add(1, AcqRel) >= lim {
            self.inflight.fetch_sub(1, AcqRel);
            return Err(Reject::GlobalLimit);
        }
        Ok(Permit { gate: self.clone(), start: self.gate_now(), dropped: false })
    }
    fn gate_now(&self) -> MonoInstant { self.clock.now() }
}

impl Permit { pub fn mark_dropped(&mut self) { self.dropped = true; } }

impl Drop for Permit {
    fn drop(&mut self) {
        let now = self.gate.clock.now();
        let inflight = self.gate.inflight.fetch_sub(1, AcqRel);
        self.gate.limit.lock().on_sample(now.saturating_since(self.start), inflight, self.dropped, now);
    }
}
```

The `loom` suite models `publish` racing `pin` and `drain`, and asserts that no request observes two generations and that `Retired` is never returned while a pin is live.

### C.3 Tenant transactions, authorizer and repository

`keel-tenancy` defines the port; the PostgreSQL adapter implements it. The tenant context, statement timeout and transaction are created together so no code path can hold one without the others.

```rust
// crates/adapters/src/database/postgres/tenant_tx.rs
pub struct PgTenantTx<'c> {
    tx: sqlx::Transaction<'c, sqlx::Postgres>,
    tenant: TenantId,
    clock: &'c dyn Clock,
}

impl<'c> PgTenantTx<'c> {
    pub async fn begin(pool: &'c sqlx::PgPool, scope: &TenantScope, ctx: &OpCtx<'_>,
                       clock: &'c dyn Clock) -> Result<Self, DbError> {
        let remaining = ctx.deadline.remaining(clock);
        if remaining.is_zero() { return Err(DbError::DeadlineExceeded); }
        let mut tx = pool.begin().await?;
        // Both settings are transaction-local (third argument = true): COMMIT/ROLLBACK clears them.
        sqlx::query("SELECT set_config('statement_timeout', $1, true), \
                            set_config('keel.tenant_id',   $2, true)")
            .bind(remaining.as_millis().max(1).to_string())
            .bind(scope.tenant().as_uuid().to_string())
            .execute(&mut *tx).await?;
        Ok(Self { tx, tenant: scope.tenant(), clock })
    }
    pub fn tenant(&self) -> TenantId { self.tenant }
    pub fn now(&self) -> MonoInstant { self.clock.now() }
    pub(crate) fn conn(&mut self) -> &mut sqlx::PgConnection { &mut self.tx }
    pub async fn commit(self) -> Result<(), DbError> { Ok(self.tx.commit().await?) }
}

/// Qualification builds install this as the pool's before_acquire hook (§6.8 test 1).
#[cfg(feature = "leak-probe")]
pub async fn assert_clean(conn: &mut sqlx::PgConnection) -> Result<bool, sqlx::Error> {
    let v: Option<String> = sqlx::query_scalar(
        "SELECT nullif(current_setting('keel.tenant_id', true), '')").fetch_one(conn).await?;
    if v.is_some() { tracing::error!(target: "keel::security", "tenant context leaked across pool"); }
    Ok(v.is_none())   // false => connection discarded
}
```

```rust
// platform/keel-policies/src/cedar_engine.rs   (cedar-policy 4.x API shape; confirm in ADR-AUTHZ-01)
pub struct CedarAuthorizer {
    policies: Arc<cedar_policy::PolicySet>,
    schema: Arc<cedar_policy::Schema>,
    rev: PolicyRevision,
    entities: Arc<dyn EntityLoader>,      // bounded count and depth (§5.3)
    clock: Arc<dyn Clock>,
    grant_ttl: Duration,
}

impl Authorizer for CedarAuthorizer {
    fn authorize<A: Action, R: Resource>(&self, who: &VerifiedPrincipal, scope: &TenantScope, res: &R)
        -> Result<Grant<A, R>, Denied>
    {
        let now = self.clock.now();
        if !who.is_live(now) { return Err(Denied::PrincipalExpired); }
        let request = cedar_policy::Request::new(
            who.cedar_uid(), A::cedar_uid(), res.cedar_uid(),
            context_for(scope, who)?,              // verified_tenant, auth_assurance, auth_age_secs
            Some(&self.schema),
        ).map_err(|_| Denied::MalformedRequest)?;
        let entities = self.entities.load(who, scope, res).map_err(|_| Denied::EntityUnavailable)?;
        let resp = cedar_policy::Authorizer::new().is_authorized(&request, &self.policies, &entities);

        // A policy that errors is skipped by the evaluator. A skipped forbid could turn into an
        // allow, so any evaluation error is a deny here.
        if resp.diagnostics().errors().next().is_some() { return Err(Denied::EvaluationError); }
        match resp.decision() {
            cedar_policy::Decision::Allow => Ok(Grant::issue(          // pub(crate): only this crate
                who.id(), scope.tenant(), res.id(), self.rev, now.saturating_add(self.grant_ttl))),
            cedar_policy::Decision::Deny => Err(Denied::Policy {
                determining: resp.diagnostics().reason().map(|p| p.to_string()).collect() }),
        }
    }
}
```

```rust
// application adapter: crates/<app>/src/modules/orders/adapters/pg_order_repo.rs
impl OrderRepo for PgOrderRepo {
    async fn update(&self, tx: &mut PgTenantTx<'_>, g: &Grant<Write, Order>, o: &Order)
        -> Result<(), RepoError>
    {
        g.check(tx.now(), tx.tenant(), &o.id)?;     // expiry, tenant and resource match (§2.4)
        let rows = sqlx::query(
            "UPDATE app.orders SET status = $1, version = version + 1 \
              WHERE tenant_id = keel.current_tenant() AND order_id = $2 AND version = $3")
            .bind(o.status.as_str()).bind(o.id.as_uuid()).bind(o.version)
            .execute(tx.conn()).await?.rows_affected();
        match rows { 1 => Ok(()), 0 => Err(RepoError::ConcurrentModification), _ => Err(RepoError::Invariant) }
    }
}
```

The explicit `tenant_id = keel.current_tenant()` predicate duplicates what RLS enforces. It is kept so the planner uses the tenant-leading index and so a misconfigured policy still cannot widen the write.

### C.4 Inbox consumer, job worker and activation controller

Each of these three loops resolves ambiguity by re-reading durable state, never by guessing. The broker or queue is acknowledged only after the transaction that records the effect has committed.

```rust
// crates/adapters/src/database/postgres/durable/inbox.rs
pub enum Ack { Applied, Duplicate, Park { retry_after: Duration } }

pub async fn consume<H: EventHandler>(
    pool: &PgPool, env: &VerifiedEnvelope, consumer: &'static str, h: &H,
    tenancy: &TenancyService, ctx: &OpCtx<'_>, clock: &dyn Clock,
) -> Result<Ack, ConsumeError> {
    let scope = tenancy.scope_from_envelope(env)?;          // producer signature + tenant binding
    let mut tx = PgTenantTx::begin(pool, &scope, ctx, clock).await?;

    let fresh = sqlx::query(
        "INSERT INTO app.inbox (tenant_id, consumer, event_id) \
         VALUES (keel.current_tenant(), $1, $2) ON CONFLICT DO NOTHING")
        .bind(consumer).bind(env.event_id).execute(tx.conn()).await?.rows_affected() == 1;
    if !fresh { tx.commit().await?; return Ok(Ack::Duplicate); }

    let last: i64 = sqlx::query_scalar(
        "SELECT last_seq FROM app.aggregate_cursor \
          WHERE tenant_id = keel.current_tenant() AND consumer = $1 AND aggregate_id = $2 \
          FOR UPDATE")
        .bind(consumer).bind(env.aggregate_id).fetch_optional(tx.conn()).await?.unwrap_or(0);

    match env.aggregate_seq.cmp(&(last + 1)) {
        Ordering::Less    => { tx.commit().await?; Ok(Ack::Duplicate) }
        Ordering::Greater => { drop(tx); Ok(Ack::Park { retry_after: backoff(env) }) } // rollback: no inbox row kept
        Ordering::Equal   => {
            h.apply(&mut tx, env, ctx).await?;
            sqlx::query(
                "INSERT INTO app.aggregate_cursor (tenant_id, consumer, aggregate_id, last_seq) \
                 VALUES (keel.current_tenant(), $1, $2, $3) \
                 ON CONFLICT (tenant_id, consumer, aggregate_id) DO UPDATE SET last_seq = EXCLUDED.last_seq")
                .bind(consumer).bind(env.aggregate_id).bind(env.aggregate_seq)
                .execute(tx.conn()).await?;
            tx.commit().await?;
            Ok(Ack::Applied)                                // caller acks the broker now
        }
    }
}
```

```rust
// crates/runtime/src/worker/run_job.rs
pub async fn run_job(job: ClaimedJob, deps: &WorkerDeps) -> JobResult {
    let token = deps.delegation.verify(&job.token, Audience::Worker)?;  // §5.5, intersected with live policy
    let scope = deps.tenancy.scope_from_token(&token)?;
    let pin   = deps.serving.pin();                                      // §3.1 A4
    let ctx   = OpCtx::for_job(&job, &pin, Deadline::after(&*deps.clock, job.budget));
    let lease = deps.leases.keep_alive(job.id, job.lease_epoch, ctx.cancel.clone()); // cancels ctx on loss

    let mut tx = PgTenantTx::begin(&deps.pool, &scope, &ctx, &*deps.clock).await?;
    let outcome = deps.handlers.get(&pin, job.kind)?.run(&mut tx, &job, &ctx).await;
    lease.stop().await;

    match outcome {
        Ok(()) => {
            let done = sqlx::query(
                "UPDATE app.job SET state = 'done' \
                  WHERE tenant_id = keel.current_tenant() AND job_id = $1 \
                    AND lease_epoch = $2 AND lease_until > now()")
                .bind(job.id).bind(job.lease_epoch).execute(tx.conn()).await?.rows_affected();
            if done == 0 { return Err(JobError::LeaseLost); }  // tx dropped => business writes rolled back
            tx.commit().await?;
            Ok(())
        }
        Err(e) if e.is_permanent() => { drop(tx); deps.queue.mark_dead(&job, e.class()).await }
        Err(e)                     => { drop(tx); deps.queue.release_with_backoff(&job, e.class()).await }
    }
}
```

```rust
// crates/control/src/activation/controller.rs
pub async fn activate(&self, req: ActivateRequest) -> Result<Outcome, ControlError> {
    let epoch = self.fence.acquire_or_renew(&req.scope).await?;           // §3.3
    let row = self.ledger.insert_intent(&req, epoch).await?;              // idempotent on activation_id
    if row.state == State::Committed { return Ok(Outcome::Committed { seq: row.head_seq() }); }

    if let Err(e) = self.verifier.verify_generation(req.to_generation).await {
        self.ledger.abort(&req.activation_id, &e).await?;
        return Err(ControlError::Verification(e));
    }
    self.rollout.stage_canaries(&req).await?;                             // never touches the head

    match self.ledger.commit_cas(&req, epoch).await {
        Ok(seq) => { self.notifier.head_changed(req.app_id).await; Ok(Outcome::Committed { seq }) }
        // Zero rows and transport errors are both ambiguous: resolve by reading the head.
        Err(CasError::ZeroRows) | Err(CasError::Transport(_)) => {
            let head = self.ledger.read_head(req.app_id).await?;
            if head.activation_id == req.activation_id {
                Ok(Outcome::Committed { seq: head.head_seq })
            } else if self.fence.still_holder(&req.scope, epoch).await? {
                Err(ControlError::Conflict { winner: head.activation_id })
            } else {
                Err(ControlError::FenceLost)                              // step down; never retry with old epoch
            }
        }
    }
}
```

### C.5 WASM engine, protocol spec, evidence, simulation and CI

```rust
// crates/runtime/src/wasm/engine.rs   (Wasmtime 36.x method names; confirm on upgrade)
use wasmtime::{Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig};

pub fn build_engine(p: &WasmPoolProfile) -> anyhow::Result<Engine> {
    let mut pool = PoolingAllocationConfig::default();
    pool.total_component_instances(p.max_instances)
        .total_core_instances(p.max_instances)
        .total_memories(p.max_instances)
        .total_tables(p.max_instances)
        .max_memory_size(p.max_memory_bytes);

    let mut cfg = Config::new();
    cfg.wasm_component_model(true)
        .consume_fuel(true)                     // deterministic CPU budget
        .epoch_interruption(true)               // wall-clock budget
        .memory_init_cow(true)
        .allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
    Engine::new(&cfg)
}

/// Per call: fresh store and instance from the pool; budgets set before entry (§9.1).
pub async fn call(pre: &HandlerPre<HostState>, engine: &Engine, host: HostState,
                  b: &CallBudget, input: &[u8]) -> Result<Vec<u8>, GuestError> {
    let mut store = wasmtime::Store::new(engine, host);
    store.limiter(|s| &mut s.limits);           // StoreLimits: memory, tables, instances = 1
    store.set_fuel(b.fuel)?;
    store.set_epoch_deadline(b.epoch_ticks);    // ticker thread increments the engine epoch
    let guest = pre.instantiate_async(&mut store).await?;   // InstancePre built at admission
    let out = guest.call_handle(&mut store, &store.data().op_ctx(), input).await??;
    if out.len() > b.max_output_bytes { return Err(GuestError::OutputTooLarge); }
    Ok(out)                                     // store dropped => slot returned to pool
}
```

```tla
---------------------------- MODULE Activation ----------------------------
\* Sketch of §3.3. Model-check with 2 controllers, 3 generations.
EXTENDS Naturals
CONSTANTS Controllers, Gens, NoCtrl
VARIABLES fenceEpoch, holder, ctrlEpoch, head, headSeq, commits
vars == <<fenceEpoch, holder, ctrlEpoch, head, headSeq, commits>>

Init == /\ fenceEpoch = 0 /\ holder = NoCtrl /\ head = 0 /\ headSeq = 0
        /\ ctrlEpoch = [c \in Controllers |-> 0] /\ commits = {}

\* Lease expiry is modelled as any controller taking over at any time.
Acquire(c) == /\ holder /= c
              /\ fenceEpoch' = fenceEpoch + 1 /\ holder' = c
              /\ ctrlEpoch' = [ctrlEpoch EXCEPT ![c] = fenceEpoch + 1]
              /\ UNCHANGED <<head, headSeq, commits>>

\* The CAS succeeds only with the current epoch held by c.
Commit(c, g) == /\ holder = c /\ ctrlEpoch[c] = fenceEpoch
                /\ head' = g /\ headSeq' = headSeq + 1
                /\ commits' = commits \union {<<headSeq + 1, c, ctrlEpoch[c]>>}
                /\ UNCHANGED <<fenceEpoch, holder, ctrlEpoch>>

Next == \E c \in Controllers, g \in Gens : Acquire(c) \/ Commit(c, g)
Spec == Init /\ [][Next]_vars

UniqueSeq     == \A x, y \in commits : x[1] = y[1] => x = y            \* A1, A7
MonotoneEpoch == \A x, y \in commits : x[1] < y[1] => x[3] <= y[3]     \* A3
=============================================================================
```

```rust
// xtask/src/evidence.rs   (mirrors §17.1)
#[derive(serde::Serialize, serde::Deserialize)]
pub struct EvidenceRecord {
    pub schema: String,                 // "urn:kelson:evidence:v1"
    pub evidence_id: String,
    pub claim: String,                  // e.g. "V9-A3"
    pub status: Status,                 // V8 vocabulary only
    pub subject: Subject,
    pub inputs_closure_digest: Digest,  // staleness key
    pub environment: Environment,
    pub procedure: Procedure,
    pub results: Results,
    pub limitations: Vec<String>,
    pub produced_by: String,
    pub started_at: String,
    pub ended_at: String,
}
```

```rust
// xtask/src/sim.rs
pub fn run(scenario: &str, seeds: std::ops::Range<u64>) -> anyhow::Result<SimReport> {
    let mut report = SimReport::new(scenario);
    for seed in seeds {
        let a = run_once(scenario, seed)?;
        let b = run_once(scenario, seed)?;              // determinism is tested (§4.2)
        if a.trace_hash != b.trace_hash { report.non_deterministic.push(seed); continue; }
        if let Some(v) = a.violation { report.failures.push(Failure { seed, violation: v, trace: a.trace }); }
    }
    Ok(report)                                          // written as an evidence record
}

fn run_once(scenario: &str, seed: u64) -> anyhow::Result<RunOutcome> {
    let mut sim = turmoil::Builder::new()
        .rng_seed(seed)
        .simulation_duration(Duration::from_secs(300))
        .build();
    let oracle = scenarios::install(&mut sim, scenario, seed);  // controllers, nodes, fake_db, nemesis
    while !sim.step()? { oracle.check(&sim)?; }                  // invariants checked every step
    Ok(oracle.finish())
}
```

```yaml
# .github/workflows/pr.yml  (shape; runner labels and versions are placeholders)
name: pr
on: pull_request
jobs:
  fitness:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@<pinned-sha>
      - run: cargo metadata --locked --format-version 1 > meta.json
      - run: cargo xtask fitness --all --fixtures        # F1-F8, F11, F13, F15, F16
      - run: cargo clippy --workspace --all-targets --locked -- -D warnings
      - run: cargo deny check && cargo vet --locked
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@<pinned-sha>
      - run: cargo nextest run --workspace --locked
      - run: cargo test -p conformance-public-api        # trybuild compile-fail
  postgres-isolation:
    runs-on: ubuntu-latest
    services: { postgres: { image: "postgres:<pinned>", ports: ["5432:5432"] } }
    steps:
      - uses: actions/checkout@<pinned-sha>
      - run: cargo xtask db migrate --role eghil_migrator
      - run: cargo xtask db catalog-proof                # F9, must return zero rows
      - run: cargo nextest run -p adapters --features leak-probe --run-ignored all
  simulation:
    if: contains(github.event.pull_request.labels.*.name, 'risk:R3')
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@<pinned-sha>
      - run: cargo xtask sim --scenario activation --seeds 0..500
      - run: cargo xtask sim --scenario durable    --seeds 0..500
  instruction-count:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@<pinned-sha>
      - run: cargo xtask bench --lane instructions --compare origin/main
```

## Appendix D. Generated application and an end-to-end handler

The V9 machinery is meant to be nearly invisible to application developers: facade extractors supply the principal, tenant scope and operation context, and the only authority code a developer writes is one `authorize` call whose result the repository demands. This appendix shows what `kelson new orders --profile saas` should produce.

### D.1 Generated structure

```text
orders/
├── Cargo.toml                 # keel = { version = "1", features = ["postgres", "saas"] } only
├── keel.toml                  # app id, profile, cell placement hints
├── application.toml           # modules, route priorities, job kinds
├── policies/
│   ├── orders.cedar           # app policies; platform tenant forbid is inherited, not editable
│   └── golden/orders.json     # expected allow/deny cases (§5.2)
├── migrations/postgres/
│   └── 0001_orders.sql        # from `kelson generate migration --tenant-table orders`
├── src/
│   ├── main.rs                # boot only: keel::App::from_config()?.run().await
│   ├── app.rs                 # module registration, AppState
│   └── modules/orders/
│       ├── domain/order.rs    # invariants, state transitions
│       ├── application/close_order.rs
│       ├── ports/order_repo.rs
│       ├── adapters/pg_order_repo.rs
│       └── interface/http.rs
├── tests/
│   ├── unit/  integration/  contract/
│   └── isolation/             # generated cross-tenant negative tests per route
├── observability/slo.yaml     # starter SLO, owner field required
└── deploy/                    # Dockerfile, compose, cell manifest
```

### D.2 Route, use case and domain

```rust
// src/modules/orders/interface/http.rs
use keel::prelude::*;

pub fn routes() -> Router<AppState> {
    Router::new().route("/orders/{id}/close", post(close_order).priority(Priority::P1))
}

async fn close_order(
    op: Op,                        // OpCtx: pinned generation, deadline, cancellation, trace
    who: Authenticated,            // VerifiedPrincipal, minted by keel-identity
    tenant: Tenant,                // TenantScope, from verified membership
    idem: IdempotencyKey,          // required header for this route class
    Path(id): Path<OrderId>,
    State(app): State<AppState>,
) -> Result<Json<OrderView>, ApiError> {
    app.idempotent(&tenant, &who, "orders.close", idem, &id, || async {
        let mut tx = app.db.begin(&tenant, &op).await?;                         // TenantTx
        let order = app.orders.load(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
        let grant = app.authz.authorize::<Write, Order>(&who, &tenant, &order)?; // required below
        let closed = order.close(op.now())?;                                     // domain rule
        app.orders.update(&mut tx, &grant, &closed).await?;
        app.outbox.append(&mut tx, OrderClosed::from(&closed)).await?;           // same transaction
        tx.commit().await?;
        Ok(Json(OrderView::from(&closed)))
    }).await
}
```

```rust
// src/modules/orders/domain/order.rs
impl Order {
    pub fn close(self, at: MonoInstant) -> Result<Order, DomainError> {
        match self.status {
            Status::Open => Ok(Order { status: Status::Closed { at }, version: self.version, ..self }),
            _            => Err(DomainError::InvalidTransition { from: self.status.name(), to: "closed" }),
        }
    }
}
```

```cedar
// policies/orders.cedar
permit (principal in Role::"order-manager", action == Action::"order:close", resource is Order)
when   { resource.status == "open" };
```

### D.3 Generated isolation test

```rust
// tests/isolation/orders_close.rs
#[keel::test(postgres)]
async fn other_tenant_cannot_close(env: TestEnv) {
    let (a, b) = env.two_tenants().await;
    let order = env.seed_order(&a).await;
    let resp = env.as_user(&b.manager)
        .post(format!("/orders/{}/close", order.id))
        .idempotency_key("k1").send().await;
    assert_eq!(resp.status(), 404);            // concealed, not 403
    env.assert_unchanged(&a, order.id).await;  // read back as tenant A's runtime role
}
```

### D.4 What the developer never writes

| Concern | Where it lives |
| --- | --- |
| Tenant context, statement timeout, RLS | `TenantTx` and migration template (§6) |
| Idempotency ledger | `app.idempotent` (§7.3) |
| Outbox relay, inbox dedupe, ordering | Platform workers (§7) |
| Admission limits, deadlines, shedding | Runtime pipeline from route priority (§8) |
| Generation pinning | `Op` extractor (§3) |
| Telemetry and audit | Facade middleware (§13) |

If time-to-first-app or handler length grows beyond the V6 golden-path targets, the facade is wrong, not the developer (§19.1).
