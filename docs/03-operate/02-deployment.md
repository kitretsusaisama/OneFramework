# Deployment and rollouts

Kelson deploys **generations**, not in-place edits. A generation is a pinned
snapshot of the runtime's configuration, module set and feature state. A rollout
swaps which generation is live; it does not mutate the one running.

## The model

```
         candidate generation
                │ validate
                ▼
      activation journal records the decision
                │
                ▼
   live generation swaps (incumbent keeps serving until done)
                │
                ▼
         incumbent drains
```

| Concept | Crate | Meaning |
|---|---|---|
| Generation | `keel-runtime-data-plane` | The pinned `RuntimeSnapshot` |
| Activation | `keel-runtime-control` | The journal and candidate validation |
| Release | `crates/release` | Manifests, signatures, provenance |
| Deployment | `keel-deployment` | Promotion states and the build matrix |

## Commands

| Command | Shows / does |
|---|---|
| `kelson generation:list` | The generations and which is live |
| `kelson rollout:status` | The current rollout's state |
| `kelson rollout:rollback <env>` | Roll a named environment back |
| `kelson release:inspect <manifest>` | Inspect a release manifest before shipping |
| `kelson release verify <install-manifest.json>` | Verify integrity |
| `kelson verify` | Verify the deployed artifact |

## The rules a rollout follows

1. **A candidate is validated before it can become live.** An invalid candidate
   never displaces the incumbent.
2. **The incumbent keeps serving until the swap completes.** A failed activation
   leaves the incumbent intact — this is tested with every production fault the
   platform knows about.
3. **A drain has a ceiling.** If a generation does not drain in time, the expiry
   is **logged**, not treated as a failed activation. The new generation is live;
   the old one is retired on the next pass.
4. **Rollback is a rollout of the pinned previous generation**, not a code
   revert. It does not need a rebuild.

## Rolling out a module change

A module's `module.toml` is part of the generation. Changing a capability, a
route or a profile is a generation change:

```bash
kelson check                 # the manifest compiles
kelson route:list            # the routes are what you expect
kelson generation:list       # know what is live before you touch it
# deploy the new generation through your normal release path
kelson rollout:status
```

A per-tenant module activation (`module.<name>`) is **not** a deployment — it is
a grant. See [security operations](05-security-operations.md).

## Migrations during a rollout

Order matters:

1. Apply **platform** migrations (additive, compatible with both generations).
2. Apply **tenant** migrations to the tenants that will receive the generation.
3. Roll out the generation.
4. Remove old code paths in a later release.

A tenant below its module's contiguous migration prefix refuses to run — this is
intentional, so a release cannot serve against a schema it does not understand.

```bash
kelson migrate:status        # pending platform migrations
kelson migrate:rollback      # roll back the last batch (if needed)
```

## What can go wrong, and what happens

| Fault | Behaviour |
|---|---|
| Candidate fails validation | Refused; incumbent continues |
| Activation error | Incumbent serves (fail-closed to the known-good) |
| Drain ceiling expires | Logged; old generation retired next pass |
| Bad migration | Tenant below prefix refuses to serve that module |
| Release signature invalid | Installer refuses the artifact |

None of these silently "succeed with the wrong thing".
