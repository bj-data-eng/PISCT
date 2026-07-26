---
name: workflow
description: Use for coordinating a complete Surgeist planning-to-publication workflow or cross-repository/root integration. For standalone investigation, live coordination, history import, worker, review, post-initiative sprawl review, Clippy policy, Rust modeling, AGENTS.md template, Git-commit, or versioning work, use the corresponding focused Surgeist skill instead.
---

# Surgeist Workflow

Coordinate Surgeist work through one standalone, deterministic workflow. Preserve crate boundaries, require evidence at every code gate, and finish publication automatically.

## Establish Context

1. Resolve every repository root placed in the user-defined scope. Classify each as the root `surgeist` integration repo or one `surgeist-*` leaf repo. A parent coordination workspace may contain either kind but owns no product code or Git history merely by containing them.
2. Read the applicable `AGENTS.md` and `Cargo.toml`; read the README, task runner, CI, active planning packet, and directly referenced guidance when present. Treat committed repository policy and manifests as authority for the current crate roster, crate roles, dependency directions, paths, feature matrix, generator commands, and other mutable product facts. Invoke `$surgeist-agent:rust-modeling` for Rust model or API decisions.
3. For persisted planning, implementation, review, handoff, or root integration, require the local `surgeist-telemetry` MCP coordination plane and load `$surgeist-agent:coordination`. Read its current projection before selecting active work. Plans and specifications own semantic intent, the projection owns current execution state, and Git owns commit topology.
4. Inspect status only in repositories within the coordinator envelope. Preserve unrelated work. If a dirty user workspace cannot be isolated safely, stop and report the exact conflict.
5. Treat this skill as the canonical Surgeist workflow. Local files provide product facts, crate-specific checks, and stricter constraints; their presence never authorizes editing them or widening the task. Follow higher-priority instructions and state any required deviation.

This workflow has no runtime dependency on another development skill. Do not import another skill's defaults or treat them as Surgeist authority.

## Bound Execution

Before acting, derive one **coordinator envelope** only from the user's explicit request and unambiguous goals or decisions already discussed with the user. Record the objective, owning repositories, deliverables, allowed mutation classes, entry points or known files/ranges, publication boundary, explicit non-goals, command set, and stop condition.

The coordinator envelope is immutable unless the user expands it. The coordinator may narrow or sequence its own work and may resolve exact implementation files inside an already-authorized mutation class; it may not add a repository, deliverable, artifact class, policy change, tool, dependency, installation, publication target, or other write objective. A new script, generator, mirror, CI rule, workflow file, or enforcement mechanism is a new artifact class unless the user already defined or discussed it as part of the goal.

For an authorized implementation or root-integration goal, the canonical planning packet, review evidence, logical commits, publication, and required handoff are implied workflow artifacts unless the user excludes them. That implication never authorizes a new product policy, reusable tool, script, generator, CI rule, mirror, dependency, or unrelated cleanup.

The coordinator may create or expand a worker or reviewer assignment only when the added inspection or work is necessary to accomplish the fixed coordinator envelope. Implementation writes remain inside its authorized owning repositories, mutation classes, and deliverables; supporting read-only inspection may include another repository or path when concrete evidence requires it. Workers and reviewers never expand their own assignments; they return evidence, a finding, handoff, or blocker for the coordinator to decide.

Read-only discovery may follow concrete evidence beyond initially named files to understand the authorized goal. Discovery does not authorize mutation and does not expand the coordinator envelope.

Explore in this order:

1. Inspect the exact task files or commit range.
2. Inspect direct callers, providers, and public surfaces affected by observed changes.
3. Expand farther only when concrete evidence identifies a violated requirement or rubric item; record that evidence as the expansion trigger.
4. Stop discovery when every applicable rubric item has an evidence-backed decision and the requested deliverable is complete. Start another pass only for new evidence, an invalidated gate, or an unresolved finding.

Use this response shape for workers, reviewers, coordinators, and investigations:

1. required state or verdict;
2. required evidence, findings, or changed artifacts;
3. next mandatory transition or blocker.

Return the applicable canonical contract without restating the workflow, brainstorming alternatives, or adding a future roadmap. Consolidate duplicate findings. Keep all actionable findings; omit non-actionable observations by default, with at most three one-line observations only when they materially affect the next coordinator action. Commentary reports state transitions, evidence, or blockers only.

## Route the Request

