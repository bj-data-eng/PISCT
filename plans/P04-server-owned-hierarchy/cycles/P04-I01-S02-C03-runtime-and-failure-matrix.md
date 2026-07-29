# P04/I01/S02/C03 Runtime And Failure Matrix

## 01. Outcome

Prove shared-database workspace isolation, exact replay, complete private
transaction interruption behavior, public crash recovery, and bounded
multi-process convergence.

## 02. Basis

The cycle begins only after clean holistic acceptance of
`P04/I01/S02/C02`. Public reads and recovery states required by crash scenarios
must already be present and covered.

## 03. Tasks

1. `T01` owns workspace, repository, worktree, same-code, revision, replay,
   alias, purge-isolation, restart, and dashboard-selector topology.
2. `T02` owns the finite normalized mutation-procedure wrapper, private
   interruption points, exhaustive catalogs, focused rollback/commit predicates,
   and replay-equivalence tests.
3. `T03` owns public pre-observation and committed-but-unacknowledged recovery,
   two/three/seventeen-process shared runtime, leader loss, contention, session
   limits, and cleanup.

## 04. Constraints

Private failpoints exist only under `#[cfg(test)]`. No MCP schema, public crate
surface, hidden tool, environment switch, or dashboard route exposes them.
Concurrency assertions target serializable outcomes and protocol events, never
scheduler timing or arbitrary sleeps.

## 05. Acceptance

1. Same canonical path values in different workspaces never cross in one shared
   runtime.
2. Replay validates all declared event predicates and preserves normalized
   public state.
3. Every normalized write procedure and interruption point is cataloged
   mechanically.
4. Each documented public recovery workflow converges on exactly one semantic
   effect before and after response observation.
5. Two, three, and seventeen processes share one service generation, recover
   from leader loss, and leave no process, listener, runtime, or database
   residue.

## 06. Completion

After three accepted task reviews, a fresh holistic review proves the complete
runtime and failure matrix before consolidation.
