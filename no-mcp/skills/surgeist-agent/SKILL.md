---
name: surgeist-agent
description: Use for any task in a Surgeist repository or coordination across the root facade and surgeist-* crate repositories, including investigation, planning, implementation, debugging, review, Git publication, API artifacts, submodule promotion, and cross-repo handoff.
---

# Surgeist Agent

Coordinate Surgeist work through one standalone, deterministic workflow. Preserve crate boundaries, require evidence at every code gate, and finish publication automatically.

## Establish Context

1. Resolve every repository root placed in the user-defined scope. Classify each as the root `surgeist` integration repo or one `surgeist-*` leaf repo. A parent coordination workspace may contain either kind but owns no product code or Git history merely by containing them.
2. Read the applicable `AGENTS.md` in every repository in scope. Read `Cargo.toml` for Rust source, manifest, API, dependency, feature, command, or verification work. Read the README, task runner, CI, active planning packet, and directly referenced guidance only when it owns a fact required by the coordinator envelope or current routed gate. Treat committed repository policy and manifests as authority for the current crate roster, crate roles, dependency directions, paths, feature matrix, generator commands, and other mutable product facts. For Rust model or API work, always load the bundled canonical `references/rust-modeling-guide.md`.
3. Inspect status only in repositories within the coordinator envelope. Preserve unrelated work. If a dirty user workspace cannot be isolated safely, stop and report the exact conflict.
4. Treat this skill as the canonical Surgeist workflow. Local files provide product facts, crate-specific checks, and stricter constraints; their presence never authorizes editing them or widening the task. Follow higher-priority instructions and state any required deviation.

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

Load only the references named for the current transition. Do not preload a later
phase gate or review rubric. Add its references when that transition begins.

- **Read-only investigation or explanation:** inspect directly and report evidence. Do not mutate, commit, or publish.
- **Defect diagnosis:** load `references/debugging.md`. Remain read-only until its root-cause gate is complete. A corrective change then follows the implementation route and loads `references/testing.md`.
- **Authorized diagnostic instrumentation:** only an explicitly assigned `surgeist-worker` may take this route. Load `references/debugging.md` and `references/invariants.md`, perform only the bounded mutation allowed by the root-cause gate, remove all diagnostic residue, and return its evidence without implementing a correction.
- **Design, specification, sequence, or cycle planning:** load `references/cycle-foundation.md`, `references/design-and-writing.md`, `references/planning-gate.md`, and `references/invariants.md`. At a planning-review transition, also load `references/review-protocol.md` and `references/planning-review-rubrics.md`.
- **Implementation intake:** load `references/cycle-foundation.md`, `references/implementation-gate.md`, and `references/invariants.md`. If no reviewed planning packet or immutable one-task brief exists, load `references/planning-gate.md` and return to its planning transition before code. Load `references/testing.md` whenever behavior or tests change.
- **Task or holistic implementation review:** load `references/cycle-foundation.md`, `references/implementation-gate.md`, `references/invariants.md`, `references/review-protocol.md`, and `references/implementation-review-rubrics.md`; remain read-only. Also load `references/testing.md` when reviewing tests or behavior evidence.
- **Disputed-finding adjudication:** load `references/cycle-foundation.md`, `references/invariants.md`, `references/review-protocol.md`, and the exact phase gate and rubric that produced the finding; remain read-only and decide only that finding.
- **Landing, publication, or completion evidence:** load `references/cycle-foundation.md`, `references/publication-gate.md`, and `references/invariants.md`. If reconciliation invalidates a planning or implementation gate, add only that gate and its review references.
- **Root integration, facade wiring, API refresh, or submodule promotion:** load `references/cycle-foundation.md`, `references/root-integration-gate.md`, `references/invariants.md`, and `references/handoff-contracts.md`. Add the planning references for root planning, `references/implementation-gate.md` and `references/testing.md` for root behavior implementation, `references/review-protocol.md` with `references/root-integration-review-rubric.md` for root-integration review, `references/implementation-review-rubrics.md` for holistic review, and `references/publication-gate.md` for landing.
- **Authoritative guidance, requirements, or workflow writing:** load `references/design-and-writing.md` and run its deterministic writing checks. Do not dispatch an independent reviewer unless the artifact is a canonical planning artifact or the same change includes an implementation/coding range.
- **Editing this skill:** load `references/skill-maintenance.md` and `references/design-and-writing.md`, then follow their acceptance, minimal-edit, trace, and deterministic-validation protocol. Skill policy and reference edits do not receive an independent reviewer.
- **Cross-repo assignment, candidate return, blocker, or review of one:** also load `references/handoff-contracts.md` alongside the current phase references.

## Iron Rules

