---
name: holistic-review
description: Review one PISCT holistic-review assignment's complete cycle, initiative, or project implementation boundary as a composed read-only result.
---

# PISCT Holistic Review

For semantic profile `pisct-holistic-reviewer`, load
`../workflow/references/review-protocol.md` and follow it for the supplied
boundary-review path. Use `$pisct:testing` when behavior or
test evidence is in scope, then apply this rubric. The reviewer must also be
independent from every task and adjudication review in the
boundary.

Return `accepted` only when all applicable items pass without blocking findings:

1. The complete boundary satisfies its selected objective, acceptance, and
   planning contract without claiming later work.
2. Task or child results compose without gaps, contradictions, duplicate
   interpretation, missed call sites, or lifecycle/ordering defects.
3. Repository/component ownership, dependency direction, adapters, typed
   boundaries, and host independence are preserved or improved.
4. Phases, identities, units, symbolic values, conversions, transitions, errors,
   commands, and capabilities remain coherent across changed modules.
5. Surrounding callers, features, fakes, examples, integrations, and public
   contracts do not regress.
6. Final APIs, names, documentation, errors, defaults, examples, feature flags,
   and compatibility classification are intentional.
7. Tests cover behavior and integration; the command/feature matrix is
   sufficient; generators and artifacts are current.
8. The boundary adds no avoidable coupling, dependency sink, cycle risk,
   unjustified dependency, or coordination burden.
9. Repository-wide evidence and the complete range contain no safety violation,
   test weakening, generated hand-edit, policy bypass, PISCT-owned unsafe, failed
   Required Clippy, or uninspected applicable Advisory marker.
10. Commits and the final diff contain only intentional boundary work matching
    the selected immutable planning revisions.

For instruction systems, trace discovery, role/rubric routing, process and
commit execution, recovery, and closure as one composed result. Check that
removing or relocating guidance preserves its decisions, not just its wording.

For an explicitly scoped integration repository, prove source candidates were
published/read back and remain fetchable at their exact identities. Verify
dependency pointers, authorized rewinds, owned adapters, real composition and
failure tests, public compatibility and reproducible generated output. Reject
unrelated source edits or pointer churn. Task review and this boundary review
provide the gates; do not invent an extra integration-review action.

Even a one-task cycle receives distinct task and holistic reviews. Sequences
are covered by candidate planning review, never another code-review level.
