# Registry refusal lane — EXT-005

**Lane:** the registry conformance lane over `eghil-registry`'s package and
plugin loaders, plus the attestation fixtures.
**Row:** EXT-005 — *The package registry refuses an artifact whose signature,
SBOM or attested capability set diverges from its manifest.*
**Report kind:** W21/W22 note. This is prose written by hand. It carries no
`Result:` line, and that is deliberate: `cargo xtask gate-bundle` only binds a
verdict a lane's own run wrote, so a note binds nothing and says so
(`GATE-BUNDLE-NO-VERDICT`).

**Verdict: NOT-RUN** — the lane was **not executed on this candidate**. No
registry is standing and no signed artifacts were produced here, so no divergence
was attempted. Nothing in this file is a measurement.

## What the row is actually asking

Three divergences, each of which must be a **refusal by name**, not a silent
acceptance:

1. **Signature.** An artifact whose signature does not verify against the trust
   root is refused, and a malformed trust root fails closed rather than being
   ignored.
2. **SBOM.** An artifact whose bill of materials is not the one the release
   attested is refused. The digest is derived from the shipped bytes, so
   re-writing an archive after attestation is a mismatch.
3. **Attested capability set.** A package that asks for a capability its
   attestation does not grant is refused — the capability set is checked against
   the manifest, not trusted from the artifact.

The three are deliberately separate tests. A single "the artifact is bad" test
would pass while any one of the three checks was missing.

## Why it is not run here

| Requirement | Present on this candidate? |
| --- | --- |
| A registry process to load into | No |
| A signed release directory with an SBOM and a provenance statement | No |
| A trust root and a deliberately forged counterpart | No |
| An attestation fixture carrying a divergent capability set | No — the fixture lane did not run |

The underlying checks exist as unit and integration tests in the tree, and they
are not a substitute for this row: the row asks about the *registry's* refusal
path, which is exercised only when there is a registry.

## What a green run would have to leave behind

- one accepted artifact, with the digests that admitted it;
- three refusals — bad signature, divergent SBOM, undeclared capability — each
  with the refusal's own name in the log;
- proof that nothing was written for a refused artifact: a registry that refuses
  and stores anyway has not refused.

Until those are recorded, EXT-005 stays unproven. Re-run the lane; do not edit
this file into a pass.
