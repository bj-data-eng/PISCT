# Canonical Surgeist Gate

## Contents

1. Definitions
2. Intake, isolation, and coordination plane
3. Planning artifacts and thresholds
4. Implementation-cycle gate
5. Automated landing and publication
6. Root integration and pointer promotion
7. Allowed coordinator edits
8. Genuine blockers
9. Completion evidence

## 1. Definitions

- **Implementation change:** any change to Rust source, behavior-bearing tests, manifests, features, build or generator logic, generated outputs, snapshots, fixtures, facade adapters, or integration wiring. A mechanical submodule pointer move is handled by the root integration gate.
- **Specification:** the reviewed initiative-wide desired-state contract: resolved architecture, public API and type model, behavior and error matrices, and code/test outlines.
- **Implementation sequence:** the reviewed ordering contract for a multi-cycle or cross-repository initiative. It names cycle boundaries and dependencies but contains no executable task plans.
- **Cycle plan:** the reviewed, just-in-time executable contract for exactly one current cycle.
- **Planning packet:** the exact reviewed specification sections, required implementation-sequence entries, and current cycle plan supplied to a worker or reviewer. A one-task brief replaces this packet only under the exception below.
- **Reviewed revision:** a planning artifact's path plus the normalized semantic-content SHA-256 inspected by its reviewer and its commit SHA when committed. For a cycle plan, hash normalized content after replacing the one Header status value with the literal `<administrative-status>`; record the actual status separately. Status-only transitions therefore preserve the reviewed semantic revision.
- **Cycle:** one bounded implementation effort in one repository, from its recorded base through any current-cycle planning changes, tasks, review fixes, and integration commits.
- **Cycle base:** the commit immediately before the cycle's changes on the final upstream base.
- **Cycle head:** the final reviewed commit that contains the cycle.
- **Exact cycle range:** `cycle_base..cycle_head`.
- **Task range:** an ordered list of one or more exact, non-overlapping full-SHA commit spans containing only one cycle-plan task's implementation and later fixes. The initial worker contributes one span; each later fix appends another. A task range may therefore be discontiguous and excludes intervening status commits and other tasks.
- **Clean review:** the canonical reviewer returned `CLEAN`, with no actionable finding and no material inspection limitation.
- **Candidate SHA:** the immutable, reviewed `cycle_head` delivered to the next coordinator.
- **Observed remote-main SHA:** the remote `main` tip at a named readback. It normally equals the candidate SHA; if later work landed concurrently, it may be a descendant.
- **Authority remote:** the remote configured by local `main@{upstream}`. Record its name, URL, upstream branch, and local tracking ref. Surgeist publishes to branch `main`; a differently configured upstream branch is a configuration blocker rather than an implicit retargeting.
- **Published:** the candidate was accepted by or is already reachable from the authority remote's `main`; after a fresh readback, local `main`, its authority tracking ref, and the observed remote-main SHA agree, and the candidate is equal to or an ancestor of that SHA.
- **Coordination projection:** the rebuildable current-state view exposed by the local `surgeist-telemetry` MCP server. It schedules work and indexes evidence; it never replaces canonical planning content or Git topology.

The lifecycle is:

```text
INTAKE -> SCOPED
       -> SPEC_CLEAN (when persisted planning is required)
       -> SEQUENCE_CLEAN (when multi-cycle or cross-repository)
       -> CYCLE_PLAN_CLEAN
       -> TASK_CLEAN for every task
       -> CYCLE_CLEAN
       -> LANDED_ON_MAIN
       -> MAIN_GATES_GREEN
       -> REMOTE_VERIFIED
       -> HANDOFF or COMPLETE
```

No later state implies or excuses an earlier one.

## 2. Intake And Isolation

1. Resolve every owning repository inside the immutable coordinator envelope. Root coordinates integration; a leaf implements its own code. A parent workspace supplies access but owns neither role merely by containing repositories.
2. Run status in every repository placed in scope. Record current branch, `HEAD`, upstream, and any pre-existing changes.
3. Resolve the authority remote from local `main@{upstream}` and require its upstream branch to be `main`. Record the remote name, URL, and tracking ref, then fetch that exact remote branch. Before a new cycle, require local `main` to equal the authority tracking ref unless differing commits have complete evidence from an unfinished verified cycle. Finish that prior publication first. Never mix unknown local commits into a new push.
4. Prefer the clean current `main` for one sequential cycle. Use an agent-owned `codex/` branch and worktree when the current workspace is dirty, parallel work truly requires isolation, or the user explicitly requested isolation.
5. Never move, discard, stash, commit, or publish unowned changes. If isolation cannot preserve them, report a blocker.
6. Record the canonical repository worktree that is authorized to land `main`; it may be used but is never a cleanup target. Record every temporary worktree, branch, safety ref, and provenance ref in a per-cycle resource ledger with unique resource ID, type, creator/coordinator, exact absolute path or ref, branch/starting SHA when applicable, creation command, expected contents, ownership-transfer state, and type-specific cleanup command.
7. Record the initial cycle base before creating or materially changing this initiative's planning artifacts or implementation commits.
8. Resolve the active planning packet from the explicit user request, reviewed artifact revisions, sequence state, and cycle-plan status. Never infer that unchecked boxes or the newest legacy filename make an artifact active.

Branches and worktrees do not change the completion contract. They are temporary execution mechanisms, never deliverables.

### 2.1 Coordination Plane

