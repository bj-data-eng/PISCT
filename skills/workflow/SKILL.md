---
name: workflow
description: Use for coordinating a complete Surgeist planning-to-publication workflow or cross-repository/root integration through the path-driven coordination plane. For one standalone investigation, coordination operation, worker assignment, review, sprawl review, Rust model, repository guide, commit message, Clippy policy, or version transition, use the corresponding focused skill.
---

# Surgeist Workflow

Coordinate one bounded Surgeist change from semantic planning through verified
publication. Use `$surgeist-agent:coordination` for every persisted lifecycle
decision; mutable task data comes from frozen coordination prompt envelopes.

## Establish Context

1. Resolve every root or leaf repository placed in the user scope. Read each
   applicable `AGENTS.md`; read manifests, public front doors, command policy,
   active planning, and directly relevant source only when they own a fact needed
   by the current action. Repository placement in a parent workspace does not
   transfer ownership.
2. Derive one immutable coordinator envelope from the user's explicit request
   and settled decisions: objective, owning repositories, deliverables, allowed
   mutation classes, entry points, non-goals, publication boundary, checks, and
   stop condition. A script, generator, mirror, CI rule, workflow file,
   dependency, installation, policy change, or other new artifact class requires
   authority inside that envelope.
3. Inspect status only in scoped repositories and preserve unrelated work. If it
   cannot be isolated, stop with exact evidence.
4. Load `references/invariants.md` and `references/canonical-gate.md`. Load
   `references/debugging.md` for defects, `references/testing.md` whenever
   implementation changes behavior or tests,
   `references/design-and-writing.md` for planning or instruction work,
   `references/review-rubrics.md` for review, and
   `references/handoff-contracts.md` for cross-repository transfer.
5. Start from the canonical project or bounded action path. Turso documents and
   immutable revisions are semantic authority; generated `plans/Pxx-*` files are
   deterministic Git projection only. Git remains source-history authority.

This workflow has no dependency on another general development workflow.

The coordinator may narrow or sequence work and resolve exact files inside an
authorized mutation class. It may expand a child assignment only when concrete
task evidence requires more in-envelope inspection or work. Neither discovery nor
a worker or reviewer may add a repository, mutation class, deliverable,
publication target, or other write objective.

Explore from the exact action files or commit range, then direct callers,
providers, and public surfaces. Expand farther only from concrete evidence of a
violated requirement and record that trigger. Stop when every applicable decision
has evidence; start another pass only for new evidence, an invalidated gate, or an
unresolved finding.

## Route Focused Work

- Read-only explanation: `$surgeist-agent:investigation`.
- Defect diagnosis: `$surgeist-agent:investigation` plus
  `references/debugging.md`; remain read-only until its root-cause gate closes.
- Plane status, document, action, prompt, verification, generation, dashboard,
  or authorized administration: `$surgeist-agent:coordination`.
- Rust type, API, state, ownership, conversion, or error modeling:
  `$surgeist-agent:rust-modeling`.
- One implementation, focused fix, or authorized diagnostic assignment:
  `surgeist-worker` governed by `$surgeist-agent:worker`.
- Planning, task, holistic, adjudication, root-integration, or instruction
  review: the exact named reviewer governed by `$surgeist-agent:review` or
  `$surgeist-agent:instruction-review`.
- Completed-initiative whole-crate mechanical review:
  `surgeist-sprawl-reviewer` governed by `$surgeist-agent:sprawl-review`.
- Initiative-closing SemVer transition: `$surgeist-agent:versioning`.
- Commit message work: `$surgeist-agent:git-commits`.
- Clippy policy work: `$surgeist-agent:clippy`.
- Repository-guide creation or normalization:
  `$surgeist-agent:agents-template`.

Load only the references named by the current route. Add
`references/testing.md` whenever implementation or review changes or evaluates
behavior or tests. Do not preload later-phase gates or unrelated rubrics.

Editing any skill or instruction surface requires
`references/skill-maintenance.md`. Behavioral or structural changes require the
fresh `surgeist-instruction-reviewer`; editorial changes stop after deterministic
validation.

## Path-First Execution

1. Use `coordinator_next` at the smallest intended scope. It atomically returns
   the current or next eligible action and reserves the canonical worktree.
2. Call `coordinator_prompt` for a coordinator action. For worker or reviewer
   work, dispatch the exact required custom profile with only the canonical
   action path. The child calls `worker_prompt` or `reviewer_prompt` and treats
   the frozen envelope as its complete mutable context.
