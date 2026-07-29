# P04/I01/S02/C03/T01 Workspace Revision Replay And Topology

## 01. Outcome

Prove canonical repository/workspace isolation, equal-path revision isolation,
multi-project and multi-worktree behavior, complete replay, restart, purge
isolation, and dashboard selectors in one shared runtime.

## 02. Dependency

Clean holistic acceptance of `P04/I01/S02/C02`.

## 03. RED Evidence

Replace the insufficient same-code test that uses separate databases with one
shared-database case. Add failures for repository basename identity, path alias,
missing/malformed/ambiguous metadata, non-Git caller, wrong worktree, revision
collision, parent replay mismatch, purge leakage, selector ambiguity, and
normalized restart divergence.

## 04. Work

Own workspace/topology/revision/replay scenario files, multi-repository and
linked-worktree fixtures, dashboard selector assertions, coverage links, and
focused private replay tests needed to prove predicates unavailable through
public reads.

## 05. Acceptance

1. Two independent repositories may each own `P01` in one shared database
   without entity, revision, cursor, assignment, finding, Git, or dashboard
   leakage.
2. Multiple projects in one workspace and repository remain distinct.
3. Linked worktrees share repository identity but retain reservation isolation.
4. Exact canonical path aliases converge; basename and malformed/non-Git
   metadata do not become identity.
5. Equal revision paths remain independently readable by workspace.
6. Replay validates every event's workspace, textual path, internal entity, and
   exact parent correspondence.
7. Purging one workspace does not change another and a new incarnation rejects
   stale intents.
8. Restart/replay preserves normalized public state and exact dashboard
   workspace/project/path selectors.

## 06. Evidence

Run shared-database topology/revision/replay scenarios, focused replay tests,
restart comparisons, dashboard selector tests, comprehensive conformance,
coverage meta-tests, and accepted Rust/Node gates.

## 07. Commit

Commit only workspace/topology/revision/replay/dashboard-selector test evidence
and any narrowly required correctness fix discovered by RED. Any production fix
must remain within this task's stated invariant scope.