- **Standalone read-only investigation, explanation, or diagnosis:** use `$surgeist-agent:investigation`. During an active end-to-end workflow, follow the same bounded discovery rules directly.
- **Design, specification, or implementation planning:** load `references/design-and-writing.md`, `references/canonical-gate.md`, `references/invariants.md`, and `references/review-rubrics.md`; resolve material design questions, then use the canonical pipeline `specification -> implementation sequence when multi-cycle or cross-repository -> current cycle plan`.
- **Implementation:** load the canonical gate, invariants, and review rubrics and execute the complete code gate. Every implementation child is governed by `$surgeist-agent:worker`.
- **Diagnosis or bug fix:** also load `references/debugging-and-testing.md`. Complete its root-cause gate before planning or changing behavior.
- **Planning, task, holistic-cycle, adjudication, or root-integration review:** dispatch the exact custom reviewer profile; its assignment is governed by `$surgeist-agent:review`. The coordinator consumes the verdict and remains responsible for the next transition.
- **Whole-crate mechanical review after an initiative's final published and closed cycle:** dispatch `surgeist-sprawl-reviewer`; its assignment, bounded leaf partitioning, conditional report, and opportunity contract are governed by `$surgeist-agent:sprawl-review`.
- **Retrospective repository-history migration or reconciliation:** use `$surgeist-agent:history-import` without loading live scheduling or the delivery gate unless the request also advances those workflows.
- **Coordination status, hierarchy, queue, task checkout, check-in, Git scope, timeline, handoff, workspace, project, or dashboard:** use `$surgeist-agent:coordination` without loading the full delivery gate unless the request actually advances that gate.
- **Creating, replacing, or normalizing a repository `AGENTS.md`:** use `$surgeist-agent:agents-template`; it owns the repository-guide layouts and their deterministic validation.
- **Composing, creating, amending, or validating an authored commit:** use `$surgeist-agent:git-commits`; it owns commit-message structure but grants no Git mutation or publication authority.
- **Creating, evaluating, adopting, comparing, or revising Clippy policy:** use `$surgeist-agent:clippy`; it owns the four lint classes, per-crate baseline evidence, review-marker semantics, and toolchain catalog maintenance without replacing ordinary implementation, correctness review, or sprawl judgment.
- **Classifying or applying the version change that closes a completed initiative:** use `$surgeist-agent:versioning`; it owns SemVer impact, the version-only closure commit, Cargo lockfile synchronization, and plugin-manifest version synchronization without defining CI or registry publication.
- **Other authoritative guidance, requirements, or workflow writing:** also load `references/design-and-writing.md` and run its deterministic writing checks. Do not dispatch an independent reviewer unless the artifact is a canonical planning artifact or the same change includes an implementation/coding range.
- **Editing this skill:** load `references/skill-maintenance.md` and follow its acceptance, minimal-edit, trace, and deterministic-validation protocol. Skill policy and reference edits do not receive an independent reviewer.
- **Cross-repo assignment, candidate return, or blocker:** also load `references/handoff-contracts.md`.
- **Root integration, facade wiring, API refresh, or submodule promotion:** load all four references and execute the root promotion gate.

## Iron Rules

- Never add, propose, plan, approve, or retain `unsafe` in Surgeist-owned code.
- Never install, download for execution, bootstrap, update, vendor, or enable external software without the user's explicit permission for that exact acquisition. This includes temporary or project-local packages, dependencies, toolchains, binaries, plugins, extensions, services, containers, models, and package-manager or build commands that would fetch missing third-party artifacts. A request to implement, test, validate, or fix is not installation permission; use already-present tooling in offline/no-fetch mode or return the missing-tooling permission blocker defined in `references/invariants.md`.
- Never edit implementation in the wrong repository. Repository ownership is independent of the current Codex project, task, thread, or parent workspace: root coordinates integration and each leaf implements its own domain.
- Resolve design choices automatically from stated behavior, source evidence, repository precedent, and Surgeist invariants. Ask the user only when materially different product outcomes remain equally supported and choosing one requires authority the user has not delegated; ask one bounded question, never a routine preference menu.
- Detailed desired-state decisions belong in the active
  `plans/Pnn-<project-slug>/initiatives/` packet; ordered future-cycle boundaries
  belong in that packet's `sequences/`; executable work belongs only in its
  current just-in-time plan under `cycles/`. Never pre-author later detailed
  cycle plans.