Use the local MCP plane for every persisted planning pipeline, implementation
cycle, implementation review, cross-project handoff, and root integration. Pure
read-only source investigation and this skill's own maintenance protocol may run
without creating execution state. If the required MCP tools are unavailable for a
tracked cycle, do not substitute direct Turso access, plan checkboxes, chat history,
or an ad hoc ledger; return the canonical missing-tooling blocker before spawning
or mutating product work.

Authority is deliberately split:

- canonical specifications, sequences, cycle plans, and one-task briefs own intent,
  acceptance, dependencies, and invalidation;
- `get_work_queue` owns the current hierarchy, claims, blockers, eligibility, and
  next-work projection;
- `get_timeline` and the append-only event ledger are audit evidence, not a source
  from which an agent reconstructs current state;
- Git owns commit ancestry, parents, ranges, diffs, and repository truth;
- `get_review_commits` indexes current and historical full attributed commit IDs
  for a requested hierarchy scope but never proves their topology.

Model one storage and concurrency partition as a workspace. Model every autonomous
root or leaf repository as a project; a project remains autonomous even when root
is another project in the same workspace. Every coordination-run owner and
participant must be registered in that run's workspace. Register root and every
participating leaf as separate projects in one shared coordination workspace for
root/intercrate work. A repository is unique within one workspace but may be
registered independently in another. The required execution hierarchy is
`project -> initiative -> sequence -> cycle -> task`. A sequence entity is always
present after the initiative even when a one-cycle initiative does not need a
persisted sequence document. Human codes and ordinals may change; server-issued
UUIDv7 identities do not.

Register reviewed work in this order:

1. Read `get_work_queue` and reuse matching entities by stable identity. Create the
   project and initiative only when absent.
2. After a specification is `CLEAN`, publish its normalized semantic revision and
   digest. For the one-task brief exception, publish the verified normalized brief
   and digest as the initiative revision.
3. After any required implementation-sequence review is `CLEAN`, create or reuse
   the corresponding sequence and bind it to the exact revision owned by that
   initiative or its containing project. For a one-cycle initiative or one-task
   brief, create the required `S01` execution
   sequence after its upstream contract is ready even though no sequence document
   exists.
4. After the current cycle plan is `CLEAN`, create or reuse its cycle and ordered
   tasks with every canonical dependency declared. For a one-task brief, create
   `C01/T01` from the immutable brief.
5. Compare the resulting projection to the reviewed artifacts before any claim.
   A hierarchy mismatch is a coordination defect, not permission to reinterpret a
   plan.

The coordinator owns hierarchy creation, revision adoption, cycle rebasing,
claims, task state, archival, and handoff lifecycle mutations. A worker may only
attribute its own committed full Git object IDs to its assigned task with
`record_git_commit`; if its tool surface cannot do so, it returns the SHAs and the
coordinator records them before review. Reviewers remain read-only.

Attribute each commit once at its narrowest review scope. Attribute task and fix
commits to their task. Attribute every other commit inside an exact cycle range,
including planning and status commits, directly to that cycle after the cycle
exists. Attribute a commit outside any cycle to the owning sequence, initiative,
or project. Do not duplicate one SHA across an ancestor and descendant merely to
make it visible: recursive aggregation already exposes descendant commits to every
parent scope. Attribution is append-only: when Git legitimately rewrites a local
candidate during the canonical rebase gate, retain the old attribution, record the
mapped replacement SHA, and preserve the old/new range-diff evidence. Reviewers
select the current scope by Git reachability and the assigned exact range; every
excluded attribution must map to a recorded superseded range.

For every mutation:

1. Read a fresh projection and take `get_work_queue.as_of_sequence` as
   `expected_workspace_sequence`.
2. Use one unique `command_id` for one intended command. Reuse it only to retry the
   byte-for-byte same command after an uncertain transport result.
3. On a stale-cursor rejection, read the projection again, revalidate that the
   command is still legal and in scope, and issue the revised command under a new
   `command_id`. Never change input under an existing id.
4. Read the projection after the mutation and verify the intended state before
   spawning, reviewing, or advancing another gate.

Never query or edit the Turso database directly. Never derive current state by
replaying events in an agent. Projection repair and event replay belong to the
server.

## 3. Planning Artifacts And Thresholds

Use the planning pipeline `specification -> implementation sequence when required -> current cycle plan`. Persist that pipeline before code when any condition is true:

- more than one independently reviewable implementation task;
- a public API, public error, feature, or type-modeling change;
- behavior spanning modules or repositories;
- dependency, generated-artifact, snapshot, fixture, or migration work;
- root facade, adapter, API-artifact, or submodule-pointer integration;
- the user requests a plan.

Before writing the specification, resolve every material open design decision with
the bounded procedure in `design-and-writing.md`. Select from evidence and
invariants automatically. Ask the user only when tied alternatives create
materially different product behavior or public commitments and no available
evidence supplies the missing authority. Record resolved decisions in the
specification; do not persist a separate brainstorm artifact.

A task qualifies for the one-task brief exception only when every statement is true:

- it fixes one already-understood behavior defect;
- it is confined to one owning crate and one coherent module/test surface;
- it changes no public API/type model, dependency, feature, generated artifact, migration, facade, adapter, or submodule pointer;
- it requires no unresolved product or architecture choice;
- one worker and one logical implementation commit can complete it.

