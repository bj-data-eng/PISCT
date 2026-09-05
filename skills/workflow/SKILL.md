---
name: workflow
description: Coordinate complete PISCT planning, implementation, review, and publication through the standalone host, including authorized cross-repository integration. For a standalone investigation, coordination operation, assigned role, Rust model, repository guide, commit message, Clippy policy, or version transition, use the corresponding focused skill.
---

# PISCT Workflow

Coordinate one bounded change from semantic planning through evidenced
publication. `$pisct:coordination` owns use of the standalone host's six tools;
the current declaration and exact frozen assignments own lifecycle authority.
External skills perform repository work before the coordinator records the
corresponding yes/no attestation. The host does not execute that work.

## Establish The Envelope

1. Resolve every repository in user scope. Read its applicable `AGENTS.md` and
   the manifests, public front doors, policy, planning, and source that own facts
   needed by the current action. Workspace placement never transfers ownership.
2. Record the coordinator envelope from explicit user authority and settled
   decisions: objective, repositories, deliverables, mutation classes, entry
   points, non-goals, publication boundary, checks, and stop condition. A new
   dependency, installation, script, generator, mirror, CI/workflow rule, policy,
   or artifact class requires authority in that envelope.
3. Inspect scoped repository state and isolate unrelated work or stop with exact
   evidence. Resolve logical repository attachments separately from physical
   worktree preparation; the plane only observes Git passively.
4. Load `references/invariants.md`, then only the current phase:
   `references/planning-gate.md`, `references/implementation-gate.md`,
   `references/publication-gate.md`, `references/closure-gate.md`, or
   `references/integration-gate.md`. Add `references/design-and-writing.md`,
   `references/handoff-contracts.md`, or `references/skill-maintenance.md` when
   that work begins. Do not preload a later phase or a child role's material.
5. Start with scoped `inspect.status` and follow addressed reads. Accepted
   planning and immutable revisions own semantics; Git owns source history;
   generated plans are projections. Select a draft explicitly when authoring.

This skill is the complete-delivery coordinator and has no dependency on another
general workflow. Repository policy owns mutable product facts and may impose
stricter in-scope requirements. Full delivery authority includes necessary
planning, reviews, and logical local commits unless excluded. External
publication still requires authority for the exact repository and target;
neither checkout nor an attestation prompt supplies that authority.

The coordinator may narrow or sequence work and resolve files inside an allowed
mutation class. Evidence may widen read-only inspection, but no role may add a
repository, deliverable, write objective, or publication target. Inspect the
exact assignment or range, then affected callers, providers, and public
surfaces; expand from a concrete requirement and stop when the applicable
decisions have evidence.

## Route Focused Work

| Work | Route |
| --- | --- |
| Read-only explanation or evidence gathering | `$pisct:investigation`. |
| Defect diagnosis or failed correction | `$pisct:debugging` directly. |
| Live plane operation | `$pisct:coordination`. |
| Rust model/API | `$pisct:rust-modeling`, directly in standalone or assigned work. |
| Test design, regression evidence, or changed behavior | `$pisct:testing`. |
| Implementation, fix, or instrumentation | Fresh `pisct-worker` governed by `$pisct:worker`. |
| Planning, task, holistic, or adjudication review | Fresh exact assigned profile governed by its matching focused skill. |
| Initiative architectural review | Fresh `pisct-architectural-reviewer` governed by `$pisct:architectural-review`. |
| Project-finalization SemVer work | `$pisct:versioning`. |
| Clippy policy or repository guide | `$pisct:clippy` or `$pisct:agents-template`. |
| Root README portal and companion documentation | `$pisct:readme-template`. |
| Every authored commit | `$pisct:git-commits` and its local helper. |
| Authorized noninteractive external commands | `$pisct:process`. |

Instruction changes use `references/skill-maintenance.md` and ordinary task and
holistic review. Integration changes use ordinary task and holistic review with
the integration criteria. Neither requires an additional role type. Behavioral
work uses `$pisct:testing` directly.

## Response-Driven Execution

1. Use the smallest planning scope and follow its returned action, child,
   relationship, and live-owner pages. Copy returned `read`, `select`, `next`,
   and recovery requests without reconstructing guards. Ready offers are
   choices, not reservations.
2. Check that the exact offered role profile is callable. The coordinator uses
   `action.checkout_role` with the returned guarded offer, then dispatches one
   fresh role with only `{workspace, attempt}`. The role calls `inspect.read`
   for that exact address and reads the frozen assignment before acting.
3. Preserve the observed epoch, exact attempt, selected revisions, evidence,
   authorized Git scopes, acceptance, verification profile, and typed result
   contract. The complete frozen planning-review package needs no reconstructed
   planning. Lifecycle assignments may additionally need exact selected
   documents or originating attempts addressed by their frozen evidence.
