---
name: workflow
description: Use for coordinating a complete PISCT planning-to-publication workflow or evidence-backed cross-repository integration through the path-driven coordination plane. For one standalone investigation, coordination operation, worker assignment, review, sprawl review, Rust model, repository guide, root README portal, commit message, Clippy policy, or version transition, use the corresponding focused skill.
---

# PISCT Workflow

Coordinate one bounded change from semantic planning through verified
publication. `$pisct:coordination` owns every persisted lifecycle decision;
frozen prompt envelopes own mutable assignments.

## Establish The Envelope

1. Resolve every repository in user scope. Read its applicable `AGENTS.md` and
   only the manifests, public front doors, policy, planning, and source that own
   a fact needed by the current action. Workspace placement never transfers
   ownership.
2. Freeze the coordinator envelope from explicit user authority and settled
   decisions: objective, repositories, deliverables, mutation classes, entry
   points, non-goals, publication boundary, checks, and stop condition. A new
   dependency, installation, script, generator, mirror, CI/workflow rule, policy,
   or artifact class requires authority in that envelope.
3. Inspect status only in scoped repositories and isolate unrelated work or stop
   with exact evidence.
4. Load `references/invariants.md`, then only the current phase:
   `references/planning-gate.md`, `references/implementation-gate.md`,
   `references/publication-gate.md`, `references/closure-gate.md`, or
   `references/integration-gate.md`. Add `references/design-and-writing.md`,
   `references/handoff-contracts.md`, or `references/skill-maintenance.md` only
   when that work begins. Never preload a later phase or a child role's material.
5. Begin at the canonical project or action path. Plane documents and immutable
   revisions own planning semantics; Git owns source history; generated plans are
   projection only.

This skill is the complete-delivery coordinator and has no dependency on another
general workflow. Repository policy may be stricter and owns mutable product
facts, but never widens the envelope. Complete implementation or integration
authority implies the required planning revisions, reviews, logical commits,
in-envelope publication, and handoff unless excluded; it does not authorize a
new product policy, artifact class, dependency, installation, or remote
attestation.

The coordinator may narrow or sequence work and resolve files inside an allowed
mutation class. Evidence may widen read-only inspection, but no role may add a
repository, deliverable, write objective, or publication target. Inspect the
exact action or range, then affected callers, providers, and public surfaces;
expand only from a concrete violated requirement and stop when every applicable
decision has evidence.

## Route Focused Work

| Work | Route |
| --- | --- |
| Explanation or diagnosis | `$pisct:investigation`; it loads `references/debugging.md` for defects. |
| Live plane operation | `$pisct:coordination`. |
| Rust model/API inside this workflow | Load `references/rust-modeling-guide.md` directly; use `$pisct:rust-modeling` only standalone. |
| Implementation, fix, or instrumentation | Fresh `pisct-worker` governed by `$pisct:worker`. |
| Planning, task, holistic, root-integration, adjudication, or instruction review | Fresh exact profile governed by its matching focused skill. |
| Completed-initiative mechanical review | `pisct-sprawl-reviewer` governed by `$pisct:sprawl-review`. |
| Project-finalization SemVer transition | `$pisct:versioning`. |
| Clippy policy or repository guide | `$pisct:clippy` or `$pisct:agents-template`. |
| Root README portal and companion documentation | `$pisct:readme-template`. |
| Standalone commit-message work | `$pisct:git-commits`. |

For a coordinator-authored commit, load
`../git-commits/references/commit-convention.md` directly. Instruction edits
require `references/skill-maintenance.md`; child roles load their own protocols
and rubrics.

## Path-First Execution

1. Call `coordinator_next` at the smallest scope to select and reserve the
   canonical worktree.
2. Call `coordinator_prompt` for coordinator work. Dispatch worker or reviewer
   work with only its canonical action path; the child calls its prompt tool and
   treats the frozen envelope as complete mutable context.
3. Preserve the generation, revisions, context and check-set digests, Git basis,
   constraints, acceptance, checks, and return contract. No role invents an
   internal identity or reconstructs plane state.