When the exception applies, the brief must name the defect, expected behavior, owning files/module, regression test, constraints, acceptance criteria, and exact command set derived from the same local `AGENTS.md`, README/task runner, CI, Cargo feature, generator, API/semver, dependency, and MSRV inventory required for a planning packet. Normalize it as UTF-8 with LF line endings, no trailing line whitespace, and exactly one final newline; give the full text a stable ID and SHA-256 digest. Record both and supply identical text/digest to worker and reviewer. Preserve the full normalized brief in the completion record. A one-task brief receives no specification, sequence, or cycle-plan review, but the task reviewer verifies the contract and digest.

Otherwise persist the planning pipeline.

Normalize every planning artifact the same way. Compute its reviewed revision exactly as defined above and record that revision with the review verdict. Planning reviews are task-local evidence; do not persist review transcripts or handoff chatter as planning documents.

### 3.1 Specification

Write the specification first at `<design-owning-repo>/plans/specs/<initiative>.md`. A single-crate initiative is designed in that crate repo. A cross-crate initiative is designed in the root coordination repo; do not copy an authoritative spec into leaf repos.

The specification settles the initiative before executable planning. It contains only the material sections applicable to the work:

- outcome, non-goals, ownership, current evidence, constraints, and architectural boundaries;
- public front-door API, compatibility classification, semantic types and phases, invariants, conversions, state transitions, commands/events, errors, and capability contracts;
- behavior, error, state-transition, fake/real, feature, dependency, and artifact matrices where relevant;
- concrete module/API/code outlines and named test outlines detailed enough that workers need not redesign while coding;
- docs/examples, MSRV, dependency, generated-artifact, root-integration, and migration implications;
- stable section identifiers and finite initiative acceptance criteria.

The specification owns decisions, not execution. Exclude task ordering, commit choreography, copied workflow gates, review templates, execution logs, contingency catalogs, and broad future roadmaps. There is no minimum length. About 1,000–1,200 physical lines is normal for a genuinely detailed initiative; 3,000 physical lines is a hard ceiling, never a target. If a coherent spec cannot fit, split it automatically into a short initiative index and bounded specs along a durable ownership, phase, or API boundary. Never split merely to evade the ceiling, and never create a reference chain deeper than index to spec section.

Obtain a separate clean specification review from a newly spawned `surgeist-planning-reviewer` before writing the implementation sequence or cycle plan.

### 3.2 Implementation Sequence

After the specification is clean, write `<design-owning-repo>/plans/sequences/<initiative>.md` when the initiative requires more than one cycle or crosses repository boundaries. Only a one-cycle, single-repository initiative skips this artifact and proceeds directly from specification to cycle plan.

For each ordered cycle, record a stable cycle ID, owning repository, bounded outcome, exact specification sections, prerequisites, entry state, exit evidence, and cross-repository or root handoff. The sequence expresses dependency order only. It contains no task steps, code outline, test outline, exact commands, commit plan, review template, execution status, or detailed future-cycle plan.

An implementation sequence is at most 400 physical lines. If the ordered initiative cannot fit, split the initiative at a durable phase boundary and give each phase its own specification and sequence instead of expanding the document. Obtain a separate clean sequence review from a newly spawned `surgeist-planning-reviewer` before writing the first cycle plan.

### 3.3 Current Cycle Plan

Write only the next ready cycle at `<cycle-owning-repo>/plans/cycles/<initiative>-<cycle-id>-<outcome>.md`. Use the cycle ID from the sequence; for a one-cycle initiative use `C01`. A cycle plan is a finite executable bridge from the reviewed desired state to code and has exactly this shape:

1. **Header:** title, cycle ID, owning repository, status (`draft`, `reviewed`, `in_progress`, `complete`, or `superseded`), cycle base, exact reviewed specification path/revision and section IDs, exact reviewed sequence path/revision and entry when present, and bounded outcome.
2. **Boundary:** explicit non-goals plus only the current-state evidence, assumptions, constraints, ownership, and resolved decisions needed for this cycle.
3. **Impacts:** one compact record covering public API classification, dependencies/features, generated artifacts, docs/examples, MSRV, root follow-up, and confirmation that owned code remains free of `unsafe`; write `none` or `unchanged` rather than adding empty sections.
4. **Tasks:** a small ordered sequence. Each task records files/area, intended behavior/outcome, RED evidence, acceptance criteria, exact commands, dependencies, and intended commit.
5. **Completion:** observable cycle acceptance, exact final command list, required handoff, and any genuine unresolved blocker.

One cycle contains at most eight tasks and its plan at most 400 physical lines. The cycle plan contains no detailed design rationale and no later-cycle task detail; future work remains one bounded entry in the reviewed sequence. Reference exact specification and sequence sections instead of copying them. Task names state bounded outcomes; verbs such as “improve,” “refactor,” or “handle edge cases” require an explicit object and observable limit.

Planning stops when a competent worker can start without inventing a product or architecture decision and completion is objectively observable. Give each worker and reviewer the current cycle plan plus only the exact referenced specification sections and sequence entry needed for that assignment. Do not hand them an entire large spec by default. Planning references are one hop: a cycle plan may point to exact spec/sequence sections, but those sections may not delegate required decisions to another planning document.

Obtain a separate clean cycle-plan review from a newly spawned `surgeist-planning-reviewer` before implementation. Write a later cycle plan only after the preceding cycle is landed, published, remotely verified, and handed off; then record the new cycle base and confirm the reviewed specification and sequence remain valid. Never pre-author later detailed cycle plans.

