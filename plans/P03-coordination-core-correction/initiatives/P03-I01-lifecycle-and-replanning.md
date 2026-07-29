# P03/I01 Lifecycle And Replanning

## 01. Objective

Model task execution, task review, planning revision, and initial authoring as
one coherent replayable lifecycle.

## 02. Task Execution Model

Implementation and task review form one project execution phase. Completing an
implementation creates its task-review action without advancing the project to
a separate batch-review phase. Task review has deterministic priority over any
new implementation checkout.

Review acceptance marks the matching implementation accepted. Dependency
eligibility requires that accepted state; completion alone is insufficient.
Only when every implementation and its review are accepted may the project
advance to holistic cycle review.

## 03. Planning Revision Model

Publishing a changed complete planning snapshot during an active lifecycle
creates a fresh planning-review action bound to that exact snapshot. The plane
records the interrupted stage and invalidates active or completed actions only
when their frozen revision or dependency inputs changed.

Unchanged accepted actions and their Git evidence remain authoritative. A
checked-out action whose planning inputs changed becomes stale and releases its
worktree reservation through the modeled transition. Accepting the revised
snapshot resumes the interrupted stage and derives fresh actions only for
invalidated or newly added work.

The publish, invalidation, review creation, and interrupted-stage record must be
failure-atomic and replayable.

## 04. Initial Authoring

A new project starts with an unpublished planning basis. Its coordinator author
prompt may contain no planning sections and must still compile from the project
path, repository basis, accepted checks, and generic authoring objective.

After the coordinator creates documents and publishes the first complete
snapshot, the original author assignment may submit against that replacement
snapshot. All later roles require immutable selected revisions.

## 05. Scope

Change the lifecycle owner, prompt compiler, event payloads, projections, and
focused tests required for these semantics. Preserve canonical PISCT addressing.

Repository-wide namespace generalization, reviewed candidate promotion,
agent-facing observability, plugin installation authority, and the black-box
MCP harness are owned by `P03/I02` and `P03/I03`.

## 06. Acceptance

1. Two dependent tasks execute as implement, review, accept, then dependent
   implement.
2. Independent pending work cannot displace a newly created task review.
3. A returned or corrected task repeats review before dependent work unlocks.
4. Replanning changes only affected prompt generations and review evidence.
5. New tasks introduced by revised planning receive fresh implementation
   actions in canonical order.
6. Unchanged accepted task spans survive replanning byte-for-byte.
7. Initial authoring compiles without a published revision.
8. Every allowed and rejected transition has focused replay coverage.