4. Workers and reviewers call their non-persisting verification operation. The
   coordinator calls `coordinator_verify` for required gate evidence and
   `coordinator_submit` for the outcome; the plane derives Git span and paths.
   Verification evidence may be reused only on the exact tree, planning
   snapshot, check-policy digest, and toolchain basis that produced it. No
   path-impact graph substitutes for a gate or authorizes reuse.
5. Read fresh status or select the next action. Stale envelopes, changed Git
   bases, and superseded revisions fail closed.

## Profiles And Cadence

Use only checked-in profiles: `pisct-worker`, `pisct-planning-reviewer`,
`pisct-task-reviewer`, `pisct-adjudicator`, `pisct-holistic-reviewer`,
`pisct-instruction-reviewer`, `pisct-sprawl-reviewer`,
`pisct-sprawl-sub-reviewer`, and `pisct-root-integration-reviewer` when evidence
establishes that topology. The sprawl parent alone may delegate, and only to
fresh bounded sprawl leaves.

Every assignment gets one new clean identity, one canonical path, and no model
or reasoning override. Never reuse a completed identity or substitute a generic
profile. With v2, set exact `agent_type`, unique `task_name`, and
`fork_turns: "none"`; with v1, set exact `agent_type` and `fork_context: false`,
then close the returned identity after its terminal result. If the exact profile
is unavailable, return this diagnostic exactly:

`P14-EXT01: this Codex host does not expose plugin-relative agent-profile registration, so exact PISCT profile dispatch is unavailable.`

Do not substitute a generic agent, copy profiles into a target
`.codex/agents/` directory, edit global Codex configuration, or add an installer
hook. Source validation proves the shipped profiles; it cannot make an
unsupported host register them.

After dispatch, complete independent ready work or call `wait_agent` with
`timeout_ms=900_000`. Process results and newly unblocked work before waiting
again. Do not short-poll, reuse identities, or end while the same live assignment
blocks the next gate.

## Process Ownership And Cleanup

Every worker and reviewer must terminate and wait for every process and session
it starts before returning. The coordinator must close its own processes and
verify cleanup for every known role-owned process before advancing. Repository
policy owns any supported long-running command together with its start, stop,
and audit procedure; absent source-backed commands, do not invent one.

There is no supervisor or global process sweep. An owner or coordinator may reap
one exact known stale process after proving its identity and ownership. Unknown
ownership is a blocker; never kill by command resemblance. Incomplete cleanup
blocks the transition; it is not a test failure and does not invalidate already
established correctness evidence.

PISCT may reopen durable state in a new server process; it cannot rebind a closed
Codex stdio transport. The host owns same-session MCP reload. Never add a PISCT
supervisor or claim automatic reconnect.

## Coordinator Gates

- The coordinator is the sole plane writer; workers and reviewers are read-only
  plane clients. One worktree has at most one active assignment.
- Review each implementation task immediately. Dependents remain ineligible
  until its task review is accepted. Every actionable finding blocks; fixes use
  a fresh worker and the full affected scope receives fresh review.
- Apply `invariants.md`, including ownership, test-first behavior evidence,
  PISCT-owned no-unsafe, no unauthorized acquisition, generated-artifact, Clippy,
  and change-hygiene rules.
- Coordinator-authored commits follow the direct commit convention and
  `commit_validate` before creation and after Git readback. Never bypass hooks,
  rewrite published history, force-push, discard unrelated work, or infer
  publication authority.
- Use the plane-selected branch, merge, commit, and cleanup transition without
  asking for routine preferences. Review boundaries remain distinct: sequence
  review is planning review; task and composed boundary reviews are separate.
- Never claim clean, complete, integrated, generated, or published without fresh
  plane, command, and Git evidence.

## Completion

Advance only through the loaded phase gate. Publication lands the reviewed range
on authority `main`, runs required checks there, pushes without rewriting
history, reads the remote back, and proves expected local and remote state. A
candidate enters cross-repository integration only after its final commit is on
that repository's authority `main` and fetchable; pointer change is separate
owning-repository work unless already authorized.

Return the required state or verdict, its evidence or changed artifacts, then
the next mandatory transition or exact blocker. Do not replace an incomplete
transition with a roadmap or manual bookkeeping. Consolidate duplicate findings;
omit non-actionable commentary unless it materially changes the next action.