Any non-status-only change to a reviewed planning artifact creates a new semantic revision and requires a fresh `surgeist-planning-reviewer` review of that artifact. Downstream reviews are invalidated only by material changes: specification changes to objective, boundary, ownership, API/model, behavior/error/test contract, or cycle decomposition invalidate the affected sequence and cycle-plan reviews; sequence changes to order, ownership, dependency, entry/exit evidence, or handoff invalidate affected cycle-plan reviews; cycle-plan changes to scope, task acceptance/order, dependency/feature/artifact handling, command set, landing, or handoff invalidate its review. If a material change alters the contract of an implemented or reviewed task, stop, return the cycle plan to `in_progress`, use a fresh `surgeist-worker` to reconcile it, append the fix span to that task's ordered range, rerun its acceptance evidence, and obtain a fresh `surgeist-task-reviewer` review of the complete ordered task range; invalidate and repeat the `surgeist-holistic-reviewer` review for any affected cycle. Invalidation is transitive through every gate that consumed the superseded revision.

Mirror that revision transition without replacing execution identities. Publish the
new immutable revision, use `adopt_spec_revision` to change the sequence default for
future work, and use `rebase_cycle` only for an affected incomplete cycle after its
required planning re-review. Rebase retains the cycle and task UUIDv7 identities;
it does not create replacement tasks or erase their history. Never rebase a
completed cycle. Projection rebasing records the new target and never weakens the
transitive invalidation and re-review rules above.

Cycle-plan status transitions are administrative but auditable: `draft` before cycle-plan review, `reviewed` after its clean verdict, `in_progress` before the first implementation task, and `complete` in a separate coordinator-owned status-only planning commit after all task acceptance criteria and task reviews are clean but before final checks and holistic review. If holistic review or a final check fails, make a status-only `in_progress` commit before corrective implementation; after the fix is task-clean, make a new status-only `complete` commit before repeating final checks and holistic review. These administrative commits are part of the cycle range but not a task range and do not change the reviewed semantic revision. Publication is recorded in the handoff, so no post-publication status commit exists.

Legacy plans are inert evidence, not active planning packets. Never select, adopt, or reinterpret one implicitly. When the user explicitly asks to continue an old plan, adapt its still-valid material into new artifacts under `plans/specs/`, `plans/sequences/`, and `plans/cycles/`, then run the normal reviews before implementation. Leave the original untouched unless the user explicitly requests moving or rewriting it.

## 4. Implementation-Cycle Gate

The coordinator owns enforcement of the user-defined envelope, sequencing,
evidence, and Git integration. It may not expand that envelope and does not
implement code.

Every assignment in this gate is a new zero-history spawn with a unique task identity and `fork_turns="none"`. This applies to specification, sequence, and cycle-plan reviewers; workers; fixes; task reviewers; re-reviews; adjudicators; holistic reviewers; and root-integration reviewers. Never reactivate a completed identity with a follow-up task or reuse it for another assignment. A message may steer only its current running assignment; interrupt only active work that must stop. Idle agents need no manual cleanup.

The coordinator may expand or replace a worker or reviewer assignment when concrete
evidence shows more task-local inspection or work is necessary, but only inside the
immutable coordinator envelope. The revised assignment may add supporting
read-only repository scope, but it cannot introduce write authority in another
repository, a new deliverable or mutation class, a policy/tooling artifact, or a
publication target. The worker or reviewer never performs that expansion
autonomously.

For a defect task, the `surgeist-worker` receives the confirmed cause, owning boundary,
reproduction, hypothesis/probe evidence, and required regression behavior from
`debugging-and-testing.md`. A failed corrective implementation returns to that
diagnosis gate. After three consecutive failed corrections for the same symptom,
reopen ownership, model, architecture, and specification assumptions before
another correction.

Before each implementation spawn, the coordinator reads `get_work_queue`, confirms
that the task is eligible inside the coordinator envelope, independently checks its
write ownership and isolation, and atomically claims it with `claim_next_task`. Use
a lease intended to cover the complete task gate, not merely the first worker turn.
Keep the claim through implementation, any fix spans, task review, and the
coordinator's acceptance rerun. Lease expiry alone never proves abandonment and
never authorizes evidence disposal.

### 4.1 Failed-Assignment Recovery

Projection actor IDs are audit labels, not authenticated or durable agent
sessions. The coordinator may replace a failed assignment without pretending to
be its prior actor only through this recovery gate:

1. Establish a recovery trigger. Accept an explicit terminal agent result,
   `errored`, `shutdown`, or `not_found` status, or a coordinator-issued interrupt
   followed by terminal confirmation. A wait timeout, expired lease, missing chat
   update, or slow command alone is insufficient. Record the exact trigger and
   assignment identity.
2. Freeze the task and every overlapping assignment. Do not release, reclaim,
   spawn a replacement, clean a worktree, or advance a dependent. If the old
   assignment is still active, interrupt or close it and wait for terminal state;
   never let old and replacement workers write concurrently.
3. Read a fresh `get_work_queue` projection and record its cursor, task status,
   `claimed_by`, lease, blocker, and hierarchy identity. If another coordinator
   has already recovered or completed the task, stop and reconcile that state
   instead of issuing another recovery.
