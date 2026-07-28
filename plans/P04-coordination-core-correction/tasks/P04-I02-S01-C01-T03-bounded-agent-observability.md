# P04/I02/S01/C01/T03 Bounded Agent Observability

## 01. Objective

Expose the exact bounded state agents need for review, next-action selection,
and lost-response recovery.

## 02. Work

- Add typed Git evidence for one hierarchy path with direct and recursive commit
  sets, repository basis, and bounded spans.
- Include the correct Git evidence in task and aggregate reviewer prompts.
- Extend coordinator status with accepted and candidate snapshot basis,
  reservations, findings, persisted required-gate bundle state, generated
  operation state, and publication recovery state.
- Permit a non-creating caller-workspace status read that reports registration,
  incarnation, cursor, and project paths.
- Expose dependency edges and selected snapshot basis in bounded planning
  readback.
- Add optional canonical focus to `dashboard_open`; reject ambiguous
  multi-project selection.
- Keep compact output materially smaller than complete JSON.

## 03. Acceptance

1. Task review returns only direct task commits and basis.
2. Cycle, initiative, and project review return recursive descendant evidence
   without unrelated workspace data.
3. Invalidated action spans are absent from current review evidence but remain
   in immutable audit history.
4. Every modeled correction and lost-response workflow has an observable prior
   and resulting state.
5. A status read never creates or recreates a workspace.
6. Dashboard URLs contain exact workspace, project, and path selectors.
7. Multiple projects without a requested focus never select the first project.

## 04. Evidence

Use real Git histories, direct and recursive paths, multiple projects and
workspaces, invalidation, verification readback, purge absence, interrupted
generation and publication, and dashboard ambiguity tests.
