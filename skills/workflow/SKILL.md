---
name: workflow
description: Use for coordinating a complete PISCT planning-to-publication workflow or evidence-backed cross-repository integration through the path-driven coordination plane. For one standalone investigation, coordination operation, worker assignment, review, sprawl review, Rust model, repository guide, commit message, Clippy policy, or version transition, use the corresponding focused skill.
---

# PISCT Workflow

Coordinate one bounded PISCT change from semantic planning through verified
publication. Use `$pisct:coordination` for every persisted lifecycle
decision; mutable task data comes from frozen coordination prompt envelopes.

## Establish Context

1. Resolve every repository placed in the user scope. Read each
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
4. Because this skill triggers only complete delivery or cross-repository
   integration, load `references/invariants.md` as its shared base. Load only the
   current transition reference: `references/planning-gate.md`,
   `references/implementation-gate.md`, `references/publication-gate.md`,
   `references/closure-gate.md`, or `references/integration-gate.md`. Add
   `references/design-and-writing.md` for planning or instruction writing,
   `references/handoff-contracts.md` for a cross-repository payload, and
   `references/skill-maintenance.md` for instruction-system edits only when that
   exact work begins. Never preload a later phase.
5. Start from the canonical project or bounded action path. Turso documents and
   immutable revisions are semantic authority; generated `plans/Pxx-*` files are
   deterministic Git projection only. Git remains source-history authority.

This skill owns the canonical PISCT delivery workflow and stable coordinator
rules. Committed repository policy and source own mutable product facts and may
impose stricter local constraints; their presence never authorizes editing them
or widening the task. Follow higher-priority instructions and frozen prompt
authority, and state any required deviation.

This workflow has no dependency on another general development workflow. Do not
import another workflow's defaults or treat them as PISCT authority.

For an authorized complete implementation or integration-root goal, required
structured planning revisions, review evidence, logical commits, deterministic
generation, publication inside the envelope's publication boundary, and any
cross-repository handoff are implied workflow artifacts unless the user excludes
them. This implication does not supply external publication attestation or
authorize a new product policy, reusable tool, script, generator, CI rule,
workflow file, mirror, dependency, or unrelated cleanup.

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

- Read-only explanation: `$pisct:investigation`.
- Defect diagnosis: `$pisct:investigation`; that focused skill alone loads
  `references/debugging.md` and remains read-only until its root-cause gate
  closes.
- Plane status, document, action, prompt, verification, generation, dashboard,
  or authorized administration: `$pisct:coordination`.
- Rust type, API, state, ownership, conversion, or error modeling inside this
  workflow: load `references/rust-modeling-guide.md` directly. Use
  `$pisct:rust-modeling` only as the standalone entry point.
- One implementation, focused fix, or authorized diagnostic assignment:
  `pisct-worker` governed by `$pisct:worker`.
- Planning, task, holistic, integration-root, adjudication, or instruction
  review: dispatch the exact named profile governed respectively by
  `$pisct:planning-review`, `$pisct:task-review`, `$pisct:holistic-review`,
  `$pisct:root-integration-review`, `$pisct:adjudication`, or
  `$pisct:instruction-review`. The child loads its own shared protocol and exact
  role rubric; the coordinator loads neither.
- Completed-initiative whole-repository mechanical review:
  `pisct-sprawl-reviewer` governed by `$pisct:sprawl-review`.
- Initiative-closing SemVer transition: `$pisct:versioning`.
- Standalone commit-message work: `$pisct:git-commits`. For a
  coordinator-authored commit inside this workflow, load
  `../git-commits/references/commit-convention.md` directly and use
  `commit_validate` before creation and after Git readback.
- Clippy policy work: `$pisct:clippy`.
- Repository-guide creation or normalization:
  `$pisct:agents-template`.

Beyond this complete workflow's shared invariant reference, load only the one
coordinator-owned phase reference named by the current transition. Child workers and reviewers load
their own role references; the coordinator never preloads their debugging,
testing, protocol, or rubric material. A standalone focused route loads only the
references named by its focused skill.

Editing any skill or instruction surface requires
`references/skill-maintenance.md`. Behavioral or structural changes require the
fresh `pisct-instruction-reviewer`; editorial changes stop after deterministic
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