4. Reconcile every resource granted to the failed assignment against the cycle
   resource ledger: worktree path and status, branch and HEAD, safety/provenance
   refs, commits since the assigned base, staged and unstaged changes, and
   untracked files. Preserve dirty or uncertain state in place. Never reset,
   clean, delete, or overwrite it. Prove no surviving process or assignment still
   owns the resource before transferring it.
5. Resolve every discovered commit in Git and compare it with
   `get_review_commits` for the task. Record any attributable missing full SHA at
   the task, retain already recorded SHAs, and record the exact dirty-worktree or
   patch evidence that a replacement must inspect. Do not convert uncommitted
   work into coordinator-authored implementation.
6. Read the projection again and call `recover_task` once with that fresh cursor,
   the exact displaced `claimed_by`, a new coordinator audit identity, a lease
   covering the remaining task gate, and a reason referencing the recovery
   evidence. The operation must atomically change a `claimed` or `blocked` task to
   `claimed`, record the displaced actor and prior state, and clear the old
   blocker. On stale cursor, owner mismatch, or changed task state, restart at
   step 3; never impersonate the displaced actor or fall back to an ordinary
   state transition.
7. Spawn one new zero-history `surgeist-worker`. Give it the original task
   contract plus the reconciled base, preserved worktree or clean replacement
   path, all discovered commits and dirty evidence, required commands, and an
   explicit instruction to accept, complete, or replace prior work deliberately.
   Never reuse the failed assignment identity or imply that prior unverified work
   is accepted.
8. Append the replacement's commits to the same ordered task range, reconcile all
   attributions again, and run a new `surgeist-task-reviewer` over the entire
   accumulated range. Resume the normal task gate only after that review and the
   coordinator acceptance rerun are clean.

Recovery is an auditable ownership transfer, not task completion, rollback, or a
way around dependency order. A blocked task recovered under this gate returns to
`claimed`; if its underlying blocker remains, the new coordinator records a new
canonical blocker after inspecting it.

To form a concurrent wave, claim each task separately against a newly read cursor.
Projection eligibility is necessary but not sufficient: every member must also be
dependency-independent, use a disjoint repository or agent-owned worktree, have an
explicit non-overlapping write set, and avoid a shared mutable generator or
order-sensitive integration surface. Spawn the smallest useful wave, normally two
or three tasks. Integrate results in canonical task order. Any conflict resolution,
patch transformation, or semantic adjustment is implementation work and reopens
the affected review gate.

For each cycle-plan task, or for the one-task brief:

1. Spawn one new `surgeist-worker` and give it only the scope envelope, task contract, repository path, relevant files, base SHA, constraints, commands, and stop condition. Tell the worker to preserve unrelated work and stay in the owning repository.
2. For behavior work, require RED-GREEN-REFACTOR evidence:
   - add or adjust the smallest focused regression/behavior test first;
   - run it and show that it fails for the expected missing behavior, not a setup error;
   - make the minimum implementation pass;
   - refactor only while the focused test stays green.
3. Pure documentation, generated-output refresh, or mechanical configuration work uses its authoritative check instead of an artificial test. A behavior-preserving refactor first establishes adequate characterization coverage.
4. The worker runs focused tests plus applicable format, Clippy, feature, snapshot, generator, API, semver, dependency, and MSRV checks. The worker reviews the diff, commits one logical task point, attributes every full commit SHA to the assigned task, and reports its exact assignment span, command results, and status. The coordinator verifies the attribution and appends that span to the task's ordered range.
5. Read `get_review_commits` for the task and resolve every attribution in Git. Require the attributions inside the current ordered task range to equal every commit in that range; require any attribution outside it to map to a recorded superseded range and remain unreachable from the current task heads. Spawn a new separate `surgeist-task-reviewer` with that projection result, the task rubric, the supersession mapping when present, and the exact ordered task range. Any `NOT CLEAN` result goes to another newly spawned `surgeist-worker` for a focused fix, new evidence, and another logical commit; attribute and append its assignment span, then use a newly spawned `surgeist-task-reviewer` to re-review the entire updated ordered task range.
6. The coordinator independently confirms status, reruns the task's acceptance commands, and reads the projection again. Only then set the task to `completed`; any declared dependent remains ineligible until this transition succeeds.
7. If work cannot continue, set the task to `blocked` with the canonical blocker reference or release it only after proving that no active assignment or unintegrated commit remains. Never use lease expiry as task completion or evidence disposal.

“Applicable” is not discretionary: use the exact planning-packet or brief command set. At minimum, Rust source/test work runs owning-package tests, Clippy with warnings denied, and format check; feature work runs every supported affected combination; public API work runs configured API/semver checks; dependency work runs configured policy/MSRV checks; generated/snapshot work runs its authoritative refresh and check commands.

If implementation began without its required reviewed planning packet or immutable brief, stop and restart the cycle from its recorded base after creating the missing contract. If behavior code preceded RED evidence, do not fabricate retroactive TDD: in clean isolation, apply the test alone to the original base, demonstrate the expected RED, then let a newly spawned `surgeist-worker` implement from that state. Prior implementation may inform diagnosis but is not accepted as the reviewed task range. A missing post-implementation review uses a newly spawned `surgeist-task-reviewer` against the existing exact range.

After every task is clean:

