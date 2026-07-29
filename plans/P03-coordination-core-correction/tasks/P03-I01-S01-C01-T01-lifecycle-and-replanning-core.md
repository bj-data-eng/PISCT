# P03/I01/S01/C01/T01 Lifecycle And Replanning Core

## 01. Objective

Implement the corrected task-review, dependency, replanning, and initial
authoring state machine.

## 02. Work

- Treat implementation and its task review as one execution phase while
  preserving `task_review` as the review assignment stage.
- Select each newly created task review before any new implementation.
- Accept an implementation only through acceptance of its matching review.
- Unlock dependencies only from accepted implementation state.
- Advance directly from execution to holistic cycle review after every task and
  review is accepted.
- Publish changed planning snapshots through one failure-atomic replanning
  transition that records the interrupted stage.
- Compare frozen revision and dependency inputs, invalidate only affected
  actions and findings, release stale reservations, and preserve unaffected
  accepted Git evidence.
- Resume the interrupted stage after revised planning review, seeding fresh or
  newly introduced actions from the accepted snapshot.
- Compile an initial coordinator author prompt from an unpublished basis without
  weakening immutable revision requirements for any other role.
- Keep all transitions typed, replayable, and free of process-global mutable
  state.

## 03. Acceptance

1. `T01 complete -> T01 review -> T01 accepted -> T02 eligible` is enforced.
2. Completing every implementation before review is impossible through
   `coordinator_next`.
3. Corrected work invalidates its prior review and blocks dependents until the
   replacement review is accepted.
4. A changed task document invalidates that task and recursive review evidence
   but preserves unrelated accepted tasks.
5. A changed ancestor section invalidates exactly the prompts that selected it.
6. A newly added task appears after revised planning acceptance without
   recreating existing cycles or tasks.
7. Interrupted replanning either commits completely or leaves the prior
   lifecycle unchanged.
8. A brand-new project can author and publish its first snapshot through the
   normal coordinator flow.
9. Projection rebuild is byte-equivalent and all owned Rust remains free of
   `unsafe`.

## 04. Evidence

Add focused RED/GREEN tests for selection order, accepted dependency gating,
correction loops, selective invalidation, new-task derivation, replanning
rollback, initial author prompting, stale contexts, and full replay before the
registered required checks.
