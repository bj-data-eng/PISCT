---
name: coordination
description: "Use for live Surgeist coordination-plane work: workspace discovery, hierarchy and queue reads, coordinator task checkout, check-in or reopening, cycle review and closure, specification revisions, Git attribution, timelines, handoffs, projects, and the local dashboard. Use history-import for retrospective bulk migration; do not load the full delivery workflow for a status or telemetry operation."
---

# Surgeist Coordination Plane

Operate the local `surgeist-telemetry` MCP server as the rebuildable execution
index for Surgeist work. This skill owns coordination-plane semantics; it does
not authorize product-code changes, review verdicts, Git publication, or direct
database access.

## Authority

- Canonical specifications, sequences, cycle plans, and one-task briefs own
  semantic intent, acceptance criteria, dependencies, and invalidation.
- The MCP projection owns current hierarchy, eligibility, checkouts, blockers,
  current cycle-review validity, explicit closure, handoffs, and deterministic
  next work.
- Administrative execution transitions change only the projection. They create
  no planning edit, semantic revision, or dedicated Git commit.
- The append-only event ledger is audit evidence. Agents never replay it to
  reconstruct current state.
- Git owns commits, ancestry, ranges, diffs, and repository truth.
- Only the active coordinator mutates the plane. Workers and reviewers are
  read-only and return evidence to the coordinator.
- Use MCP tools exclusively. Never query, edit, migrate, or repair the Turso
  file directly.

If the plane is required for tracked work and its tools are unavailable, return
a missing-tooling blocker. Do not substitute plan checkboxes, chat history, or
an ad hoc ledger.

## Identity And Hierarchy

The hierarchy is:

```text
Workspace -> Project -> Initiative -> Sequence -> Cycle -> Task
```

- A workspace is a storage and concurrency partition.
- A project is one autonomous root or leaf repository. Root is a peer project
  until a root-owned integration cycle begins.
- Every initiative has at least one sequence entity, including a one-cycle
  initiative with no separate sequence document.
- Address hierarchy entities only by their complete canonical path:
  `P01`, `P01/I01`, `P01/I01/S01`, `P01/I01/S01/C01`, or
  `P01/I01/S01/C01/T01`. Never ask for, carry, or expose internal hierarchy
  UUIDs.
- Address immutable specification revisions only by a terminal version path:
  `P01/V01` or `P01/I01/V01`. Do not use `@`, a separate revision selector,
  or a partial code.
- Each numeric code is its ordinal. Use at least two digits, preserve canonical
  leading zeroes, and allow gaps. Derived order is
  `(project, initiative, sequence, cycle, task)` numeric path order.
- `update_entity` may move an entity only to an unused path of the same kind
  under the same parent. The new path changes its code and order without
  renumbering siblings or replacing its lifecycle history.
- `workspace_id` names the target partition. `actor_workspace_id` names the
  stable source crate/workspace domain performing the coordinator write and
  defaults to `workspace_id` when omitted.
- A cross-domain coordinator writes to the target workspace and project while
  supplying its own source `actor_workspace_id`. Never use a transient worker,
  task, thread, or session as an actor.

## Read The Projection

Read tools return compact summaries by default. Request `format: "json"` only
when a field required for the current decision is absent from the summary;
never request the full typed result merely for convenience. Choose the smallest
sufficient reader and scope:

| Decision | Smallest sufficient read |
| --- | --- |
| Discover workspace IDs and project paths | `get_workspaces` |
| Refresh one already-decided compare-and-swap cursor | `get_workspace_cursor` |
| Decide scheduling, eligibility, dependencies, recovery, revisions, archival, or review gates | `get_work_queue` at the narrowest complete hierarchy scope |
| Resolve current Git review scope | `get_review_commits` at the exact target path |
| Inspect audit events | `get_timeline` at the exact workspace or subject path |
| Inspect cross-project run state | `get_coordination_runs` at the narrowest workspace and owner scope |
| Present the local read-only dashboard | `open_dashboard` |

`get_workspaces` is bounded and omission does not prove absence. Before
initializing an intended new workspace, call `get_workspace_cursor` for that
exact ID. Only `unknown_workspace` proves it is new; its first `create_project`
uses cursor `0`.