1. For a persisted cycle plan, make its separate status-only `complete` commit. Set `cycle_head` to the current commit, then attribute that commit and every other non-task commit in `cycle_base..cycle_head` directly to the cycle. Inspect `cycle_base..cycle_head` plus the resulting source.
2. Run the repository's complete final command set and confirm a clean worktree. A source-changing formatter, generator, snapshot refresh, or fix returns the plan to `in_progress`; route the change through a newly spawned `surgeist-worker` and then a newly spawned `surgeist-task-reviewer`, restore `complete`, reset `cycle_head`, and repeat this step.
3. Read `get_review_commits` for the cycle and resolve every attribution in Git. Require the attributions inside `cycle_base..cycle_head` to equal every commit in that exact range; require any attribution outside it to map to a recorded superseded range and remain unreachable from `cycle_head`. Spawn a distinct, clean-context `surgeist-holistic-reviewer` who did not coordinate, implement, task-review, adjudicate, or perform root-integration review in the cycle. A planning-only reviewer role remains eligible only as prior experience under a different identity; this assignment still uses a new `surgeist-holistic-reviewer` identity and receives only the current cycle plan, its exact referenced specification/sequence sections and reviewed revisions, the exact range, scoped projection result and supersession mapping, final command evidence, and task verdict artifacts—not worker or reviewer narrative summaries. Use the holistic rubric and exact cycle range. This gate remains distinct even for a one-task cycle.
4. Route a localized holistic finding to a newly spawned `surgeist-worker` under its existing task, append the fix span, and use a newly spawned `surgeist-task-reviewer` to re-review the complete updated ordered task range. For a finding spanning tasks, append a bounded integration-fix task only when the cycle has fewer than eight tasks. At eight tasks, revise and re-review the cycle plan with a newly spawned `surgeist-planning-reviewer` to reopen or expand the smallest affected existing task, then append the fix span and re-review that complete ordered task range; never create a ninth task or defer a correctness finding. Materially changed planning artifacts follow the transitive invalidation rules first. Then repeat final checks and `surgeist-holistic-reviewer` review over the updated complete range.
5. Once holistic review is `CLEAN`, rerun the complete final command set and confirm the exact reviewed head and clean worktree. Any source change invalidates the head and returns to step 2.

Every final command set includes an unsafe-absence gate over all Surgeist-owned Rust source, not only the diff. Build an explicit owned-file manifest from tracked `*.rs`, non-ignored untracked `*.rs`, and any authoritative generated-Rust roots named by local policy; exclude dependency/vendor and build-cache roots. At root, build this manifest separately for root and every pinned Surgeist submodule. Run compiler-enforced `forbid(unsafe_code)` checks where configured and scan each manifest with:

```sh
rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{' <owned-rust-files...>
```

Also run the owning Clippy matrix with `-F unsafe-code` in addition to warnings denied. Inspect and classify every textual match; comments or policy declarations are not executable unsafe. Record both commands and their outcomes. Any executable match blocks completion even when pre-existing.

## 5. Automated Landing And Publication

Standard Surgeist completion publishes the reviewed cycle to `main` on the recorded authority remote. Do not offer a PR/merge/keep-branch menu and do not wait for a routine user choice.

1. Fetch and query `main` on the authority remote immediately before landing. Record that full SHA as `expected_remote_sha` and refresh the authority tracking ref.
2. If it moved from the cycle base, preserve the old base/head and every ordered task range. Create a cycle-owned safety ref `refs/surgeist/<resource-id>/pre-rebase` at the old head and add it to the resource ledger. Require a clean linear candidate range, then rebase the current candidate in place—on `main` when the cycle ran there, otherwise on its agent-owned branch—using no autostash, no automatic update of other refs, and no automatic rerere staging. Never rewrite remote refs or remote history.
3. After every rebase, prove no commit was dropped, reordered, squashed, or transformed by mapping the old and new ordered commits with stable patch IDs and inspecting `git range-diff`. Remap every span in every ordered task range to full new SHAs, record each mapped replacement SHA against the same task or cycle entity, and preserve the old attributions as superseded provenance. Repeat every task review with a new `surgeist-task-reviewer` against those exact ordered ranges, even when patches are equivalent. Update and commit the cycle plan's cycle-base metadata, then re-run cycle-plan review with a new `surgeist-planning-reviewer` against the new base; re-review the specification or sequence with another new `surgeist-planning-reviewer` only when the rebase invalidates evidence or assumptions they own. For a one-task brief, the coordinator revalidates the hashed brief and command inventory against that base. Repeat final checks and holistic review with a new `surgeist-holistic-reviewer` over the new exact cycle range.
4. Any patch mismatch, conflict resolution, or semantic adjustment is implementation: assign it to a new `surgeist-worker`, obtain focused evidence, repeat affected task reviews with new `surgeist-task-reviewer` identities, run full checks, and repeat holistic review with a new `surgeist-holistic-reviewer`. Stop only when resolution needs an unprovided product or architecture decision.
5. If the candidate is on an isolation branch, use the recorded canonical clean worktree to land it. When canonical `main` still fast-forwards, advance it to the authority tracking ref and then the candidate. When an earlier attempt left canonical `main` diverged, require that worktree to be clean and its old head preserved by the recorded safety ref; detach at that recorded head, move `refs/heads/main` to the authority tracking SHA with `git update-ref refs/heads/main <authority-main-sha> <expected-old-main-sha>`, switch back to `main`, then fast-forward to the reviewed candidate. If any expected ref or ownership check fails, stop as unowned state. If the cycle ran directly on `main`, the rebased/verified `main` is already landed. Never reset a dirty worktree, update a checked-out branch behind another worktree, or create an ordinary landing merge commit.
6. Rerun the complete final command set on local `main`. Confirm the exact candidate SHA, intended range, clean status, and absence of unrelated commits.
7. Immediately before push, query remote `main` again. If it changed, fetch that exact tip. If the new tip contains the candidate, publication succeeded concurrently; proceed to readback. If it is a normal descendant of `expected_remote_sha` but lacks the candidate, repeat reconciliation from step 2. If it is a rewind or sidegrade, return a remote-history blocker rather than restoring removed history. Allow at most three complete race-reconciliation attempts, then return a remote-contention blocker.
8. Push the immutable SHA, never the mutable local branch name. First require the just-observed `expected_remote_sha` to be an ancestor of the candidate, then use an explicit lease as a compare-and-swap guard:

   ```sh
   git push --porcelain --force-with-lease=refs/heads/main:<expected_remote_sha> <authority-remote> <candidate_sha>:refs/heads/main
   ```

   This option is permitted only as a lease on a separately proven fast-forward; it never authorizes a non-fast-forward update. A lease or non-fast-forward rejection restarts reconciliation. No remote history rewrite is allowed.
