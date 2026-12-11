# Generation swap / drain lane — EXT-004

**Lane:** the activation and fault-injection lane over the generation lifecycle.
**Row:** EXT-004 — *A module swap activates through the generation lifecycle and
drains, and failure keeps the previous module serving.*
**Report kind:** W21/W22 note. This is prose written by hand. It carries no
`Result:` line, and that is deliberate: `cargo xtask gate-bundle` only binds a
verdict a lane's own run wrote, so a note binds nothing and says so
(`GATE-BUNDLE-NO-VERDICT`).

**Verdict: NOT-RUN** — the lane was **not executed on this candidate**. There is
no running host with a live generation set, so nothing was activated, drained or
rolled back here. Nothing in this file is a measurement.

## What the row is actually asking

A swap has two halves and the row asks for both:

1. **Activate, then drain.** The new generation is published, traffic moves to
   it, and the old generation is retired only after its in-flight work drains.
   A swap that publishes and immediately drops the previous generation is a
   correctness bug wearing a throughput improvement's clothes.
2. **Failure keeps the previous generation serving.** If the candidate fails
   activation — a refused manifest, a failed boot of the new module — the old
   generation must still be answering. The lane injects that failure rather than
   waiting for one.

The retirement bookkeeping is the part that usually rots: the live generation
set is host state, and a promote that rewrites the pin map without recording
which generation it retired leaves the next reader guessing.

## Why it is not run here

| Requirement | Present on this candidate? |
| --- | --- |
| A booted host holding a live generation set | No |
| A second generation to activate | No — nothing is staged |
| Fault injection into the activation path | No — the lane owns it and did not run |
| A load generator to observe the drain | No |

A drain is only observable under concurrent traffic. Without traffic the lane
can assert "activation returned Ok" and nothing about the half of the row that
matters.

## What a green run would have to leave behind

- the activation, with the generation id it published;
- the drain window: traffic still served by the old generation, then its
  retirement;
- the injected-failure run, showing the previous generation never stopped
  serving and the failure surfaced by name;
- the pin map before and after, so the retirement is re-derivable.

Until those are recorded, EXT-004 stays unproven. Re-run the lane; do not edit
this file into a pass.
