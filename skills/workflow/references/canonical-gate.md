# Canonical Surgeist Gate

## Contents

1. Definitions
2. Intake, isolation, and coordination plane
3. Planning artifacts and thresholds
4. Implementation-cycle gate
5. Automated landing, publication, and cycle closure
6. Root integration and pointer promotion
7. Allowed coordinator edits
8. Genuine blockers
9. Completion evidence

## 1. Definitions

- **Implementation change:** any change to Rust source, behavior-bearing tests, manifests, features, build or generator logic, generated outputs, snapshots, fixtures, facade adapters, or integration wiring. A mechanical submodule pointer move is handled by the root integration gate.
- **Specification:** the reviewed initiative-wide desired-state contract: resolved architecture, public API and type model, behavior and error matrices, and code/test outlines.
- **Implementation sequence:** the reviewed ordering contract for a multi-cycle or cross-repository initiative. It names cycle boundaries and dependencies but contains no executable task plans.
- **Cycle plan:** the reviewed, just-in-time executable contract for exactly one current cycle.
- **Planning packet:** the exact reviewed specification clauses, required implementation-sequence entries, and current cycle plan supplied to a worker or reviewer. A one-task brief replaces this packet only under the exception below.
- **Reviewed revision:** a planning artifact's path plus the normalized semantic-content SHA-256 inspected by its reviewer and its commit SHA when committed. For a cycle plan, hash normalized content after replacing the one Header status value with the literal `<administrative-status>`; record the actual status separately. Status-only transitions therefore preserve the reviewed semantic revision.
- **Cycle:** one bounded implementation effort in one repository, from its recorded base through any current-cycle planning changes, tasks, review fixes, and integration commits.
- **Cycle base:** the commit immediately before the cycle's changes on the final upstream base.
- **Cycle head:** the final reviewed commit that contains the cycle.
- **Exact cycle range:** `cycle_base..cycle_head`.
- **Task range:** an ordered list of one or more exact, non-overlapping full-SHA commit spans containing only one cycle-plan task's implementation and later fixes. The initial worker contributes one span; each later fix appends another. A task range may therefore be discontiguous and excludes intervening status commits and other tasks.
- **Clean review:** the canonical reviewer returned `CLEAN`, with no actionable finding and no material inspection limitation.
- **Initiative sprawl review:** the required source-read-only whole-crate
  mechanical-opportunity review performed against the final published cycle
  candidate. The parent may use bounded read-only leaves and conditionally
  author one report-only commit. A retained report is initiative evidence, not
  a planning entity, specification revision, or correctness verdict.
- **Candidate SHA:** the immutable commit delivered to the next coordinator. For
  an ordinary cycle handoff it is the reviewed `cycle_head`; for an
  initiative-closing handoff it is the version-only closure commit descended
  from the final reviewed `cycle_head`.
- **Observed remote-main SHA:** the remote `main` tip at a named readback. It normally equals the candidate SHA; if later work landed concurrently, it may be a descendant.
- **Authority remote:** the remote configured by local `main@{upstream}`. Record its name, URL, upstream branch, and local tracking ref. Surgeist publishes to branch `main`; a differently configured upstream branch is a configuration blocker rather than an implicit retargeting.
- **Published:** the candidate was accepted by or is already reachable from the authority remote's `main`; after a fresh readback, local `main`, its authority tracking ref, and the observed remote-main SHA agree, and the candidate is equal to or an ancestor of that SHA.
- **Closed cycle:** an execution-immutable cycle whose current valid clean review
  covers its published candidate and whose retained publication attestation
  proves authoritative remote-`main` readback. Task completion alone never
  closes a cycle.
- **Coordination projection:** the rebuildable current-state view exposed by the local `surgeist-telemetry` MCP server. It schedules work and indexes evidence; it never replaces canonical planning content or Git topology.

The lifecycle is:

```text
INTAKE -> SCOPED
       -> SPEC_CLEAN (when persisted planning is required)
       -> SEQUENCE_CLEAN (when multi-cycle or cross-repository)
       -> CYCLE_PLAN_CLEAN
       -> TASK_CLEAN for every task
       -> CYCLE_CLEAN
       -> CYCLE_REVIEW_RECORDED
       -> LANDED_ON_MAIN
       -> MAIN_GATES_GREEN
       -> REMOTE_VERIFIED
       -> CYCLE_CLOSED
       -> HANDOFF or COMPLETE
```

No later state implies or excuses an earlier one.

For the final cycle in an initiative, the additional boundary is:

```text
CYCLE_CLOSED -> SPRAWL_REVIEWED -> INITIATIVE_VERSIONED -> INITIATIVE_COMPLETE
```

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

