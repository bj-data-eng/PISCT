---
name: coordination
description: "Use for Surgeist coordination-plane work only: hierarchy and queue reads, coordinator check-in or check-out, specification revisions, Git attribution, timelines, handoffs, workspaces, projects, and the local dashboard. Do not load the full delivery workflow for a status or telemetry operation."
---

# Surgeist Coordination Plane

Operate the local `surgeist-telemetry` MCP server as the rebuildable execution
index for Surgeist work. This skill owns coordination-plane semantics; it does
not authorize product-code changes, review verdicts, Git publication, or direct
database access.

## Authority

- Canonical specifications, sequences, cycle plans, and one-task briefs own
  semantic intent, acceptance criteria, dependencies, and invalidation.
- The MCP projection owns current hierarchy, eligibility, check-ins, blockers,
  handoffs, and deterministic next work.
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
- Server UUIDv7 values are stable identity. Human codes, titles, and ordinals
  may change.
- Derived order is `(project, initiative, sequence, cycle, task)` ordinal order.
- `workspace_id` names the target partition. `actor_workspace_id` names the
  stable source crate/workspace domain performing the coordinator write and
  defaults to `workspace_id` when omitted.
- A cross-domain coordinator writes to the target workspace and project while
  supplying its own source `actor_workspace_id`. Never use a transient worker,
  task, thread, or session as an actor.

## Mutation Protocol

For every mutation:

1. Read a fresh `get_work_queue` projection and use its `as_of_sequence` as
   `expected_workspace_sequence`.
2. Use one unique `command_id` for one intended command. Reuse it only for a
   byte-identical retry after an uncertain transport result.
3. On a stale cursor, reread the projection, revalidate scope and legality, and
   issue the revised command with a new `command_id`.
4. Reread the projection after the mutation and verify the intended state before
   spawning work, reviewing, or advancing a gate.

Do not infer mutable state from a mutation response. The response records an
immutable event and cursor; the projection is the current view.

## Register Work

Reuse matching entities by stable identity. Register new work in this order:

1. `create_project` and `create_initiative` when absent.
2. `publish_spec_revision` after the specification or normalized one-task brief
   is accepted.
3. `create_sequence` bound to that exact project- or initiative-owned revision.
4. `create_cycle` with ordered tasks and every dependency after the current
   cycle contract is accepted.

Use `adopt_spec_revision` to change a sequence default and `rebase_cycle` to
retarget an incomplete cycle. Neither operation recreates cycle or task identity.
Completed cycles retain the revision they executed.

## Check-In And Check-Out

`check_in_next_task` atomically selects the first eligible pending task in
hierarchy order. Eligibility requires active ancestors and all declared
dependencies completed.

A check-in has no timer, lease, expiration, or transient worker owner. It records
the stable coordinating workspace domain and remains current until the
coordinator completes, blocks, or checks out the task. A failed worker does not
change plane ownership: stop overlapping work, reconcile its worktree and full
commit SHAs, then assign a fresh worker while the task stays checked in.

Use `set_task_state` only to complete or block checked-in work. Blocking retains
the check-in domain; completion clears it and may make dependents eligible. Use
`check_out_task` to return checked-in or blocked work to pending only after
proving there is no active assignment or unintegrated commit. No reclaim or
recovery command exists.

For a concurrent wave, check in each task separately against a fresh cursor.
Projection eligibility is necessary but not sufficient: tasks must also be
dependency-independent, isolated, and have non-overlapping write ownership.

## Git Attribution And Review Scope

The coordinator records every full 40- or 64-character Git object ID once at its
narrowest hierarchy level with `record_git_commit`:

- implementation and fix commits -> task;
- planning, status, and other commits inside a cycle range -> cycle;
- commits outside a cycle -> the narrowest owning sequence, initiative, or
  project.

Workers report SHAs; they do not record them. Recursive `get_review_commits`
already exposes descendant commits to a parent scope, so never duplicate one SHA
at an ancestor. Resolve every returned SHA in Git and establish topology there;
the projection is an index, not range proof.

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