Queue summaries omit Git arrays. JSON queue results expose
`direct_git_commits` only on the entity where each attribution was recorded;
request queue JSON only when that direct attribution field is required.
`get_review_commits` returns the current recursive scope for a parent and the
direct scope for a task. Never substitute one Git scope for the other.
`current`, `ready`, `blocked`, and `next` are derived views; `next` is the first
eligible task in deterministic path order, not a separate assignment or
recommendation.

## Guarded Workspace Purge

Use `purge_workspace` only for an entire workspace known to contain no work
worth retaining. Real work remains durable: use `set_entity_archived`,
`update_entity`, or `supersede_git_commit` to archive or correct it. Never use
purge to remove an individual hierarchy entity, revision, event, or Git
attribution.

The active coordinator first reads the target's complete `get_work_queue` and
verifies that nothing is worth retaining. Then call `get_workspace_cursor` for
that exact workspace with `format: "json"`; its `workspace_incarnation` and
`as_of_sequence` are the exact identity and cursor. Purging installed data also
requires an explicit user instruction naming that exact workspace.

Submit the four required fields: `workspace_id`, `workspace_incarnation`,
`expected_workspace_sequence`, and the byte-exact confirmation:

```text
purge:<workspace_id>#<workspace_incarnation>@<cursor>
```

Prove the postcondition with exact-target `get_workspace_cursor` JSON:
`unknown_workspace` means the purge committed. After an uncertain result, the
same incarnation and unchanged cursor permit retrying the identical request;
the same incarnation with a new cursor requires a fresh queue review and
confirmation; a different incarnation forbids retrying the old request against
the replacement workspace. A protocol failure is a server blocker. Use the MCP
operation exclusively; never query, edit, or delete Turso directly.

## Mutation Protocol

For every semantic decision and mutation sequence:

1. Read the smallest projection that proves the intended transition is legal.
   Use its `as_of_sequence` as `expected_workspace_sequence`.
2. Use one unique `command_id` for one intended command. Reuse it only for a
   byte-identical retry after an uncertain transport result.
3. On a stale cursor, reread the projection, revalidate scope and legality, and
   issue the revised command with a new `command_id`.
4. Reread the affected projection and verify the intended state before any
   dependent decision, spawn, review, or gate transition.

Do not infer mutable state from a mutation response. The response records an
immutable event and cursor; the projection is the current view. A sequence of
already-decided, independent mechanical writes may advance with each returned
cursor or `get_workspace_cursor`, then perform one scoped projection verification
before a dependent decision. Never use the compact cursor endpoint to skip a
state-dependent legality check.

Expected failures are visible MCP tool errors with `code`, `message`,
`retryable`, and `details`. Retry only after applying the recovery implied by a
retryable error, such as rereading a stale cursor. Hierarchy errors identify
canonical paths, not internal identities. Treat a protocol error as an internal
server failure and stop with its exact evidence.

## Register Work

Reuse matching canonical paths from the current projection. Register new work
in this order:

1. `create_project` and `create_initiative` when absent.
2. `publish_spec_revision` after the specification or normalized one-task brief
   is accepted.
3. `create_sequence` bound to that exact project- or initiative-owned revision.
4. `create_cycle` with ordered tasks and every dependency after the current
   cycle contract is accepted.

Every task dependency is a complete task path in the same cycle. A dependency
from another cycle is invalid in both live writes and history imports.

Use `adopt_spec_revision` to change a sequence default and `rebase_cycle` to
retarget an open cycle. Neither operation recreates cycle or task identity.
Rebasing invalidates a current holistic review. A closed cycle rejects rebasing.

For retrospective bulk hierarchy and attribution migration, use
`$surgeist-agent:history-import`. Do not approximate a backfill with synthetic
live task transitions or hundreds of individual attribution writes.

## Checkout And Check-In

Read a fresh scoped `get_work_queue`, verify dependency eligibility and the
coordinator envelope, then use `check_out_next_task` to atomically reserve the
first eligible pending task in deterministic hierarchy order. The reserved
status is `checked_out`, its stable coordinating workspace domain is
`checked_out_by_workspace_id`, and the reservation event is
`TaskCheckedOut` / `task_checked_out`.