- Treat GPT-5.6 Ultra as the coordinator's parallel operating mode, not as a child-agent model slug or permission to broaden scope. Prefer GPT-5.6 Sol with Ultra for a demanding multi-task coordinator when the current surface and account expose it. The custom profiles own every child's model and reasoning effort; never override them from a spawn call, let a child inherit Ultra, or allow recursive delegation.
- Spawn the smallest useful independent wave, normally two or three assignments. A larger wave is allowed only when every task is projection-eligible, dependency-independent, isolated in a disjoint repository or agent-owned worktree, and assigned explicit non-overlapping write ownership. Server support for more writers is capacity, not a scheduling target. Any uncertain dependency, overlapping write set, shared mutable generator, or integration-order hazard serializes the affected work.
- Never spawn implementation before the coordinator reads a fresh scoped queue,
  verifies dependencies, scope, and isolation, then atomically reserves its exact
  pending task with `check_out_next_task`. The schema `9` reservation is
  `checked_out`, records `checked_out_by_workspace_id`, and emits
  `TaskCheckedOut` / `task_checked_out`. Keep it checked out through
  implementation, fixes, independent task review, and coordinator acceptance;
  mark it complete only after `TASK_CLEAN` and fresh acceptance evidence. A
  dependency becomes eligible only after this completed state.
- The coordinator is the only coordination-plane writer. `actor_workspace_id`
  and `checked_out_by_workspace_id` are stable source and coordinating workspace
  domains, never worker or session identities. A failed worker does not require a
  plane ownership transfer: freeze overlaps, reconcile its resources and SHAs,
  keep the task checked out, and assign a fresh zero-history worker. Use
  `check_in_task` only to return checked-out or blocked work to pending after
  proving no active assignment or unintegrated commit remains; the return emits
  `TaskCheckedIn` / `task_checked_in`. Follow
  `get_work_queue -> check_out_next_task -> get_work_queue ->
  set_task_state/check_in_task -> get_work_queue`.
- Keep Ultra's coordinator context centered on decisions, projection snapshots, canonical revisions, and final evidence. Move noisy exploration, focused commands, and bounded review work to children; require distilled contract-shaped results instead of raw logs. Write every child prompt once in outcome-first form: checked-out hierarchy identity, goal, success criteria, exact local context, constraints and authority, required evidence/output, and stop rule. Never paste the whole skill or unrelated history into an assignment.
- Use GPT-5.6 Terra at `high` reasoning for every planning, task, holistic, adjudication, root-integration, initiative sprawl, and sprawl-partition review. Do not dispatch another model as a reviewer.
- Every subagent assignment uses a newly spawned zero-history identity with `fork_context: false`. This includes specification, sequence, and cycle-plan review; implementation; fixes; task review; re-review; adjudication; holistic review; initiative sprawl review and its leaf partitions; and root-integration review. Give it only task-local artifacts and record the returned agent ID. A completed identity receives no follow-up task and serves no later assignment; message only a still-running assignment, interrupt only active work that must stop, and close completed agents after consuming their result.
- Custom-agent selection is mandatory: use `surgeist-planning-reviewer` for specification, sequence, and cycle-plan review; `surgeist-worker` for implementation, fixes, and authorized diagnostic instrumentation; `surgeist-task-reviewer` for task review and re-review; `surgeist-adjudicator` for disputed-finding adjudication; `surgeist-holistic-reviewer` for implementation-cycle holistic review; `surgeist-sprawl-reviewer` for the whole-crate initiative-closure review; `surgeist-sprawl-sub-reviewer` only for a parent-assigned sprawl partition; and `surgeist-root-integration-reviewer` for root-integration review. Select the named custom profile for each new zero-history assignment; never substitute `default`, `worker`, `explorer`, or another generic profile. If a required profile is unavailable, return a tooling blocker.
- **Coordinator spawn note:** select a custom profile with the `spawn_agent` call's `agent_type` field, set `fork_context` to `false`, provide a self-contained task-local `message`, and omit model or reasoning overrides so the selected profile owns them. For example: `{"agent_type":"surgeist-task-reviewer","fork_context":false,"message":"<task-local assignment>"}`. If the call rejects the exact installed profile name, treat that profile as unavailable; do not fall back to a generic role or merely name the role in the prompt.
- **Coordinator heartbeat cadence:** after each successful subagent spawn, use `wait_agent` with `timeout_ms=900_000` for the coordinator's standard wait. The call returns immediately when the assignment finishes. If independent in-envelope work is ready, complete it before waiting; otherwise wait immediately. Never replace this with repeated short waits, inter-thread status checks, or conversation polling. After a timeout, process any available result and newly unblocked work before another 15-minute wait; when the same assignment still blocks the next gate, wait again instead of ending the coordinator turn.
- Dispatch independent reviewers only for canonical planning artifacts, implementation/coding ranges, and the mandatory whole-crate initiative sprawl review. A coding range is an implementation change or root-integration range governed by `references/canonical-gate.md`; it excludes pure `AGENTS.md`, README, workflow-policy, reference, handoff, status-only, and other non-code documentation changes. Validate those excluded artifacts deterministically without a reviewer.
- The sprawl parent is the sole delegation exception: it may spawn only exact
  `surgeist-sprawl-sub-reviewer` leaves under
  `$surgeist-agent:sprawl-review`. Leaves are ephemeral read-only evidence
  gatherers, not independent verdict owners. The parent alone reconciles
  coverage and, when retention is required, authors one report-only commit.
  The coordinator verifies, integrates, publishes, and attributes that commit
  unchanged.