9. Read back the remote with a fresh fetch and remote query. If all three main refs equal the candidate, publication is verified. If remote `main` is a later descendant of the candidate, fast-forward the clean local `main` to that observed descendant and repeat readback; keep the reviewed candidate SHA unchanged. If the candidate is not an ancestor, return a remote-history blocker. Bound readback stabilization to three attempts.
10. Require a clean canonical `main` worktree and record both candidate SHA and observed remote-main SHA.
11. Clean up only entries in this cycle's resource ledger whose ownership has not been transferred and whose current type/path/branch/ref/contents still match the ledger. Require worktrees to be clean and the candidate to be reachable from observed remote `main`. Use normal `git worktree remove`, `git branch -d`, and compare-and-delete `git update-ref -d <temporary-ref> <expected-old-sha>`; never use forced worktree/branch removal. Preserve and report any mismatch as an unowned-state cleanup blocker. Root may defer a provenance ref still needed by its post-publication reachability check, but must compare-and-delete it before the promotion report.

A pushed feature branch, open PR, unmerged worktree, local-only `main`, or unverified push is incomplete.

## 6. Root Integration And Pointer Promotion

Root is the known-good compatibility pinboard. Begin only from a complete crate candidate handoff.

1. Reject any incomplete or feature-branch-only candidate report. Use the root authority remote already resolved from local `main@{upstream}`; a missing, ambiguous, or non-`main` upstream is a configuration blocker. Read the submodule URL directly from committed `.gitmodules`; resolve a relative value against that recorded root remote using Git's relative-submodule URL rules without running `submodule sync` or changing persistent config. Never trust the report or a nested checkout override.
2. In the existing leaf submodule checkout, allocate a unique namespaced provenance ref such as `refs/surgeist/<resource-id>/leaf-main` and register that ref in the per-cycle resource ledger. Require the ref not to exist before use. Fetch authoritative leaf `main` directly from the URL resolved in step 1 into only that ref, without changing configuration, `FETCH_HEAD`, tags, remote-tracking refs, the index, or the worktree:

   ```sh
   if git -C <leaf-submodule-path> show-ref --verify --quiet <provenance-ref>; then exit 1; fi
   git -C <leaf-submodule-path> fetch --no-tags --no-recurse-submodules --no-write-fetch-head --no-auto-maintenance --no-write-commit-graph <authoritative-url> refs/heads/main:<provenance-ref>
   git -C <leaf-submodule-path> cat-file -e '<candidate>^{commit}'
   git -C <leaf-submodule-path> merge-base --is-ancestor <candidate> <provenance-ref>
   git ls-remote --exit-code <authoritative-url> refs/heads/main
   ```

   Require the fetched ref tip and freshly queried tip to match; retry the provenance snapshot up to three times if leaf `main` moves normally. A rewind or sidegrade is a remote-history blocker. Successful ancestry from the candidate to the freshly fetched authoritative tip is the fetchability proof; local object presence alone is not. Record candidate SHA separately from current leaf-main SHA; later descendants are not promoted implicitly. Compare-and-delete the provenance ref after the final post-publication reachability check.
3. At candidate `C`, read its committed `AGENTS.md`, README/task runner, CI, manifest/features, and referenced policy. Require the report's exact command list to cover that policy plus this skill; otherwise reject the candidate back to the leaf. Do not substitute later leaf-tip policy. Root relies on complete leaf focused evidence and independently runs root workspace gates at `C`; rerun a leaf-only matrix only when the handoff directive or root integration environment names the exact additional platform-dependent command in the reviewed root cycle plan.
4. Inspect root status, current pointer, candidate range, API delta, dependency implications, and cross-crate compatibility. Complete the Section 3 planning pipeline for the root cycle: reuse the exact reviewed root specification and sequence when they already contain this promotion, or author and review the required root specification, sequence when multi-cycle or cross-repository, and current root cycle plan. Classify the pointer move as descendant advance, rewind, or sidegrade and justify the exact candidate. Rewind/sidegrade requires explicit user authorization. Candidate age alone never invalidates a pin; current compatibility evidence decides.
5. The root coordinator may perform mechanical submodule checkout, root-owned generator execution, pointer/artifact staging, and fixes limited to those mechanical operations. Generated outputs from an unchanged root-owned generator use the `surgeist-root-integration-reviewer`, not an implementation worker. Any root Rust, facade, adapter, manifest, build/generator logic, or behavior-test change uses the implementation-cycle `surgeist-worker` and `surgeist-task-reviewer` gate.
6. Check out the exact candidate detached and update only the intended gitlink; never use remote-tracking checkout or `submodule update --remote`. Run the full root API artifact refresh after the pushed source is visible, then the full generator `--check`; targeted generation is iteration-only. Never hand-edit generated artifacts.
7. Commit logical root planning, implementation, pointer, and generated-output changes on the candidate branch so an exact root range exists.
8. Run the configured root gates. Baseline pointer-promotion evidence is:
   - `cargo check --workspace`
   - `cargo test --workspace`
   - `cargo clippy --workspace --all-targets -- -F unsafe-code -D warnings`
   - `cargo fmt --check`
   - the configured full root API-artifact check from committed root policy, when applicable
   - reviewed submodule log and clean status