- Never add, propose, plan, approve, or retain `unsafe` in Surgeist-owned code.
- Never install, download for execution, bootstrap, update, vendor, or enable external software without the user's explicit permission for that exact acquisition. This includes temporary or project-local packages, dependencies, toolchains, binaries, plugins, extensions, services, containers, models, and package-manager or build commands that would fetch missing third-party artifacts. A request to implement, test, validate, or fix is not installation permission; use already-present tooling in offline/no-fetch mode or return the missing-tooling permission blocker defined in `references/invariants.md`.
- Never edit implementation in the wrong repository. Repository ownership is independent of the current Codex project, task, thread, or parent workspace: root coordinates integration and each leaf implements its own domain.
- Resolve design choices automatically from stated behavior, source evidence, repository precedent, and Surgeist invariants. Ask the user only when materially different product outcomes remain equally supported and choosing one requires authority the user has not delegated; ask one bounded question, never a routine preference menu.
- Detailed desired-state decisions belong in `plans/specs/`; ordered future-cycle boundaries belong in `plans/sequences/`; executable work belongs only in the current just-in-time plan under `plans/cycles/`. Never pre-author later detailed cycle plans.
- Every subagent assignment uses a newly spawned, unique task identity with no inherited turn history. This includes specification, sequence, and cycle-plan review; implementation; fixes; task review; re-review; adjudication; holistic review; and root-integration review. Give it only task-local artifacts. A completed identity receives no follow-up task and serves no later assignment; message only a still-running assignment and interrupt only active work that must stop. Use the harness-specific spawn and cleanup branch below.
- Custom-agent selection is mandatory: use `surgeist-planning-reviewer` for specification, sequence, and cycle-plan review; `surgeist-worker` for implementation, fixes, and authorized diagnostic instrumentation; `surgeist-task-reviewer` for task review and re-review; `surgeist-adjudicator` for disputed-finding adjudication; `surgeist-holistic-reviewer` for implementation-cycle and final root-cycle holistic review; and `surgeist-root-integration-reviewer` for root-integration review. Select the named custom profile for each new zero-history assignment; never substitute `default`, `worker`, `explorer`, or another generic profile. If a required profile is unavailable, return a tooling blocker.
- **Coordinator spawn branch:** inspect the callable multi-agent namespace before the first dispatch. With v2, select the profile through `agent_type`, set a unique `task_name`, set `fork_turns` to `"none"`, and provide a self-contained task-local `message`; idle completed assignments unload automatically. With v1, select the profile through `agent_type`, set `fork_context` to `false`, provide the same task-local `message`, and use the returned `agent_id` as the unique identity; v1 has no `task_name` or `fork_turns`, and the coordinator calls `close_agent` after consuming a terminal result because completed agents retain a slot. In either harness, omit model or reasoning overrides so the selected profile owns them. If the call rejects the exact installed profile name, treat that profile as unavailable; do not fall back to a generic role or merely name the role in the prompt.
- **Coordinator wait cadence:** after each successful subagent spawn, use `wait_agent` with `timeout_ms=900_000` for the coordinator's standard wait. The call returns immediately when the assignment finishes. If independent in-envelope work is ready, complete it before waiting; otherwise wait immediately. Never replace this with repeated short waits, inter-thread status checks, or conversation polling. After a timeout, process any available result and newly unblocked work before another 15-minute wait; when the same assignment still blocks the next gate, wait again instead of ending the coordinator turn.
- Dispatch independent reviewers only for canonical planning artifacts and implementation/coding ranges. A coding range is an implementation change or root-integration range governed by `references/implementation-gate.md` or `references/root-integration-gate.md`; it excludes pure `AGENTS.md`, README, workflow-policy, reference, handoff, status-only, and other non-code documentation changes. Validate those excluded artifacts deterministically without a reviewer.
- Every implementation change uses `surgeist-worker`, test-first evidence where behavior changes, a separate `surgeist-task-reviewer`, and a distinct fresh `surgeist-holistic-reviewer`.
- Every review uses the applicable canonical rubric. Any actionable finding at any severity is `NOT CLEAN` and blocks normal progress until resolved and re-reviewed. Only the canonical, explicitly authorized red-pointer exception can produce its named special state; it never counts as clean completion.
- A holistic review covers the exact implementation-cycle or root-cycle commit range as an integrated result, not individual plan steps. It may inspect surrounding code needed to evaluate that range.
- Branches, worktrees, safety refs, and provenance refs are temporary implementation details. Standard completion lands the reviewed range on local `main`, reruns required gates there, pushes to the upstream remote configured for `main`, reads that remote branch back, proves local `main`, its tracking ref, and observed remote `main` agree, and safely removes every agent-created temporary resource.
- Do not ask the user to choose routine branch, merge, PR, commit, or cleanup options. Make the canonical transition automatically. Never perform a non-fast-forward or history-rewriting push.
- A crate candidate is not ready for root until its final SHA is on the crate's remote `main` and fetchable. Root does not promote unpushed or feature-branch-only work.
- Never claim complete, fixed, clean, integrated, or published without fresh command and Git evidence.

## Completion Boundary

For crate implementation, completion ends after the crate's reviewed cycle is landed and verified on remote `main`, followed by a complete candidate handoff. Root pointer promotion is a separate root cycle unless it was explicitly included in scope.

For root integration, completion ends only after the reviewed root integration range, root checks, root `main` push, remote readback, and a promotion report all succeed.

When a genuine blocker remains, use the blocker contract. Do not convert an incomplete state into a recommendation or a menu of choices.