A checkout has no timer, lease, expiration, or transient worker identity. It
remains current until the coordinator completes, blocks, or checks in the task.
A failed worker does not change plane ownership: stop overlapping work,
reconcile its worktree and full commit SHAs, then assign a fresh worker while
the task stays checked out.

Use `set_task_state` only to complete or block checked-out work. Blocking
retains the checkout domain; completion clears it and may make dependents
eligible. Use `check_in_task` to return checked-out or blocked work to pending
only after proving there is no active assignment or unintegrated commit. It
emits `TaskCheckedIn` / `task_checked_in` and clears checkout and blocker
projection fields without deleting history. No reclaim or recovery command
exists.

The live contract is schema `9`. Its state-dependent sequence is:

```text
get_work_queue -> check_out_next_task -> get_work_queue
-> set_task_state/check_in_task -> get_work_queue
```

For a concurrent wave, check out each task separately against a fresh queue
read and cursor.
Projection eligibility is necessary but not sufficient: tasks must also be
dependency-independent, isolated, and have non-overlapping write ownership.

## Reopening, Review, And Closure

Task completion is derived and reversible; it never closes a cycle. `add_task`
may append pending work to an open complete cycle. `reopen_task` requires a
reason and atomically returns the named completed task and every active
completed transitive dependent to pending. Reconcile a checked-out or blocked
active dependent first because it rejects the complete mutation. Both commands
invalidate the current review without deleting event, dependency, review, or
Git-attribution history. Reread the affected projection after the write.

Use `record_cycle_review` only after an active open cycle has non-empty active
work and every active task is complete. It records one current `clean` or
`not_clean` verdict with the exact reviewed commit and retained artifact URI and
digest; recording evidence does not close the cycle. Use `close_cycle` only
after the canonical workflow has published the exact current valid
clean-reviewed head, every task including archived work is complete,
authoritative remote-`main` readback is proven, and the publication-attestation
URI and digest are retained.

A closed cycle rejects execution, roster, rebasing, new direct Git attribution,
review, and closure writes. Administrative identity/archive correction and
audited supersession of an existing attribution remain allowed. Later source
work uses a new cycle; never reopen or append to a closed one.

For holistic findings, task and holistic re-review, landing, publication retry,
authoritative remote readback, and closure ordering, invoke
`$surgeist-agent:workflow`; `skills/workflow/references/canonical-gate.md` is the
sole procedure owner. Do not reproduce that procedure in a focused coordination
operation.

## Git Attribution And Review Scope

The coordinator records every full 40- or 64-character Git object ID once at its
narrowest hierarchy level with `record_git_commit`:

- implementation and fix commits -> task;
- semantic planning and other non-task commits inside a cycle range -> cycle;
- commits outside a cycle -> the narrowest owning sequence, initiative, or
  project.

Workers report SHAs; they do not record them. Recursive `get_review_commits`
already exposes descendant commits to a parent scope, so never duplicate one SHA
at an ancestor. Resolve every returned SHA in Git and establish topology there;
the projection is an index, not range proof.

`record_git_commit` rejects a closed cycle or task beneath it.
`supersede_git_commit` may retire, replace, or move an existing current
attribution from or into a closed cycle as an audited administrative correction;
it invalidates only an affected reviewed open cycle.

Before recording, resolve the full object ID in the registered repository with
`git cat-file -e '<sha>^{commit}'` and verify its intended hierarchy scope. If an
agent reports the wrong SHA or scope, reread the queue for a fresh cursor and use
`supersede_git_commit` with a new command ID and a concise reason. Identify the
current attribution by repository and SHA; provide a replacement to correct its
SHA or hierarchy target, or omit the replacement to retire it. Do not add a
second unexplained attribution. `get_review_commits` returns only current
attributions; `get_timeline` retains the immutable original and correction.

## Cross-Project Work

Create a coordination run only for cross-project work. Its owner and participants
must be projects in the same workspace. Root/intercrate work registers root and
each participating leaf as separate projects. Handoffs index stable directives,
blockers, immutable candidates, and reports; their durable artifact contracts and
Git evidence remain authoritative.

For status requests, return the current projection state, the evidence used, and
the next legal transition or blocker. Do not add speculative roadmap material.
