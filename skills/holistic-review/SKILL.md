---
name: holistic-review
description: Independently review a caller-selected complete implementation boundary as one composed result. Use after contributing work is assembled to find cross-unit gaps, regressions, and contract drift without requiring a particular project hierarchy or review cadence.
---

# Holistic Implementation Review

Load [the neutral review protocol](../coordination/references/review-protocol.md)
directly. Review the caller-selected complete boundary—such as a release,
milestone, cycle, initiative, project, or another composed result—against its
supplied objective, planning or design contract, source basis, and acceptance
evidence. Use `$pisct:testing` when behavior or test evidence is in scope.

The reviewer must be independent from implementation and from every contributing
focused review or adjudication included in the boundary. Prior findings and
verdicts are evidence to inspect, never conclusions to inherit. The caller chooses
whether and when holistic review is required; do not invent another review level.

Return `accepted` only when every applicable item has sufficient evidence and no
blocking finding:

1. The complete boundary satisfies its selected objective, acceptance, and
   planning or design contract without claiming later work.
2. Contributing results compose without gaps, contradictions, duplicate
   interpretation, missed call sites, or lifecycle and ordering defects.
3. Repository and component ownership, dependency direction, adapters, typed
   boundaries, and host independence are preserved or improved.
4. Phases, identities, units, symbolic values, conversions, transitions, errors,
   commands, and capabilities remain coherent across changed modules.
5. Surrounding callers, features, fakes, examples, integrations, and public
   contracts do not regress.
6. Final APIs, names, documentation, errors, defaults, examples, feature flags,
   and compatibility classification are intentional.
7. Tests cover behavior and integration; the command and feature matrix is
   sufficient; generators and artifacts are current.
8. The boundary adds no avoidable coupling, dependency sink, cycle risk,
   unjustified dependency, or coordination burden.
9. Repository-wide evidence and the complete range contain no safety violation,
   test weakening, generated hand-edit, policy bypass, PISCT-governed unsafe, failed
   Required Clippy, or uninspected applicable Advisory marker.
10. Commits and the final diff contain only intentional boundary work matching
    the supplied planning or design basis.

For instruction systems, trace discovery, role and rubric routing, process and
commit execution, recovery, and closure as one composed result. Check that
removing or relocating guidance preserves its decisions, not merely its wording.

For an explicitly scoped integration repository, prove source candidates were
published and read back when publication is part of the supplied basis, and that
they remain fetchable at their exact identities. Verify dependency pointers,
authorized rewinds, owned adapters, real composition and failure tests, public
compatibility, and reproducible generated output. Reject unrelated source edits
or pointer churn. Do not invent a separate integration review merely because the
boundary includes integration work.

Return the self-contained neutral report required by the shared protocol.