3. Require every role to retain the envelope's generation, planning revisions,
   context digest, accepted check set, Git basis, constraints, acceptance,
   checks, and return contract. No role chooses an internal identity or manually
   reconstructs current state.
4. Workers and reviewers use their role verification operation for bounded
   evidence. The coordinator uses `coordinator_verify` where the action requires
   persisted gate evidence and `coordinator_submit` for the bounded outcome.
   Submission derives changed paths and Git spans from the reserved worktree.
5. Read fresh status or request the next action. Stale envelopes, changed Git
   bases, and superseded revisions fail closed.

## Profiles And Freshness

Use only these checked-in profiles:

- `surgeist-worker` for implementation, fixes, and authorized instrumentation;
- `surgeist-planning-reviewer` for planning snapshots and documents;
- `surgeist-task-reviewer` for one task result;
- `surgeist-adjudicator` for one disputed finding;
- `surgeist-holistic-reviewer` for one complete cycle, initiative, or project
  implementation boundary;
- `surgeist-instruction-reviewer` for instruction consistency;
- `surgeist-sprawl-reviewer` for initiative-wide sprawl synthesis;
- `surgeist-sprawl-sub-reviewer` only for one parent-assigned partition; and
- `surgeist-root-integration-reviewer` for root integration.

Every assignment uses a fresh clean context and receives only one canonical path.
Completed identities receive no follow-up assignment. No generic-profile
fallback is allowed. The sprawl parent is the sole delegation exception and may
spawn only fresh sprawl sub-reviewers for bounded read-only partitions.

Before the first dispatch, inspect the callable multi-agent namespace. With v2,
select the exact profile through `agent_type`, use a unique `task_name`, set
`fork_turns` to `"none"`, and provide only a self-contained canonical path. With
v1, select the exact profile, disable context inheritance, and close the returned
identity after consuming its terminal result. Never override the profile's model
or reasoning configuration. If the exact profile is unavailable, return a
tooling blocker instead of substituting a generic role.

After dispatch, complete independent ready work or use the harness wait primitive
with a 15-minute timeout. Process a result or newly unblocked work before waiting
again. Do not replace the wait with short polling or reuse a completed identity.

## Iron Rules

- Never add, retain, propose, or approve `unsafe` in Surgeist-owned code.
- Never install, download for execution, bootstrap, update, vendor, or enable
  external software without explicit user permission for that exact acquisition.
  Use already-present tooling in offline, locked, frozen, or no-fetch mode.
- Never edit implementation in the wrong repository, cross a leaf/root ownership
  boundary for convenience, discard unrelated work, or widen the coordinator
  envelope.
- The coordinator is the sole plane writer. Workers and reviewers remain
  read-only plane clients. No role directly edits Turso or generated plans.
- One canonical worktree has at most one active assignment. Parallel work
  requires dependency independence, distinct registered worktrees, and
  non-overlapping write ownership.
- Review each completed implementation task immediately. A dependent task is
  ineligible until the dependency's task review is accepted; never batch task
  reviews at cycle end.
- Use test-first RED/GREEN evidence for behavior changes. Pure documentation,
  generated output, and mechanical configuration use their authoritative
  deterministic check.
- Use `$surgeist-agent:git-commits` for every authored commit. Do not bypass
  hooks, rewrite published history, force-push, or infer publication authority.
- Every actionable correctness finding blocks. Fixes use a fresh worker and the
  complete affected scope receives a fresh review. Boundary review covers the
  composed task, cycle, initiative, or project result selected by the plane;
  sequence review evaluates its frozen planning graph and is not another
  implementation-review level.
- Keep reviewer behavior read-only even when its sandbox permits commands.
- Never claim complete, clean, integrated, generated, or published without
  current plane, command, and Git evidence.

## Completion

Follow `references/canonical-gate.md` through planning review, implementation,
task and containing boundary reviews, initiative sprawl review, SemVer
classification, deterministic plan generation, and externally authorized
publication. Publication must land the reviewed range on authority `main`, run
the required checks there, push without rewriting history, read the remote back,
and prove the expected local and remote state.

A leaf candidate is ready for root only when its final commit is on the leaf's
authority `main` and fetchable. Root pointer promotion is a separate root-owned
cycle unless already included in scope.

When a genuine blocker remains, return the exact failed precondition and required
coordinator action. Do not replace an incomplete transition with a roadmap or
manual bookkeeping.

Return the required state or verdict first, then its evidence or changed
artifacts, then the next mandatory transition or blocker. Do not restate the
workflow or add an unsolicited roadmap. Consolidate duplicate findings and omit
non-actionable commentary by default; include at most three one-line observations
only when they materially change the next action.
