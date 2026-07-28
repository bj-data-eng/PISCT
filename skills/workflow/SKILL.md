---
name: workflow
description: Use for coordinating a complete Surgeist planning-to-publication workflow or cross-repository/root integration through the path-driven coordination plane. For one standalone investigation, coordination operation, worker assignment, review, sprawl review, Rust model, repository guide, commit message, Clippy policy, or version transition, use the corresponding focused skill.
---

# Surgeist Workflow

Coordinate one bounded Surgeist change from semantic planning through verified
publication. Use `$surgeist-agent:coordination` for every persisted lifecycle
decision; mutable task data comes from frozen coordination prompt envelopes.

## Establish Context

1. Resolve the owning root or leaf repository from the user scope. Read its
   `AGENTS.md`, manifest, public front door, directly relevant source, and
   committed command policy. Repository placement in a parent workspace does not
   transfer ownership.
2. Derive one immutable coordinator envelope: objective, repositories,
   deliverables, allowed mutation classes, non-goals, publication boundary,
   checks, and stop condition. Read-only discovery may follow concrete evidence;
   mutation never widens with discovery.
3. Inspect status only in scoped repositories and preserve unrelated work. If it
   cannot be isolated, stop with exact evidence.
4. Load `references/invariants.md` and `references/canonical-gate.md`. Load
   `references/debugging-and-testing.md` for defects,
   `references/design-and-writing.md` for planning or instruction work,
   `references/review-rubrics.md` for review, and
   `references/handoff-contracts.md` for cross-repository transfer.
5. Start from the canonical project or bounded action path. Turso documents and
   immutable revisions are semantic authority; generated `plans/Pxx-*` files are
   deterministic Git projection only. Git remains source-history authority.

This workflow has no dependency on another general development workflow.

## Route Focused Work

- Read-only explanation or diagnosis: `$surgeist-agent:investigation`.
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
- `surgeist-holistic-reviewer` for one complete cycle;
- `surgeist-instruction-reviewer` for instruction consistency;
- `surgeist-sprawl-reviewer` for initiative-wide sprawl synthesis;
- `surgeist-sprawl-sub-reviewer` only for one parent-assigned partition; and
- `surgeist-root-integration-reviewer` for root integration.

Every assignment uses a fresh clean context and receives only one canonical path.
Completed identities receive no follow-up assignment. No generic-profile
fallback is allowed. The sprawl parent is the sole delegation exception and may
spawn only fresh sprawl sub-reviewers for bounded read-only partitions.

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
  complete affected scope receives a fresh review. Holistic review covers the
  composed cycle result.
- Keep reviewer behavior read-only even when its sandbox permits commands.
- Only the coordinator may install or update the plugin or request a Codex
  restart. Restart only after all reviewed publication work is complete.
- Never claim complete, clean, integrated, generated, or published without
  current plane, command, and Git evidence.

## Completion

Follow `references/canonical-gate.md` through planning review, implementation,
task review, holistic cycle review, initiative sprawl review, SemVer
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
