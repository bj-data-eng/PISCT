# P03/I03/S01/C01/T02 Lifecycle And Replanning Scenarios

## 01. Objective

Prove the corrected authoring, immediate review, accepted dependency, correction,
and reviewed replanning behavior through raw MCP.

## 02. Work

- Author and publish a new project from an unpublished basis.
- Run two dependent tasks through implementation, immediate task review,
  acceptance, and dependent eligibility.
- Cover returned worker and reviewer generations and correction cascades.
- Publish, return, accept, and recover candidate planning snapshots.
- Assert selective invalidation, unaffected preservation, new-task seeding,
  stale-envelope rejection, and restart equivalence.
- Assert every rejected mutation leaves public state and cursor unchanged.

## 03. Acceptance

1. The historical batch-review defect fails the scenario.
2. A completed but unreviewed dependency cannot unlock its dependent.
3. A returned candidate planning review changes no accepted execution state.
4. Candidate acceptance invalidates exactly affected work and dependent closure.
5. Old generations and contexts fail closed.
6. Restart selects the same next action.

## 04. Evidence

Retain compact traces for each accepted and rejected step and exact rerun filters
for the fast two-task and comprehensive replanning cases.