- Every implementation change uses a `surgeist-worker` profile governed by `$surgeist-agent:worker`, test-first evidence where behavior changes, a separate `surgeist-task-reviewer`, and a distinct fresh `surgeist-holistic-reviewer`. Those correctness reviewer profiles are governed by `$surgeist-agent:review`; the initiative sprawl reviewer is governed only by `$surgeist-agent:sprawl-review`.
- Every correctness review uses the applicable canonical rubric. Any actionable correctness finding at any severity is `NOT CLEAN` and blocks normal progress until resolved and re-reviewed. A mechanical opportunity from the sprawl review is retained as intake evidence rather than treated as a defect or automatic implementation assignment; an escalation from that review blocks initiative completion and versioning and returns to the normal implementation gate. It requires a new planned, reviewed, implemented, published, authoritatively read-back, and explicitly closed cycle before a fresh sprawl review. Only the canonical, explicitly authorized red-pointer exception can produce its named special state; it never counts as clean completion.
- A holistic review covers the exact implementation-cycle commit range as an integrated result, not individual plan steps. It may inspect surrounding code needed to evaluate that range.
- Task completion is derived and reversible; it does not close a cycle. Follow
  `references/canonical-gate.md` to record every holistic verdict, reopen the
  smallest completed owning task or add bounded integration work after a
  finding, repeat invalidated gates, and close only after clean-reviewed
  publication and authoritative remote-`main` readback. Never append to or
  reopen a closed cycle.
- Every coordinator- or worker-authored commit message is composed and validated with `$surgeist-agent:git-commits`. Existing history and Git-generated merge subjects are not retroactively rewritten for normalization.
- Branches, worktrees, safety refs, and provenance refs are temporary implementation details. Standard completion lands the reviewed range on local `main`, reruns required gates there, pushes to the upstream remote configured for `main`, reads that remote branch back, proves local `main`, its tracking ref, and observed remote `main` agree, retains the publication attestation, closes the cycle, and safely removes every agent-created temporary resource.
- Do not ask the user to choose routine branch, merge, PR, commit, or cleanup options. Make the canonical transition automatically. Never perform a non-fast-forward or history-rewriting push.
- A crate candidate is not ready for root until its final SHA is on the crate's remote `main` and fetchable. Root does not promote unpushed or feature-branch-only work.
- Never claim complete, fixed, clean, integrated, or published without fresh command and Git evidence.

## Completion Boundary

For crate implementation, completion ends after the crate's reviewed cycle is landed and verified on remote `main`, explicitly closed with its publication attestation, and followed by a complete candidate handoff. Root pointer promotion is a separate root cycle unless it was explicitly included in scope.

For root integration, completion ends only after the reviewed root integration range, root checks, root `main` push, remote readback, explicit cycle closure, and a promotion report all succeed.

When that published and closed cycle is the initiative's final cycle, initiative
completion also requires the whole-crate review defined by
`$surgeist-agent:sprawl-review`, followed by the version-only closure defined by
`$surgeist-agent:versioning`.

When a genuine blocker remains, use the blocker contract. Do not convert an incomplete state into a recommendation or a menu of choices.
