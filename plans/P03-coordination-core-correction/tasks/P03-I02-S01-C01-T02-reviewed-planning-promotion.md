# P03/I02/S01/C01/T02 Reviewed Planning Promotion

## 01. Objective

Make active planning revisions candidates until planning review explicitly
accepts them.

## 02. Work

- Persist accepted and candidate snapshot identities separately.
- Publishing a candidate records the interrupted stage and creates one fresh
  planning-review action without invalidating accepted execution.
- Prevent new execution selection while candidate review is active.
- Returning the review removes the candidate and resumes the prior accepted
  basis unchanged.
- Accepting the review promotes the candidate and performs selective
  invalidation, dependent closure, reservation release, new-action seeding, and
  stage resumption in one failure-atomic transition.
- Reject stale candidate review results and nested candidate publication.
- Replay accepted, candidate, interrupted, invalidated, and resumed state
  exactly.

## 03. Acceptance

1. A rejected candidate leaves accepted assignments, generations, reservations,
   findings, and Git evidence byte-identical.
2. An accepted candidate invalidates only changed planning contexts and their
   dependent closure.
3. Newly introduced tasks appear only after candidate acceptance.
4. Existing roles cannot submit against a promoted incompatible basis.
5. A transaction failure changes neither core nor role projection.
6. Restart selects the same next action.

## 04. Evidence

Cover accepted and returned candidate reviews, unchanged and changed tasks,
ancestor changes, new tasks, stale review envelopes, nested publication,
rollback, reservation behavior, and replay.