Load `$surgeist-agent:coordination` for the hierarchy, workspace-domain
identity, mutation cursor, checkout/check-in, Git attribution, and handoff rules.
That focused skill is the single authority for coordination-plane operations.

Use the plane for every persisted planning pipeline, implementation cycle,
implementation review, cross-project handoff, and root integration. Pure read-only
source investigation and this skill's own maintenance protocol may run without
execution state. If required MCP tools are unavailable, return the canonical
missing-tooling blocker before spawning or mutating product work; never substitute
direct Turso access, plan checkboxes, chat history, or an ad hoc ledger.

The coordinator alone writes the plane. Workers and reviewers are read-only and
return their full commit SHAs or verdict evidence to the coordinator. Compare each
fresh projection to the reviewed planning artifacts before a checkout or state
transition. A hierarchy mismatch is a coordination defect, not permission to
reinterpret a plan.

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

### 3.1 Artifact Identity And Names

Each project owns one project packet. The folder starts with the exact project
code and one stable lowercase ASCII kebab-case slug. Its project code must equal
the coordination-plane project path, and no second packet may reuse that code in
the repository:

```text
plans/
`-- P01-<project-slug>/
    |-- P01-<artifact-slug>.<ext>                     # project evidence
    |-- initiatives/
    |   `-- P01-I01-<initiative-slug>.md              # initiative specification
    |-- sequences/
    |   `-- P01-I01-S01-<sequence-slug>.md            # implementation sequence
    `-- cycles/
        `-- P01-I01-S01-C01-<cycle-slug>.md           # current cycle plan
