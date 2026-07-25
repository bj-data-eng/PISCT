# P01 Task Reopening And Cycle Closure Directive

## 1 Required Outcome

Replace terminal task completion and derived cycle sealing with an explicit,
auditable lifecycle:

1. A coordinator can reopen one completed task to pending with a required
   reason and one immutable `TaskReopened` event.
2. Reopening atomically returns every active, transitively dependent completed
   task to pending.
3. A coordinator can append a task to an open cycle after its current tasks are
   complete.
4. Reopening or appending work invalidates the cycle's current holistic-review
   verdict without deleting that verdict or any earlier event or Git
   attribution.
5. Only an explicitly closed cycle is immutable. Closure records the exact
   clean-reviewed commit after publication; later work uses another cycle.

## 2 Boundary

The `surgeist-agent` crate owns the runtime model, MCP commands, event ledger,
Turso projection, replay, compact and JSON reads, dashboard representation,
tests, README, and bundled skills required by clause `1`.

No cloud persistence, lease or worker identity, direct database editing,
history deletion, compatibility alias, dependency, CI, hook, root integration,
or sibling-crate change is authorized.

## 3 Required Evidence

The implementation must prove:

1. reopen, transitive invalidation, review invalidation, append-after-complete,
   closure, and closed-cycle rejection through the public MCP/store behavior;
2. schema migration and full ledger replay preserve existing work;
3. prior events and Git attribution remain unchanged;
4. compact reads, JSON reads, and the dashboard distinguish complete,
   reviewed, invalidated, and closed states;
5. server instructions and focused skills prescribe the same transition order;
   and
6. all repository verification gates are clean without lint exceptions or
   executable `unsafe`.