4. Each assigned role performs only its own work and calls `action.submit_role`
   or `action.return_role` itself. The coordinator never submits or returns on
   its behalf. The coordinator owns planning, checkout, finding resolution,
   repository reconciliation, purge, and attestation.
5. For a ready attestation, finish the external work under its named guidance,
   inspect the resulting evidence, then answer the exact prompt with
   `action.answer_attestation`. `yes` records attested completion; `no` records
   nothing and leaves the prompt pending. Neither answer runs commands.
6. Inspect current state before the next decision. A stale or unknown outcome
   follows the returned recovery: retry the original request unchanged only
   when instructed, otherwise use the provided read. Never patch an epoch or
   guard into an old mutation or assume a lost acknowledgement means failure.

The seven external actions are cycle verification, cycle publication, cycle
cleanup, initiative verification, project finalization, plan generation, and
project publication. The appropriate phase gate below owns their work. The
plane checks its declared passive source-observation policy; it does not verify
test execution, process closure, remote state, or generated bytes.

## Profiles And Cadence

The six assigned profiles are `pisct-worker`, `pisct-planning-reviewer`,
`pisct-task-reviewer`, `pisct-holistic-reviewer`, `pisct-adjudicator`, and
`pisct-architectural-reviewer`. Every assignment gets one new clean identity and
the exact profile, with no model or reasoning override. For the current agent
interface, use the exact `agent_type`, a unique `task_name`, and
`fork_turns: "none"`. No assigned role delegates subreviewers or implementation.

Checked-in profile TOML is packaging evidence, not proof of live availability.
If the exact profile is unavailable, report the requested profile and observed
host rejection as a dispatch blocker. Do not substitute a generic production
agent, copy profiles into a target repository, edit global configuration, or
invent a registration or installation procedure.

After dispatch, do independent ready work or wait for the role result using the
available event wait. Process completed results and newly ready work before
waiting again. Keep waits within the host's interaction limits, avoid short
polling, and do not end while an active assignment remains the current gate.

## Process Ownership And Cleanup

Run already-authorized noninteractive checks and repository commands through
`$pisct:process`; its missing or incompatible executable is a packaging blocker.
Use already-present tooling and the repository's offline, locked, frozen, or
no-fetch modes. The wrapper does not choose checks or authorize an operation.

Every worker and reviewer must await completion and cleanup of every process or
session it starts before submitting or returning. The coordinator closes its
own processes and accounts for every known role-owned process before advancing.
Repository policy owns long-running commands and their supported start, stop,
and audit procedures; do not invent them.

An owner or coordinator may reap one exact known stale process after proving its
identity and ownership. Unknown ownership is a blocker; never kill by command
resemblance or perform a global sweep. Incomplete cleanup blocks handoff without
turning successful correctness evidence into a test failure. After cycle
publication and remote readback, perform applicable `cargo clean` under the
publication gate before attesting cycle cleanup.

## Coordinator Gates

- Review each implementation task promptly. Follow declared dependencies;
  numeric path order creates no dependency. Parallel work needs independent
  eligible actions and physical write isolation owned outside the plane.
- Blocking findings keep the affected gate open. Advisory findings may accompany
  acceptance and never grant implementation authority. The coordinator binds
  required corrections through current typed finding-resolution transitions,
  then obtains the affected fresh reviews.
- Apply `references/invariants.md`, including ownership, task RED/GREEN, PISCT-owned
  no-unsafe policy, no unauthorized acquisition, generated-artifact discipline,
  Clippy policy, and change hygiene.
- Use `$pisct:git-commits` to validate authored messages before commit creation
  and after reading the actual Git object. Preserve logical commits. Never
  bypass hooks, rewrite published history, force-push, or discard unrelated work.
- External check reuse requires evidence that the relevant source, selected
  planning, command definition, and toolchain/environment still match the
  successful run. This is an agent assessment, not a promise that the plane
  records check-policy or toolchain digests.
- Never claim clean, complete, integrated, generated, or published without the
  applicable current plane, command, and Git evidence. An attestation receipt
  proves the recorded answer, not independent verification of the external work.

## Completion

Advance through the current phase gate and the returned ready actions.
Publication lands the reviewed range on the repository's authority branch,
runs the applicable checks, pushes without rewriting history, and reads back
the remote. A source candidate enters cross-repository integration only after
its exact commit is published and fetchable; pointer changes belong to their
owning repository and authorized scope.

Return the state or typed verdict, evidence or changed artifacts, and the next
mandatory transition or exact blocker. Missing repository-owned execution or
generation tooling is a blocker, not permission to invent an effect tool or
manually maintain generated planning.
