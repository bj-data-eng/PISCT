# P04/I01/S01/C01/T02 Candidate Planning Eligibility

## 01. Outcome

Integrate allocated hierarchy children with active planning so their durable
paths cannot produce implementation work before clean replacement planning
review and promotion.

## 02. Dependency

Accepted `P04/I01/S01/C01/T01`, including its immediate task review.

## 03. RED Evidence

Prove that a child allocated during implementation can currently become
eligible too early or lacks deterministic rejection, archive, invalidation, and
resumption semantics.

## 04. Work

Own `src/coordination/lifecycle.rs`, lifecycle-facing portions of
`planning_store.rs`, prompt/action derivation needed for candidate entities, and
focused lifecycle and planning tests. Do not change the public MCP request
inventory.

Model stable allocated candidate paths, replacement snapshot review, promotion,
rejection, archival, exact affected-assignment invalidation, dependency closure,
and interruption/resumption.

## 05. Acceptance

1. Initial project creation produces only its initial authoring lifecycle after
   `coordinator_start`.
2. Active-work child creation changes only candidate planning.
3. No worker action for candidate work is eligible before clean planning review
   and promotion.
4. Rejection and archival preserve path and allocation history.
5. Promotion seeds new actions and invalidates only affected active assignments
   and dependency closure.
6. Returned, interrupted, and restarted planning resumes deterministically.
7. A completed but unreviewed dependency never unlocks a dependent.

## 06. Evidence

Run focused lifecycle, replanning, invalidation, dependency, restart, and action
selection tests, then accepted-tree formatting, Rust tests, and Required Clippy.

## 07. Commit

Commit only candidate planning and lifecycle eligibility behavior with focused
evidence.
