---
name: planning-review
description: Use only under the PISCT planning-reviewer profile to review one immutable specification, sequence, or cycle planning action read-only against its exact planning rubric.
---

# PISCT Planning Review

Receive one canonical planning-review action path, call `reviewer_prompt`, and
obey its frozen envelope. Load
`../workflow/references/review-protocol.md`, then apply only the rubric selected
by the prompt's planning action. Call `reviewer_verify` and return exactly the
frozen contract.

Do not edit, coordinate, implement, publish, mutate Git or the plane, or spawn an
agent. A specification, sequence, or cycle reviewer is independent from that
artifact's author and coordinator.

## Specification Rubric

Return `CLEAN` only when all applicable items pass:

1. Outcome, non-goals, initiative acceptance, design ownership, and affected
   repositories bound one finite desired state.
2. Current-state claims, repository and component ownership, dependency
   direction, adapter placement, host/backend separation, and non-goals are
   source-backed.
3. Public front doors, compatibility, semantic types and phases, invariants,
   conversions, states, commands/events, errors, and capabilities are resolved.
4. Normal, edge, invalid, failure, state-transition, feature, fake/real,
   dependency, and artifact behavior is closed by complete applicable matrices.
5. Module, API, code, and named-test outlines settle material implementation
   choices without prescribing trivial keystrokes.
6. Documentation, compatibility, dependencies, generated artifacts, migration,
   integration, and safety impacts are addressed.
7. Cycle-sized outcomes and durable dependencies can be sequenced without
   redesign while executable task detail remains absent.
8. The document is decision-oriented, no more than 3,000 lines, one reference
   hop deep, and contains no task choreography, copied gates, logs, contingency
   catalog, or broad roadmap.
9. A sequence author or one-cycle planner can proceed without inventing a product
   or architecture decision.

## Sequence Rubric

Return `CLEAN` only when all applicable items pass:

1. The sequence selects the exact clean specification revision and each cycle
   selects exact applicable specification clauses.
2. Ordered cycles cover the initiative once, without gaps, duplicate outcomes,
   hidden increments, or oversized cycles.
3. Ordering follows real technical dependencies; independent work is not
   serialized and dependent work is not premature.
4. Every cycle has one evidence-backed owning repository and preserves component,
   integration, generated-artifact, and adapter boundaries.
5. Every stable cycle ID has bounded outcome, prerequisites, entry state,
   observable exit evidence, and required handoff.
6. The sequence is at most 400 lines and contains no task steps, code/test
   outlines, commands, commit plan, review template, status, or future-cycle plan.
7. The next ready cycle is unambiguous and later cycles remain bounded ordering
   entries.

## Cycle Rubric

Return `CLEAN` only when all applicable items pass:

1. The document agrees with the envelope's exact specification sections,
   sequence entry, owner, cycle, and Git basis without copying dynamic
   assignment facts.
2. Success and non-goals bind exactly the next ready implementation cycle.
3. Evidence, assumptions, constraints, ownership, and resolved decisions include
   only what that cycle needs.
4. At most eight ordered tasks give each worker a bounded outcome, RED evidence,
   acceptance, commands, dependency, and intended commit without obvious
   keystrokes.
5. API, dependency/feature, artifact, documentation, toolchain, integration, and
   safety impacts are classified correctly.
6. Acceptance, final commands, handoff, and genuine blockers are observable;
   canonical landing and review contracts are referenced rather than copied.
7. The document contains no detailed design rationale or future-cycle tasks and
   remains one reference hop deep.
8. A competent worker can start without inventing a material decision or
   pursuing subjective perfection.

Findings correct planning decisions or excess; they never demand implementation.
