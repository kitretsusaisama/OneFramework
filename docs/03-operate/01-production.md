# Production readiness

A checklist you can actually run, not a vibe. Each item names where it is
enforced.

## 1. Environment

- [ ] `Environment` is `Prod` (or `Staging` for the dress rehearsal).
- [ ] `requires_durable_database()` is true, so an unreachable database **fails
      the host** instead of falling back to in-memory.
      Source: `platform/keel-configuration/src/lib.rs`.
- [ ] No code path sets the environment from a request.

## 2. Secrets

- [ ] Every required secret is present — boot asserts it and will refuse to
      start otherwise.
- [ ] Secrets are supplied by the secrets provider, not baked into an image or
      a committed file.
- [ ] Redaction is on, so logs cannot leak them.
- [ ] For a worker host: the Ed25519 context-attestation key and the replay
      database URL are present. In Staging/Prod, **every process-local fallback
      is refused** — a worker with no shared replay store will not start.

## 3. Identity and tenancy

- [ ] The tenant resolver is the real one (session/credential/signed context),
      not a dev fallback.
- [ ] No "default tenant" is configured in Prod.
- [ ] The authorization hydrator is configured — Prod/staging start with
      **empty** capability snapshots until durable per-principal grants are
      provisioned, so a tenant with no grants is denied (correctly, but you must
      know it).

## 4. Data

- [ ] The backend is reachable and the connection pool is sized.
- [ ] Platform migrations are current.
- [ ] Every tenant schema is at its expected migration prefix — a tenant below
      its module's contiguous prefix will refuse.
- [ ] Row-level security is in sync (`cargo xtask rls-sync`).
- [ ] The outbox pump is running (`kelson-worker` or your equivalent).

## 5. Runtime

- [ ] A runtime generation is pinned and live (`kelson generation:list`).
- [ ] The pin was intentional; a rollout is how you change it.
- [ ] Every tenant-facing data-plane repository, worker, cache, event, storage,
      search and replica path is bound to the authenticated tenant-pool
      registry. The demo host **refuses to boot in Staging/Prod** otherwise.

## 6. Admission and limits

- [ ] A per-tenant in-flight budget is set; exceeding it yields `429`, not a
      denial.
- [ ] Timeouts are set per operation (`ExecutionPlan::timeout_secs`).
- [ ] Rate limits are configured at the edge where relevant.

## 7. Observability

- [ ] Traces propagate (W3C traceparent).
- [ ] Metrics are exposed and scraped.
- [ ] Audit is on for the operations that require it (the plan says which).
- [ ] An alert exists for: auth denials spiking, `DB_ERROR` spiking, outbox lag
      growing, generation pin changes.

## 8. Release integrity

- [ ] You deployed a signed release verified by `install/install.sh` (or
      `kelson release verify <manifest>`).
- [ ] Provenance was required, not skipped.
- [ ] `cargo xtask install-verify` passes for the artifact you shipped.

## 9. The five-minute smoke test

```bash
kelson doctor
kelson check
kelson route:list            # the routes you expect
kelson generation:list       # the generation you pinned
kelson migrate:status        # no pending platform migrations
```

Then, against the running host:

```bash
curl -f http://localhost:<port>/healthz
curl -f http://localhost:<port>/readyz
```

A host that reports ready but has empty snapshots will serve `403` for every
tenant-plane call — that is the correct posture, not a bug. Provision grants
before declaring success.

## What "ready" does not mean

- It does not mean every tenant has grants.
- It does not mean the outbox is drained.
- It does not mean a rollout finished.

Check [`kelson rollout:status`](02-deployment.md) and the outbox lag for those.