- `pisct-worker` for implementation, fixes, and authorized instrumentation;
- `pisct-planning-reviewer` for planning snapshots and documents;
- `pisct-task-reviewer` for one task result;
- `pisct-adjudicator` for one disputed finding;
- `pisct-holistic-reviewer` for one complete cycle, initiative, or project
  implementation boundary;
- `pisct-instruction-reviewer` for instruction consistency;
- `pisct-sprawl-reviewer` for initiative-wide sprawl synthesis;
- `pisct-sprawl-sub-reviewer` only for one parent-assigned partition; and
- `pisct-root-integration-reviewer` for an integration-root range when current
  repository evidence establishes that topology.

Every assignment uses a fresh clean context and receives only one canonical path.
Completed identities receive no follow-up assignment. No generic-profile
fallback is allowed. The sprawl parent is the sole delegation exception and may
spawn only fresh sprawl sub-reviewers for bounded read-only partitions.

Before the first dispatch, inspect the callable multi-agent namespace. With v2,
select the exact profile through `agent_type`, use a unique `task_name`, set
`fork_turns` to `"none"`, and provide only a self-contained canonical path. With
v1, select the exact profile through `agent_type`, set `fork_context` to `false`,
provide the same task-local message, and use the returned `agent_id` as the
unique identity; v1 has no `task_name` or `fork_turns`, and the coordinator closes
the identity after consuming its terminal result because completed agents retain
a slot. Never override the profile's model or reasoning configuration. If the
exact profile is unavailable, return a tooling blocker instead of substituting a
generic role.

After each successful dispatch, complete independent ready work before waiting;
otherwise call `wait_agent` immediately with `timeout_ms=900_000`. Process a
result or newly unblocked work before another wait. After a timeout, if the same
assignment still blocks the next gate, wait again instead of ending the
coordinator turn. Do not replace the wait with short polling, inter-thread status
checks, or conversation polling, and never reuse a completed identity.

## Iron Rules

- Never add, retain, propose, or approve `unsafe` in PISCT-owned Rust code.
- Never install, download for execution, bootstrap, update, vendor, or enable
  external software without explicit user permission for that exact acquisition.
  Use already-present tooling in offline, locked, frozen, or no-fetch mode.
- Never edit implementation in the wrong repository, cross a repository
  ownership boundary for convenience, discard unrelated work, or widen the
  coordinator envelope.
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
- For every coordinator-authored commit, load
  `../git-commits/references/commit-convention.md` directly. Do not bypass hooks,
  rewrite published history, force-push, or infer publication authority. Use
  `commit_validate` before creation and after Git readback.
- Do not ask the user to choose routine branch, merge, pull-request, commit, or
  cleanup options. Use the plane-selected canonical transition automatically;
  routine Git preferences are not blockers.
- Every actionable correctness finding blocks. Fixes use a fresh worker and the
  complete affected scope receives a fresh review. Boundary review covers the
  composed task, cycle, initiative, or project result selected by the plane;
  sequence review evaluates its frozen planning graph and is not another
  implementation-review level.
- Keep reviewer behavior read-only even when its sandbox permits commands.
- Never claim complete, clean, integrated, generated, or published without
  current plane, command, and Git evidence.

## Completion

Advance through the exact phase references above: planning, implementation and
review, publication, initiative closure, and integration when applicable.
Publication must land the reviewed range on authority `main`, run
the required checks there, push without rewriting history, read the remote back,
and prove the expected local and remote state.

A repository candidate is ready for cross-repository integration only when its
final commit is on that repository's authority `main` and fetchable. An
integration-pointer change is a separate owning-repository cycle unless already
included in scope and supported by current repository policy.

When a genuine blocker remains, return the exact failed precondition and required
coordinator action. Do not replace an incomplete transition with a roadmap or
manual bookkeeping.

Return the required state or verdict first, then its evidence or changed
artifacts, then the next mandatory transition or blocker. Do not restate the
workflow or add an unsolicited roadmap. Consolidate duplicate findings and omit
non-actionable commentary by default; include at most three one-line observations
only when they materially change the next action. Commentary reports only state
transitions, evidence, or blockers.
