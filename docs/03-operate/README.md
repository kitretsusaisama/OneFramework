# Operate — deploying, running and recovering

Read [running it in production](01-production.md) first. The rest are
reference-by-task.

| File | When you need it |
|---|---|
| [Production readiness](01-production.md) | Before you take traffic |
| [Deployment and rollouts](02-deployment.md) | Shipping a new generation |
| [Observability](03-observability.md) | Understanding what the system is doing |
| [Recovery and runbooks](04-recovery.md) | Something is wrong right now |
| [Security operations](05-security-operations.md) | Keys, trust, secrets, audits |

## The operating principles

1. **Fail closed, never open.** Every subsystem refuses rather than guesses.
   If a doc tells you to disable a check to "get it running", the check is the
   thing protecting you.
2. **One generation at a time.** Runtime state is a pinned
   `RuntimeSnapshot`. A rollout swaps generations; it does not mutate a live
   one.
3. **Evidence over assertion.** The platform emits audit, audit hash-chains and
   provenance. "It looks healthy" is not a status.
4. **Staging is the dress rehearsal.** Staging and production share the durable
   posture (no volatile fallback). If it works in dev but not staging, the
   difference is usually a secret or a database that was silently in-memory in
   dev.

## The three status questions

Whatever you are debugging, answer these first:

```bash
kelson doctor              # is this host configured correctly?
kelson config:show         # what configuration did it resolve?
kelson generation:list     # which runtime generation is live?
```

Most incidents reduce to one of: an identity that cannot resolve, a generation
that pinned something unexpected, or a backend that is unreachable.