```

The coordination path is the planning identity. Flatten its components with
hyphens for each planning filename and append one stable lowercase ASCII
kebab-case slug. Do not add a date, repository name, revision, status, or
another identifier to the project folder or planning basenames. The code path
determines identity and sort order; the slug is only a stable human-readable
label chosen when the artifact is created. Do not rename a project packet or
artifact merely because its title changes.

The project-packet root holds retained implementation inputs and evidence that
are not specifications, sequences, or cycle plans: initial reviews, directives,
issue or acceptance matrices, censuses, and comparable project artifacts. Name
each root artifact with the flattened path of its narrowest existing hierarchy
owner followed by one artifact slug, for example `P01-initial-review.md`,
`P01-I01-acceptance-matrix.tsv`, or
`P01-I01-S01-C02-diagnostic-census.md`. The extension follows the artifact's
real format. These files do not create hierarchy entities, revision components,
or additional workflow stages. Reference material evidence by committed path
and digest when a reviewed planning artifact depends on it. Changing referenced
evidence changes that digest and invalidates each reviewed planning decision
that consumed the earlier content until it is reconciled and re-reviewed; Git
retains the earlier evidence version.

A project index is permitted only for a large review-derived project that must
partition shared findings or acceptance across multiple initiatives. It maps the
project boundary and initiative roster; it does not contain initiative design or
executable work. Name it `Pnn-index.md` at the project-packet root. Without that
condition, no project index exists.

Every initiative has at least one telemetry sequence. A one-cycle,
single-repository initiative may omit the sequence document, but still uses
`S01` in telemetry and in its cycle-plan filename. Task IDs such as `T01` are
ordered headings inside the cycle plan and telemetry paths, not separate plan
files. Do not place project artifacts directly under `plans/`, create alternate
planning directories inside a project packet, or create per-task plan files.

Every Markdown planning document owned by a `P`, `I`, `S`, `C`, or `T` path
uses ISO 2145 division numbering. Its H1 is unnumbered and starts with the exact
flattened canonical owner identity. H2 divisions are `1`, `2`, `3`, and so on;
each deeper heading appends its one-based sibling position within its parent,
such as `4.1`, `4.2`, and `4.2.1`. Arabic components have no leading zero, a
full stop separates components but never terminates the designation, siblings
are consecutive, and heading depth equals designation depth. Unnumbered body
headings and mnemonic section identifiers are forbidden. Specifications,
sequences, cycle plans, reviews, handoffs, and completion reports cite exact
clause numbers. These clauses never change `P/I/S/C/T/V` telemetry paths,
flattened filenames, or the prohibition on separate task plan files.

Validate planning documents with the dependency-free
`scripts/validate_plan_document.py`; it ignores fenced-code headings, validates
file/H1 identity and clause depth/order, and resolves local planning paths and
their adjacent SHA-256 digests.

Revisions do not create versioned filenames. Normalize and hash a project index
or initiative specification, publish `P01/V01` or `P01/I01/V01` and later
immutable specification revisions against that stable artifact lineage, then
bind sequences and cycles to the exact revision path. A semantic specification
edit advances `V`. Sequence and cycle-plan reviews retain their stable filename
and use the reviewed path/digest identity from clause `1`; a status-only
cycle-plan transition uses its normalized-status rule and does not change that
semantic revision.

### 3.2 Specification

Write the specification first at
`<design-owning-repo>/plans/Pnn-<project-slug>/initiatives/Pnn-Inn-<initiative-slug>.md`
using the exact canonical project and initiative codes. A single-crate
initiative is designed in that crate repo. A cross-crate initiative is designed
in the root coordination repo; do not copy an authoritative spec into leaf
repos.

The specification settles the initiative before executable planning. It contains only the material clauses applicable to the work:

- outcome, non-goals, ownership, current evidence, constraints, and architectural boundaries;
- public front-door API, compatibility classification, semantic types and phases, invariants, conversions, state transitions, commands/events, errors, and capability contracts;
- behavior, error, state-transition, fake/real, feature, dependency, and artifact matrices where relevant;
- concrete module/API/code outlines and named test outlines detailed enough that workers need not redesign while coding;
- docs/examples, MSRV, dependency, generated-artifact, root-integration,
  migration, and anticipated SemVer implications;
- ISO 2145 clause numbers and finite initiative acceptance criteria.

The specification owns decisions, not execution. Exclude task ordering, commit choreography, copied workflow gates, review templates, execution logs, contingency catalogs, and broad future roadmaps. There is no minimum length. About 1,000–1,200 physical lines is normal for a genuinely detailed initiative; 3,000 physical lines is a hard ceiling, never a target. If a coherent desired state cannot fit, partition the project into bounded initiatives along a durable ownership, phase, or API boundary and use the optional project index to map them. Never split one initiative into an unmodeled chain of spec files merely to evade the ceiling.

Obtain a separate clean specification review from a newly spawned `surgeist-planning-reviewer` before writing the implementation sequence or cycle plan.

### 3.3 Implementation Sequence

After the specification is clean, write
`<design-owning-repo>/plans/Pnn-<project-slug>/sequences/Pnn-Inn-Snn-<sequence-slug>.md`
when the initiative requires more than one cycle or crosses repository
boundaries. Only a one-cycle, single-repository initiative skips this artifact
and proceeds directly from specification to cycle plan while retaining its
required `S01` telemetry entity.

For each ordered cycle, record a stable cycle ID, owning repository, bounded outcome, exact specification clauses, prerequisites, entry state, exit evidence, and cross-repository or root handoff. The sequence expresses dependency order only. It contains no task steps, code outline, test outline, exact commands, commit plan, review template, execution status, or detailed future-cycle plan.

An implementation sequence is at most 400 physical lines. If the ordered initiative cannot fit, split the initiative at a durable phase boundary and give each phase its own specification and sequence instead of expanding the document. Obtain a separate clean sequence review from a newly spawned `surgeist-planning-reviewer` before writing the first cycle plan.

### 3.4 Current Cycle Plan

Write only the next ready cycle at
`<cycle-owning-repo>/plans/Pnn-<project-slug>/cycles/Pnn-Inn-Snn-Cnn-<cycle-slug>.md`.
Use the sequence and cycle codes from the coordination path; a one-cycle
initiative uses `S01/C01`. A cycle plan is a finite executable bridge from the
reviewed desired state to code and has exactly this shape:

1. **Header:** title, cycle ID, owning repository, status (`draft`, `reviewed`, `in_progress`, `complete`, or `superseded`), cycle base, exact reviewed specification path/revision and clause numbers, exact reviewed sequence path/revision and entry when present, and bounded outcome.
2. **Boundary:** explicit non-goals plus only the current-state evidence, assumptions, constraints, ownership, and resolved decisions needed for this cycle.
3. **Impacts:** one compact record covering public API and anticipated SemVer classification, dependencies/features, generated artifacts, docs/examples, MSRV, root follow-up, and confirmation that owned code remains free of `unsafe`; write `none` or `unchanged` rather than adding empty clauses.
4. **Tasks:** a small ordered sequence. Each task records files/area, intended behavior/outcome, RED evidence, acceptance criteria, exact commands, dependencies, and intended commit.
5. **Completion:** observable cycle acceptance, exact final command list, required handoff, and any genuine unresolved blocker.

One cycle contains at most eight tasks and its plan at most 400 physical lines. The cycle plan contains no detailed design rationale and no later-cycle task detail; future work remains one bounded entry in the reviewed sequence. Reference exact specification and sequence clauses instead of copying them. Task names state bounded outcomes; verbs such as “improve,” “refactor,” or “handle edge cases” require an explicit object and observable limit.

Planning stops when a competent worker can start without inventing a product or architecture decision and completion is objectively observable. Give each worker and reviewer the current cycle plan plus only the exact referenced specification clauses and sequence entry needed for that assignment. Do not hand them an entire large spec by default. Planning references are one hop: a cycle plan may point to exact spec/sequence clauses, but those clauses may not delegate required decisions to another planning document.

Obtain a separate clean cycle-plan review from a newly spawned `surgeist-planning-reviewer` before implementation. Write a later cycle plan only after the preceding cycle is landed, published, remotely verified, explicitly closed, and handed off; then record the new cycle base and confirm the reviewed specification and sequence remain valid. Never pre-author later detailed cycle plans.

Any non-status-only change to a reviewed planning artifact creates a new semantic revision and requires a fresh `surgeist-planning-reviewer` review of that artifact. Downstream reviews are invalidated only by material changes: specification changes to objective, boundary, ownership, API/model, behavior/error/test contract, or cycle decomposition invalidate the affected sequence and cycle-plan reviews; sequence changes to order, ownership, dependency, entry/exit evidence, or handoff invalidate affected cycle-plan reviews; cycle-plan changes to scope, task acceptance/order, dependency/feature/artifact handling, command set, landing, or handoff invalidate its review. If a material change alters the contract of an implemented or reviewed task, stop, return the cycle plan to `in_progress`, use a fresh `surgeist-worker` to reconcile it, append the fix span to that task's ordered range, rerun its acceptance evidence, and obtain a fresh `surgeist-task-reviewer` review of the complete ordered task range; invalidate and repeat the `surgeist-holistic-reviewer` review for any affected cycle. Invalidation is transitive through every gate that consumed the superseded revision.

Mirror that revision transition without replacing execution identities. Publish
the new immutable revision, use `adopt_spec_revision` to change the sequence
default for future work, and use `rebase_cycle` only for an affected open cycle
after its required planning re-review. Rebase retains the cycle and task
lifecycle history, may return an open complete cycle to reviewed execution, and
invalidates its current holistic review. It does not create replacement tasks or
erase history. Never rebase a closed cycle. Projection rebasing never weakens
the transitive invalidation and re-review rules above.

Cycle-plan status transitions are administrative but auditable: `draft` before cycle-plan review, `reviewed` after its clean verdict, `in_progress` before the first implementation task, and `complete` in a separate coordinator-owned status-only planning commit after all task acceptance criteria and task reviews are clean but before final checks and holistic review. If holistic review or a final check fails, make a status-only `in_progress` commit before corrective implementation; after the fix is task-clean, make a new status-only `complete` commit before repeating final checks and holistic review. These administrative commits are part of the cycle range but not a task range and do not change the reviewed semantic revision. Publication is recorded in the handoff, so no post-publication status commit exists.

Legacy plans are inert evidence, not active planning packets. Never select,
adopt, or reinterpret one implicitly. When the user explicitly asks to continue
an old plan, adapt its still-valid material into one canonical
`plans/Pnn-<project-slug>/` packet, then run the normal reviews before
implementation. Leave the original untouched unless the user explicitly
requests moving or rewriting it.

## 4. Implementation-Cycle Gate

The coordinator owns enforcement of the user-defined envelope, sequencing,
evidence, and Git integration. It may not expand that envelope and does not
implement code.

Every assignment in this gate is a new zero-history spawn with `fork_context: false` and a newly returned agent identity. This applies to specification, sequence, and cycle-plan reviewers; workers; fixes; task reviewers; re-reviews; adjudicators; holistic reviewers; and root-integration reviewers. Never reactivate a completed identity with a follow-up task or reuse it for another assignment. A message may steer only its current running assignment; interrupt only active work that must stop. Close completed agents after consuming their result.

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

Before each implementation spawn, the coordinator reads a fresh
`get_work_queue`, confirms that the pending task is dependency-eligible inside
the coordinator envelope, independently checks its write ownership and
isolation, and atomically reserves it with `check_out_next_task`. Schema `9`
records status `checked_out`, field `checked_out_by_workspace_id`, and event
`TaskCheckedOut` / `task_checked_out`. Keep the checkout through
implementation, any fix spans, task review, and the coordinator's acceptance
rerun. Checkout has no timer, lease, expiration, or transient worker identity.
The state-dependent sequence is `get_work_queue -> check_out_next_task ->
get_work_queue -> set_task_state/check_in_task -> get_work_queue`.

### 4.1 Failed Assignment Continuation

When a worker reaches a terminal failed state, freeze overlapping assignments and
confirm no process still owns its resources. Reconcile its worktree, branch, refs,
commits, staged and unstaged changes, and untracked files without resetting,
cleaning, deleting, or overwriting uncertain state. Record every attributable full
SHA, preserve dirty evidence in place, and give one fresh zero-history worker the
original task contract plus the reconciled state. The task remains checked out to
the same stable workspace domain; no ownership transition or recovery command is
needed. Review the complete accumulated task range after replacement work.

Use `check_in_task` only when abandoning or rescheduling checked-out or blocked
work after proving there is no active assignment or unintegrated commit. It
returns the task to pending and emits `TaskCheckedIn` / `task_checked_in`. A
wait timeout or slow command alone is not a failed-worker trigger and never
authorizes evidence disposal.

To form a concurrent wave, check out each task separately against a fresh queue
read and cursor.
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
4. The worker runs focused tests plus applicable format, Clippy, feature, snapshot, generator, API, semver, dependency, and MSRV checks. The worker reviews the diff, commits one logical task point, and reports every full commit SHA, its exact assignment span, command results, and status. The coordinator resolves each SHA as a commit in the registered repository, records it at the narrowest hierarchy scope, then appends that span to the task's ordered range. An erroneous attribution is corrected through the procedure in `$surgeist-agent:coordination`, never by layering another unexplained SHA.
5. Read `get_review_commits` for the task and resolve every current attribution in Git. Require those attributions to equal every commit in the current ordered task range exactly; corrected or retired attributions remain timeline evidence and must not appear in this current projection. Spawn a new separate `surgeist-task-reviewer` with that projection result, the task rubric, and the exact ordered task range. Any `NOT CLEAN` result goes to another newly spawned `surgeist-worker` for a focused fix, new evidence, and another logical commit; attribute and append its assignment span, then use a newly spawned `surgeist-task-reviewer` to re-review the entire updated ordered task range.
6. The coordinator independently confirms status, reruns the task's acceptance commands, and reads the projection again. Only then set the task to `completed`; any declared dependent remains ineligible until this transition succeeds.
7. If work cannot continue, set the task to `blocked` with the canonical blocker reference or check it in only after proving that no active assignment or unintegrated commit remains.

“Applicable” is not discretionary: use the exact planning-packet or brief
command set. At minimum, Rust source/test work runs owning-package tests, format
check, the repository's adopted warning-denied Required Clippy command, and its
non-denying Advisory command when present. Fix every Required diagnostic.
Inspect every new Advisory occurrence and affected review marker under the
policy owned by `$surgeist-agent:clippy`; do not reclassify a lint or change
policy merely to clear output. Feature work runs every supported affected
combination; public API work runs configured API/semver checks; dependency work
runs configured policy/MSRV checks; generated/snapshot work runs its
authoritative refresh and check commands.

If implementation began without its required reviewed planning packet or immutable brief, stop and restart the cycle from its recorded base after creating the missing contract. If behavior code preceded RED evidence, do not fabricate retroactive TDD: in clean isolation, apply the test alone to the original base, demonstrate the expected RED, then let a newly spawned `surgeist-worker` implement from that state. Prior implementation may inform diagnosis but is not accepted as the reviewed task range. A missing post-implementation review uses a newly spawned `surgeist-task-reviewer` against the existing exact range.

After every task is clean:

1. For a persisted cycle plan, make its separate status-only `complete` commit. Set `cycle_head` to the current commit, then attribute that commit and every other non-task commit in `cycle_base..cycle_head` directly to the cycle. Inspect `cycle_base..cycle_head` plus the resulting source.
2. Run the repository's complete final command set and confirm a clean worktree. A source-changing formatter, generator, snapshot refresh, or fix returns the plan to `in_progress`; route the change through a newly spawned `surgeist-worker` and then a newly spawned `surgeist-task-reviewer`, restore `complete`, reset `cycle_head`, and repeat this step.
3. Read `get_review_commits` for the cycle and resolve every current attribution in Git. Require those attributions to equal every commit in `cycle_base..cycle_head` exactly; corrected or retired attributions remain timeline evidence and must not appear in this current projection. Spawn a distinct, clean-context `surgeist-holistic-reviewer` who did not coordinate, implement, task-review, adjudicate, or perform root-integration review in the cycle. A planning-only reviewer role remains eligible only as prior experience under a different identity; this assignment still uses a new `surgeist-holistic-reviewer` identity and receives only the current cycle plan, its exact referenced specification/sequence sections and reviewed revisions, the exact range, scoped projection result, final command evidence, and task verdict artifacts—not worker or reviewer narrative summaries. Use the holistic rubric and exact cycle range. This gate remains distinct even for a one-task cycle. Retain the verdict artifact URI and digest, map reviewer `CLEAN` to `clean` or `NOT CLEAN` to `not_clean`, then call `record_cycle_review` against the exact reviewed `cycle_head` before taking the next transition.
4. For a holistic finding, first return cycle-plan status to `in_progress`. Use `reopen_task` with a required reason for the smallest completed task that owns the finding; this atomically returns that task and every active transitively dependent completed task to pending. If the finding spans tasks, use `add_task` for one bounded integration-fix task only under the existing fewer-than-eight-task rule. At eight tasks, revise and re-review the cycle plan with a newly spawned `surgeist-planning-reviewer` to assign the finding to the smallest affected existing task, then use `reopen_task`; never create a ninth task or defer a correctness finding. Reconcile any checked-out or blocked dependent before reopening because the complete mutation otherwise rejects atomically. The reopen or append mutation invalidates the recorded holistic review while retaining every event, dependency, Git attribution, and earlier review. Route each pending task through a newly spawned `surgeist-worker`, append its fix span, and use a newly spawned `surgeist-task-reviewer` to re-review the complete updated ordered task range. Materially changed planning artifacts follow the transitive invalidation rules first. Restore status to `complete`, reset `cycle_head`, then repeat final checks and holistic review over the updated exact range.
5. Once the recorded holistic review is current, valid, and `CLEAN`, rerun the complete final command set and confirm the exact reviewed head and clean worktree. Any invalidating change requires a new holistic review and another `record_cycle_review`; never reopen or append to a closed cycle.

Every final command set includes an unsafe-absence gate over all Surgeist-owned Rust source, not only the diff. Build an explicit owned-file manifest from tracked `*.rs`, non-ignored untracked `*.rs`, and any authoritative generated-Rust roots named by local policy; exclude dependency/vendor and build-cache roots. At root, build this manifest separately for root and every pinned Surgeist submodule. Run compiler-enforced `forbid(unsafe_code)` checks where configured and scan each manifest with:

```sh
rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{' <owned-rust-files...>
```

Also run the owning Clippy matrix with `-F unsafe-code` in addition to warnings denied. Inspect and classify every textual match; comments or policy declarations are not executable unsafe. Record both commands and their outcomes. Any executable match blocks completion even when pre-existing.

## 5. Automated Landing, Publication, And Cycle Closure

Standard Surgeist completion publishes the exact current valid clean-reviewed
cycle head to `main` on the recorded authority remote, proves publication, and
explicitly closes the cycle. A publication retry with no source or other
review-invalidating change may reuse that current clean review. Any invalidating
change returns to holistic review before another publication attempt. Do not
offer a PR/merge/keep-branch menu and do not wait for a routine user choice.

1. Fetch and query `main` on the authority remote immediately before landing. Record that full SHA as `expected_remote_sha` and refresh the authority tracking ref.
2. If it moved from the cycle base, preserve the old base/head and every ordered task range. Create a cycle-owned safety ref `refs/surgeist/<resource-id>/pre-rebase` at the old head and add it to the resource ledger. Require a clean linear candidate range, then rebase the current candidate in place—on `main` when the cycle ran there, otherwise on its agent-owned branch—using no autostash, no automatic update of other refs, and no automatic rerere staging. Never rewrite remote refs or remote history.
3. After every rebase, prove no commit was dropped, reordered, squashed, or transformed by mapping the old and new ordered commits with stable patch IDs and inspecting `git range-diff`. Remap every span in every ordered task range to full new SHAs, then use `supersede_git_commit` to atomically replace each old current attribution with its mapped SHA at the same task or cycle entity. The projection contains only the mapped range while the timeline preserves old-to-new provenance. Repeat every task review with a new `surgeist-task-reviewer` against those exact ordered ranges, even when patches are equivalent. Update and commit the cycle plan's cycle-base metadata, then re-run cycle-plan review with a new `surgeist-planning-reviewer` against the new base; re-review the specification or sequence with another new `surgeist-planning-reviewer` only when the rebase invalidates evidence or assumptions they own. For a one-task brief, the coordinator revalidates the hashed brief and command inventory against that base. Repeat final checks and holistic review with a new `surgeist-holistic-reviewer` over the new exact cycle range, retaining the artifact and recording the verdict under clause `4`.
4. Any patch mismatch, conflict resolution, or semantic adjustment is implementation: assign it to a new `surgeist-worker`, obtain focused evidence, repeat affected task reviews with new `surgeist-task-reviewer` identities, run full checks, and repeat holistic review and verdict recording under clause `4`. Stop only when resolution needs an unprovided product or architecture decision.
5. If the candidate is on an isolation branch, use the recorded canonical clean worktree to land it. When canonical `main` still fast-forwards, advance it to the authority tracking ref and then the candidate. When an earlier attempt left canonical `main` diverged, require that worktree to be clean and its old head preserved by the recorded safety ref; detach at that recorded head, move `refs/heads/main` to the authority tracking SHA with `git update-ref refs/heads/main <authority-main-sha> <expected-old-main-sha>`, switch back to `main`, then fast-forward to the reviewed candidate. If any expected ref or ownership check fails, stop as unowned state. If the cycle ran directly on `main`, the rebased/verified `main` is already landed. Never reset a dirty worktree, update a checked-out branch behind another worktree, or create an ordinary landing merge commit.
6. Rerun the complete final command set on local `main`. Confirm the exact candidate SHA, intended range, clean status, and absence of unrelated commits.
7. Immediately before push, query remote `main` again. If it changed, fetch that exact tip. If the new tip contains the candidate, publication succeeded concurrently; proceed to readback. If it is a normal descendant of `expected_remote_sha` but lacks the candidate, repeat reconciliation from step 2. If it is a rewind or sidegrade, return a remote-history blocker rather than restoring removed history. Allow at most three complete race-reconciliation attempts, then return a remote-contention blocker.
8. Push the immutable SHA, never the mutable local branch name. First require the just-observed `expected_remote_sha` to be an ancestor of the candidate, then use an explicit lease as a compare-and-swap guard:

   ```sh
   git push --porcelain --force-with-lease=refs/heads/main:<expected_remote_sha> <authority-remote> <candidate_sha>:refs/heads/main
   ```

   This option is permitted only as a lease on a separately proven fast-forward; it never authorizes a non-fast-forward update. A lease or non-fast-forward rejection restarts reconciliation. No remote history rewrite is allowed.
9. Read back the remote with a fresh fetch and remote query. If all three main refs equal the candidate, publication is verified. If remote `main` is a later descendant of the candidate, fast-forward the clean local `main` to that observed descendant and repeat readback; keep the reviewed candidate SHA unchanged. If the candidate is not an ancestor, return a remote-history blocker. Bound readback stabilization to three attempts.
10. Require a clean canonical `main` worktree and record both candidate SHA and observed remote-main SHA. Retain one immutable publication-attestation artifact whose URI and canonical SHA-256 digest prove the authoritative remote-`main` readback.
11. Reread the cycle projection and call `close_cycle` with the reviewed candidate as `published_commit_sha` plus that publication-attestation URI and digest. Closure is legal only while every task, including archived tasks, is complete and the current review is valid, clean, and for that exact candidate. Reread and require phase `closed`; later source work belongs in a new cycle.
12. Clean up only entries in this cycle's resource ledger whose ownership has not been transferred and whose current type/path/branch/ref/contents still match the ledger. Require worktrees to be clean and the candidate to be reachable from observed remote `main`. Use normal `git worktree remove`, `git branch -d`, and compare-and-delete `git update-ref -d <temporary-ref> <expected-old-sha>`; never use forced worktree/branch removal. Preserve and report any mismatch as an unowned-state cleanup blocker. Root may defer a provenance ref still needed by its post-publication reachability check, but must compare-and-delete it before the promotion report.

A pushed feature branch, open PR, unmerged worktree, local-only `main`, or unverified push is incomplete.

### 5.1 Initiative Sprawl Review

After the final planned cycle is published, remotely verified, and explicitly
closed, reconcile clean crate `main`. Create an isolated reviewer-owned worktree
and branch at the exact final-cycle candidate, then dispatch one fresh
zero-history `surgeist-sprawl-reviewer`. Supply every input required by
`$surgeist-agent:sprawl-review`, including the latest prior-report baseline. The
parent owns complete coverage and may spawn only its dedicated bounded
`surgeist-sprawl-sub-reviewer` leaves.

Consume one exact status:

1. `CLEAN`: verify the exact reviewed SHA, complete inventory coverage, no
   opportunity, escalation, limitation, or prior report, literal `none` report
   path/digest/commit, and no reviewer worktree change or commit. Enter
   `SPRAWL_REVIEWED` without Git or coordination-plane mutation. Versioning
   starts from `reviewed_sha`.
2. `REPORT`: verify the canonical report schema and normalized digest, exact
   parent and leaf IDs, one report-only commit whose sole parent is
   `reviewed_sha`, and a diff limited to the canonical report path. Integrate
   that commit unchanged, publish and read it back from authority `main`, record
   it directly against the initiative, then enter `SPRAWL_REVIEWED`. Versioning
   starts from the published report commit.
3. `REPORT_WITH_ESCALATIONS`: perform the same report validation, unchanged
   integration, publication, readback, and direct initiative attribution, but do
   not enter `SPRAWL_REVIEWED` or version. Plan, review, implement, publish,
   authoritatively read back, and close a corrective cycle before a fresh
   whole-crate review at its new final SHA.
4. `BLOCKED`: require literal `none` report fields and a clean isolated
   worktree, preserve the blocker return, and do not publish, enter
   `SPRAWL_REVIEWED`, version, or emit a final handoff.

The coordinator validates and consumes reviewer evidence; it never edits or
recreates the report. A report commit receives deterministic path, schema,
digest, commit-message, parentage, attribution, and publication checks but no
worker, task review, or holistic review. Mechanical opportunities are intake
evidence and confer no automatic implementation authority. Any intervening
source or history commit invalidates the reviewed scope; reconcile `main` and
repeat the review instead of rebasing its evidence.

### 5.2 Initiative Version Closure

After a valid `CLEAN` or published and remotely verified `REPORT` enters
`SPRAWL_REVIEWED`, invoke `$surgeist-agent:versioning` before declaring the
initiative complete or emitting its final candidate handoff. That focused skill
owns classification against the initiative's actual attributed changes, the
status-dependent version base, current version resolution, version-file
synchronization, the version-only commit, verification, attribution directly to
the initiative, and remote readback.

The version-only closure commit is a distinct administrative release signal. It
is not appended to a completed task or cycle range and does not reopen their
clean reviews. It receives the deterministic checks and complete repository
command set required by `$surgeist-agent:versioning`, but no worker, task review,
or holistic review when its diff contains only the exact version authorities and
derived lockfile entries allowed there. Any other changed field or file is not a
version-only closure and returns to the normal implementation gate.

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
4. Inspect root status, current pointer, candidate range, API delta, dependency implications, and cross-crate compatibility. Complete the clause `3` planning pipeline for the root cycle: reuse the exact reviewed root specification and sequence when they already contain this promotion, or author and review the required root specification, sequence when multi-cycle or cross-repository, and current root cycle plan. Classify the pointer move as descendant advance, rewind, or sidegrade and justify the exact candidate. Rewind/sidegrade requires explicit user authorization. Candidate age alone never invalidates a pin; current compatibility evidence decides.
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
10. Dispatch a `surgeist-holistic-reviewer` distinct from the coordinator, workers, task reviewers, adjudicators, and root-integration reviewer over the exact committed root range and final command evidence. Prior planning-review experience is eligible only under this new custom-agent identity. Retain and record every current verdict under clause `4`; findings return through that clause's reopening lane, invalidate affected gates, and require steps 8 through 10 again after correction.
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

Rust source, manifests, build logic, facade/adapters, behavior tests, and
implementation-owned generated logic always use `surgeist-worker`, except for
the exact version-only initiative closure owned by
`$surgeist-agent:versioning`. Independent review applies only to canonical
planning artifacts, implementation/coding or root-integration ranges defined by
this gate, and the required whole-crate sprawl review. Pure `AGENTS.md`, README,
workflow-policy, reference, handoff, status-only, sprawl-report, version-only
closure, and other non-code documentation changes use their named deterministic
checks without a reviewer of the document change itself. Direct edits never
waive applicable verification, landing, or publication requirements.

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
- exact specification path, reviewed revision, and clause numbers; implementation-sequence path, reviewed revision, and cycle entry when present; and current cycle-plan path and reviewed revision; or the full normalized one-task brief plus identifier and SHA-256 digest;
- final cycle base and head SHA;
- logical commits and ordered task ranges;
- RED and GREEN evidence for behavior changes;
- exact commands and pass/fail results;
- task-review and holistic-review verdicts;
- retained holistic-review artifact URI/digest and the matching
  `record_cycle_review` evidence;
- public API, feature, dependency, generated-artifact, and documentation effects;
- confirmation of no Surgeist-owned `unsafe`;
- clean status;
- immutable candidate SHA, push result, observed remote-main SHA, proof that local `main`, its authority tracking ref, and observed remote `main` agree, and proof that the candidate equals or is an ancestor of it;
- retained publication-attestation URI/digest and `close_cycle` readback proving
  the cycle is closed against the reviewed candidate;
- cleanup result for agent-owned isolation;
- candidate or promotion handoff when another coordinator acts next.
- for a final initiative cycle, the sprawl status, parent and leaf reviewer IDs,
  reviewed SHA, and status-valid report path, digest, and commit fields; for
  `REPORT`, also direct initiative attribution and report publication readback;
- for a final initiative cycle, the SemVer classification, previous and next
  versions, version-only commit SHA, direct initiative attribution, and remote
  readback required by `$surgeist-agent:versioning`.

Do not substitute summaries such as “tests pass” or “review approved” for exact evidence.
