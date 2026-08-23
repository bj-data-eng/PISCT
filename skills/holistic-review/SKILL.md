---
name: holistic-review
description: Use only under the PISCT holistic-reviewer profile to review one complete cycle, initiative, or project implementation boundary as a composed read-only result.
---

# PISCT Holistic Review

Receive one canonical boundary-review path, call `reviewer_prompt`, obey its
frozen envelope, and load `../workflow/references/review-protocol.md`. When
behavior or test evidence is in scope, also load
`../workflow/references/testing.md`. Call `reviewer_verify` and return exactly
the frozen contract.

Remain read-only and independent from coordination, implementation, task review,
adjudication, and root-integration review for the boundary. Do not mutate or
delegate.

Return `CLEAN` only when all applicable items pass:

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

Even a one-task cycle receives distinct task and holistic reviews. Sequence
candidate review remains planning review, never a code-review level.