9. Assign a new separate `surgeist-root-integration-reviewer`, distinct from the coordinator, every task reviewer, implementation worker, and holistic reviewer, to inspect the exact full root range, `git diff --submodule=log`, generated deltas, facade surface, candidate provenance, and step 8 command evidence using the root integration rubric. Resolve every finding through the mechanical coordinator lane or `surgeist-worker` lane as classified above, then recommit, rerun step 8, and obtain a fresh root-integration review under another new `surgeist-root-integration-reviewer` identity.
10. Dispatch a `surgeist-holistic-reviewer` distinct from the coordinator, workers, task reviewers, adjudicators, and root-integration reviewer over the exact committed root range and final command evidence. Prior planning-review experience is eligible only under this new custom-agent identity. Findings return through the owning lane and invalidate affected gates; repeat steps 8 through 10 after correction.
11. Recheck leaf candidate reachability from authoritative leaf `main`, then land the committed root integration range on root `main`, rerun final root gates, and publish it with the automated landing/readback gate.
12. Require both the immutable published root candidate and the observed root-main tip to carry the intended leaf gitlink. If a concurrent root descendant changed that gitlink, mark this promotion superseded and do not claim the candidate is now pinned. Recheck leaf reachability once more after root readback, compare-and-delete every remaining provenance ref through its verified ledger entry, then emit the root promotion report.

Do not advance a pointer on failing evidence. An explicit red-pointer request may waive only the named failing root integration command/finding and yields `COMPLETE_WITH_INTENTIONAL_RED_PIN`, never ordinary completion. It cannot waive unsafe absence, candidate provenance, remote-main publication, repository ownership, required planning/task review, exact-range review, or root publication. Record the user's authorization, exact failure, owning issue/handoff, and rationale; every other gate remains clean.

## 7. Allowed Coordinator Edits

Only when the immutable coordinator envelope explicitly authorizes that artifact
class may a coordinator directly edit planning, requirements, workflow
documentation, or other non-code coordination material in its own repository.
Authorization for one document does not authorize another policy file, mirror,
script, tool, CI rule, or enforcement artifact. A coordinator may perform root's
mechanical pointer and configured generator operations only when root integration
is inside the same envelope.

Rust source, manifests, build logic, facade/adapters, behavior tests, and implementation-owned generated logic always use `surgeist-worker`. Independent review applies only to canonical planning artifacts and implementation/coding or root-integration ranges defined by this gate. Pure `AGENTS.md`, README, workflow-policy, reference, handoff, status-only, and other non-code documentation changes use the deterministic checks in `design-and-writing.md` without a reviewer. Direct edits never waive applicable verification, landing, or publication requirements.

## 8. Genuine Blockers

Continue automatically unless one of these remains after safe investigation:

- unowned dirty state or unknown local commits cannot be isolated without risk;
- requirements contradict and materially different product behavior would result;
- a merge or rebase conflict requires an unprovided architecture/product decision;
- the required change would introduce `unsafe`;
- an upstream crate owns the missing contract and no in-scope workaround preserves boundaries;
- credentials, remote availability, or protected-branch policy prevents the required push after safe retry and read-only diagnosis;
- remote contention prevents a stable landing/readback after three full reconciliation attempts;
- pre-existing Surgeist-owned executable unsafe prevents the repository-wide unsafe gate;
- required tooling or platform capability is unavailable, no already-installed equivalent evidence exists, and the user has not explicitly authorized the exact external software installation.

Use the blocker handoff. Routine commit timing, branch disposal, merge method, push, or cleanup is never a blocker and never a user choice.

## 9. Completion Evidence

Every implementation completion report must include:

- owning repository and objective;
- exact specification path, reviewed revision, and section IDs; implementation-sequence path, reviewed revision, and cycle entry when present; and current cycle-plan path and reviewed revision; or the full normalized one-task brief plus identifier and SHA-256 digest;
- final cycle base and head SHA;
- logical commits and ordered task ranges;
- RED and GREEN evidence for behavior changes;
- exact commands and pass/fail results;
- task-review and holistic-review verdicts;
- public API, feature, dependency, generated-artifact, and documentation effects;
- confirmation of no Surgeist-owned `unsafe`;
- clean status;
- immutable candidate SHA, push result, observed remote-main SHA, proof that local `main`, its authority tracking ref, and observed remote `main` agree, and proof that the candidate equals or is an ancestor of it;
- cleanup result for agent-owned isolation;
- candidate or promotion handoff when another coordinator acts next.

Do not substitute summaries such as “tests pass” or “review approved” for exact evidence.
