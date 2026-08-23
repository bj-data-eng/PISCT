# P13 Unified Planning, Sprawl, and Verification Workflow

## P13-S00 Outcome

Replace coordinator-author assignments with one declarative, project-scoped
planning capability available throughout a started nonterminal project. Add a
read-only initiative sprawl review after initiative correctness review, move the
single SemVer transition to project finalization, and select verification through
reusable gate profiles rather than lifecycle-stage lists.

The Project/Initiative/Sequence/Cycle/Task hierarchy and all 28 MCP operation
names remain unchanged. Planning sessions and sprawl reviews create no Git span.
Each published cycle closes its owned processes and runs `cargo clean`;
initiative closure runs the full owning-repository gate; project closure runs
only version and finalization checks while initiative evidence remains current.

## P13-S01 Scope and non-goals

This repository owns the workflow definition, lifecycle engine, MCP schemas,
append-only events and projections, check-policy model, dashboard/status
readback, bundled PISCT guidance and profiles, conformance tests, and current
documentation.

P13 changes stage, prerequisite, action, verification, and capability
declarations; initial and replacement planning authority; initiative sprawl
evidence and remediation resolution; project finalization and version-decision
ownership; verification selection; and distributed process-cleanup guidance.

P13 does not:

- change P/I/S/C/T path syntax or add a hierarchy level;
- add, remove, or rename an MCP operation;
- give reviewers planning, allocation, implementation, Git-write, or publication
  authority;
- turn sprawl opportunities into issues or implementation assignments;
- add a target-repository process supervisor, process daemon, process registry,
  global process sweep, CI rule, hook, dependency, feature, or unsafe code;
- migrate an older database family or retain aliases for removed stage/action
  values; or
- edit installed skills, `no-mcp/`, raw-guidance parsers, unrelated plans, or
  external repositories.

The existing four P13 planning commits remain immutable history. This revision
supersedes their narrow remediation-authoring design.

## P13-S02 Evidence and resolved design

At cycle base `8ffeeb70b6dcecca7035db2ecb20cef0813c83db`, the workflow
definition declares stages but still exposes a static lifecycle-stage catalog,
routes planning through a checked-out coordinator `author` action, and selects
checks by role plus lifecycle stage. Active replanning is special-cased to
implementation. Initiative review flows directly to project review.

The repository already owns immutable planning snapshots, selective
reconciliation, direct generation reopening, frozen repository authority, a
generic check executor with cleanup evidence, sprawl guidance/profiles,
version-decision persistence, and an append-only rebuildable role-event ledger.

Resolved decisions:

1. Planning is a standing capability. Initial planning and later replanning use
   one session engine.
2. Drafting may coexist with execution; candidate publication requires
   project-wide quiescence and never auto-returns assignments.
3. Materialized identities and prior generations are immutable. Replacement
   planning may create a new active generation and move remaining work.
4. Reviews report evidence only; coordinators decide planning changes.
5. Sprawl escalation uses a generic planning-resolution link, never a dedicated
   remediation-authoring action.
6. Task/cycle verification is cost-bounded; initiative closure is the complete
   repository backstop; project closure does not repeat current evidence.
7. Process hygiene belongs to the starting role and repository. No target crate
   is assumed to have a supervisor.
8. The single SemVer transition belongs to project finalization.

Rejected alternatives: a sprawl-only authoring stage duplicates authority;
freezing all materialized planning prevents valid corrections; an impact graph
adds unnecessary policy architecture; and repository-wide process killing
cannot prove ownership.

## P13-S03 Declarative workflow

### P13-S03.1 Definition-owned identity

`WorkflowDefinition` owns normalized string-backed IDs for stages,
capabilities, prerequisite selectors, review protocols, submission policies,
invalidation policies, and verification profiles. Production consumers retain
only reusable engine primitives and query the active definition for semantics.

Lifecycle-stage transport values are validated definition strings. Adding,
removing, or reordering a stage that reuses existing primitives requires only
definition and fixture changes, not transport enums, persistence parsers,
dashboard catalogs, check-policy stage arrays, or role-routing matches.

The canonical digest includes definition identity, verification profiles,
capabilities, stages, and transitions in order. Unknown/dangling IDs,
duplicates, authority conflicts, unreachable stages, ambiguous transitions,
cycles, and unsupported policy combinations fail before MCP publication.

### P13-S03.2 Verification profiles

| Profile | Required evidence |
| --- | --- |
| `task_focused` | exact task RED/GREEN and deterministic checks |
| `cycle_unit` | affected component unit checks plus necessary focused integration |
| `initiative_full` | complete configured owning-repository gate |
| `project_finalization` | version, manifest, artifact, Git, and publication checks |
| `none` | no executable gate |

Stages/actions reference profiles. Check definitions reference profiles rather
than stage names.

Planning review uses `none`: its gate is structured planning evidence and the
planning-review verdict, not product test execution. Publication uses one
definition-owned closed mapping rather than a placeholder profile:

| Publication kind | Required profile |
| --- | --- |
| `cycle` | `cycle_unit` |
| `project` | `project_finalization` |

No other publication kind is accepted. Workflow validation requires every stage
profile and every publication-map value to resolve to one declared profile.

### P13-S03.3 Planning capability

Declare `planning_update`: coordinator role, project scope, available in every
started nonterminal project state, operation availability derived from the
session state, draft concurrency allowed, publication quiescence required,
frozen repository basis only, Git span forbidden, planning invalidation.
`drafting` permits prompt/allocate/edit/publish/return; `candidate_review`
permits prompt/status and the bounded pending-candidate withdrawal in S04.3 but
forbids allocation/edit/republication; an accepted/returned session permits only
readback. `complete` exposes no capability; completed projects first use
explicit reopen.

### P13-S03.4 Production stages

| Stage | Protocol | Target/prerequisite | Verification |
| --- | --- | --- | --- |
| `directive` | symbolic | project start | none |
| `planning_draft` | state, no action | no accepted snapshot | none |
| `planning_review` | planning review | published candidate | none |
| `implementation` | task implementation | accepted plan/predecessors | task focused |
| `task_review` | correctness review | same-task implementation | task focused |
| `holistic_cycle_review` | correctness review | descendant task reviews | cycle unit |
| `cycle_publication` | publication | accepted same-cycle review | cycle unit |
| `cycle_cleanup` | cleanup | verified same-cycle publication | none |
| `initiative_review` | correctness review | descendant cycle cleanup receipts | initiative full |
| `sprawl_review` | sprawl review | same-initiative correctness receipt | none |
| `project_finalization` | finalization | all sprawl closure/no resolution | project finalization |
| `project_review` | correctness review | accepted finalization | project finalization |
| `generated_planning_snapshot` | generation | accepted project review | project finalization |
| `authorized_publication` | publication | applicable accepted boundary | kind-mapped profile |
| `complete` | terminal | verified project publication | none |

Cycle publication is a distinct stage and publication kind after accepted cycle
review. It does not leave implementation. Its gate is `cycle_unit`; remote
readback and cleanup become initiative prerequisites. Project publication uses
`project_finalization`. Prerequisites reference stage ID, target relation, and
receipt kind; consumers add no sprawl/finalization dependency enum.

### P13-S03.5 Action and policy rows

The definition owns these exact action rows. `planning_draft`, `directive`, and
`complete` have no action. Precedence is total only among simultaneously eligible
actions; numeric gaps permit definition-only insertion.

| Stage | Activation | Target | Role/action | Precedence | Prerequisite selector |
| --- | --- | --- | --- | ---: | --- |
| `planning_review` | candidate published | project | reviewer/review | 10 | exact candidate |
| `implementation` | planning accepted/reconciled | every eligible task | worker/implement | 20 | accepted task predecessors and sequence publications |
| `task_review` | task implementation completed | completed task | reviewer/review | 30 | same-task implementation receipt |
| `holistic_cycle_review` | all current task reviews accepted | every ready cycle | reviewer/review | 40 | descendant task receipts |
| `cycle_publication` | current cycle review accepted | ready cycle | coordinator/publish | 50 | same-cycle correctness receipt and current cycle gate |
| `cycle_cleanup` | cycle publication remotely verified | ready cycle | coordinator/cleanup | 60 | same-cycle publication readback receipt |
| `initiative_review` | all current cycle cleanup receipts accepted | every ready initiative | reviewer/review | 70 | descendant cycle cleanup receipts |
| `sprawl_review` | current initiative review accepted | ready initiative | reviewer/review | 80 | same-initiative correctness receipt |
| `project_finalization` | all current sprawl results accepted and no open resolution | project | coordinator/finalize | 90 | every initiative correctness/sprawl receipt, descendant cycle cleanup receipts, and current initiative gate evidence |
| `project_review` | finalization accepted | project | reviewer/review | 100 | finalization receipt/span and all initiative closure |
| `generated_planning_snapshot` | project review accepted | project | coordinator/generate | 110 | project correctness receipt |
| `authorized_publication` | generated snapshot accepted | project | coordinator/publish | 120 | generation receipt and current project-finalization gate |

`cleanup` and `finalize` are new closed action kinds implemented by reusable
cleanup/finalization primitives. They replace no MCP command and are
selectable/submittable through existing coordinator operations. `author` is
removed from the live action kind schema. Historical compatibility is not
retained in the fresh family.

The policy rows are exact:

| Stage/protocol | Submission | Invalidation | Active project state |
| --- | --- | --- | --- |
| planning review | structured planning return/accept | planning | `planning_review` |
| implementation | worker Git completion | execution | `implementation` |
| task/cycle/initiative/project review | correctness decision | boundary | containing aggregate state |
| cycle publication | cycle publication completion/readback | cycle publication | `implementation` |
| cycle cleanup | coordinator cleanup result; Git span forbidden | cycle cleanup | `implementation` |
| sprawl review | sprawl decision | boundary | `implementation` |
| project finalization | coordinator Git completion plus version decision | finalization | `project_finalization` |
| generation | generated-planning completion | generation | `generated_planning_snapshot` |
| project publication | project publication completion/readback | project publication | `authorized_publication` |

For correctness reviews, the containing aggregate state is `implementation` for
task/cycle/initiative and `project_review` for project review. A cycle-publication
action targets the cycle and records no aggregate state advance. Its accepted
remote-readback receipt is a dependency fact, not the project publication
receipt.

### P13-S03.6 Normal transitions

The definition owns this ordered transition table:

| Source | Trigger/predicate | Destination/effect |
| --- | --- | --- |
| unstarted | project started | `planning_draft`; open/resume initial planning session on planning prompt |
| `planning_draft` | complete candidate published | `planning_review` |
| any started nonterminal state except `planning_review` | replacement candidate published and quiescent | `planning_review`; record interrupted state |
| `planning_review` | accepted candidate with no prior snapshot | `implementation`; seed initial actions |
| `planning_review` | accepted replacement | `implementation`; apply selective reconciliation |
| `planning_review` | changes requested/administrative return | `planning_draft`; resume same session with fresh guard |
| `implementation` | task/cycle/initiative/sprawl/cycle-publication/cycle-cleanup accepted but closure incomplete | stay `implementation`; unlock definition-derived dependants |
| `implementation` | every current initiative correctness/sprawl result accepted, every cycle cleanup accepted, and no open resolution | `project_finalization`; seed finalization |
| `project_finalization` | finalization accepted | `project_review`; seed project review |
| `project_review` | project review accepted | `generated_planning_snapshot`; seed generation |
| `generated_planning_snapshot` | generation accepted | `authorized_publication`; seed project publication |
| `authorized_publication` | project publication accepted and remotely verified | `complete` |

Opening or editing a planning session does not change the project state. Only
candidate publication interrupts it. Initial `planning_draft` has no earlier
state. Accepted planning always enters `implementation`; preserved receipts may
make the next derived action an initiative/sprawl/finalization action without
repeating unaffected work.

### P13-S03.7 Recovery and invalidation transitions

| Trigger | Required recovery/effect |
| --- | --- |
| draft session returned | restore the opened state; for initial planning remain `planning_draft`; for reopened complete restore `complete` |
| unreserved/evidence-free candidate withdrawn | invalidate pending review/candidate currentness; restore opened state; resume same session drafting with fresh guard |
| reserved/evidence-bearing candidate withdrawal attempted | reject with exact planning-review blocker; reviewed candidate remains immutable/current |
| planning review changes requested | retain findings/candidate history; resume same session in `planning_draft` |
| task/cycle/initiative/project changes requested | stay/return to `implementation`; invalidate exact changed task closure and all dependent containing boundary, cycle-publication, finalization, generation, and project-publication evidence |
| sprawl escalation | stay `implementation`; retain initiative correctness; record open resolution blocker; seed no action |
| sprawl blocked/returned | stay `implementation`; same sprawl generation remains unresolved until valid recovery submission/reselection policy permits it |
| cycle publication returned/failed | stay `implementation`; preserve accepted cycle review; retry/reconcile the same journaled publication operation |
| cycle cleanup accepted | stay `implementation`; record current cleanup receipt and unlock next declared cycle or initiative review |
| cycle cleanup blocked/failed | stay `implementation`; publication remains accepted; cleanup action blocks the next cycle and containing initiative/project closure |
| finalization returned/failed | stay `project_finalization`; preserve initiative/sprawl closure; retry or return to planning according to failure class |
| project publication interrupted/failed | stay `authorized_publication`; reconcile its journal before another mutation |
| direct reopen of nonterminal path | open/resume planning session constrained to selected closure; aggregate state stays until candidate publication |
| direct reopen of `complete` project/descendant | move to `planning_draft`, record `complete` as opened state, and open selected-closure session |
| replacement planning accepted | invalidate changed action inputs and all dependent review/publication/finalization evidence; reseed from the definition; preserve unaffected siblings |
| accepted review/gate evidence becomes stale | invalidate its action and every definition-derived dependant; never silently reuse it |

A project-review finding that can be corrected inside accepted task authority uses
the ordinary exact-task correction closure. A finding that changes planning is
returned as evidence; coordinator planning then publishes a replacement. Neither
review path allocates scope.

Sprawl `report_with_escalations` is terminal for that action generation: it is
returned evidence and is not checked out again. Later planning reconciliation
seeds a new sprawl generation after its resolution targets close. `blocked` may
be returned/reselected only through the existing administrative reviewer-return
contract with a fresh context; exact retry never creates a second result.

Cycle/publication invalidation is selective: changing one cycle invalidates that
cycle's publication/cleanup and its containing initiative/sprawl/project closure,
not published unaffected sibling cycles. Any non-version mutation after accepted
project finalization invalidates finalization and every later project action.

## P13-S04 Unified planning sessions

### P13-S04.1 State

One project has at most one current session:

```text
PlanningSession
├── session_id, project_path, generation, context_digest
├── state: drafting | candidate_review | accepted | returned
├── opened_stage
├── accepted_snapshot and candidate_snapshot exact ID/digest
├── repository_basis and allocation_cursor
└── resolution_bindings
```

Every command binds session ID/generation/context, repository basis, and the
expected cursor when allocating. Exact retry returns the original receipt;
changed, stale, cross-project, terminal, or returned reuse writes nothing.
Planning prompt atomically opens/resumes the session without assignment,
reservation, action, Git span, branch, worktree, or publication authority.

### P13-S04.2 MCP contracts

`coordinator_prompt` accepts:

```text
{mode:"assignment", path, generation, context_digest}
{mode:"planning", path:<project>}
```

It returns the corresponding closed variant. Planning mode returns the session,
lifecycle state, blockers, workspace, and creation authority; assignment mode
preserves frozen prompt semantics.

`coordinator_create` retains parentless project allocation and replaces child
`author` references with
`{session_id,project_path,generation,context_digest}`. The authorization is
serially reusable; each allocation advances/returns the cursor and stays within
the project.

`coordinator_edit` requires current drafting planning authority for started-project
documents and records session draft revisions without changing the accepted
snapshot. Planning-snapshot `coordinator_publish` requires the session guard,
complete candidate, repository basis, and resolution bindings; it publishes only
when quiescent. `coordinator_submit` gains draft-session return and the bounded
pending-candidate withdrawal variant in S04.3.
`coordinator_status` exposes session, candidate, reconciliation, sprawl, and
blockers. `coordinator_next` never returns a planning session.

All 28 operation names remain unchanged.

### P13-S04.3 Quiescence and review

Drafts do not disturb frozen assignments. Publication requires no project
assignment in `checked_out` or `blocked`, no live reservation, and no
nonterminal Git/publication operation. Other states do not block. Failure returns
exact blockers without mutation.

Publication freezes an immutable candidate and enters planning review. While the
session is `candidate_review`, planning prompt/status returns the exact candidate
and review state read-only. Create, edit, another publish, or ordinary draft
return fails with retryable `action_unavailable`, the current session guard, and
no mutation; no call can alter the reviewed snapshot ID/digest.

The coordinator may withdraw a candidate only while the planning-review action
is pending, unreserved, and has no finding, review evidence, submission, or
nonterminal operation. `coordinator_submit` with the exact session guard and
`outcome:"withdraw_candidate"` atomically invalidates the pending review action,
marks the candidate noncurrent, resumes the same session in `drafting` with a
fresh generation/context, and restores the opened aggregate state. If the review
is checked out, blocked, completed, submitted, or evidence-bearing, withdrawal
fails with the exact review blocker and no mutation; the reviewer must return or
submit a decision. Withdrawal and review acceptance are serialized so exactly
one can succeed. Exact withdrawal retry returns its receipt; changed/stale retry
writes nothing.

Planning-review changes requested preserve findings/candidate history and resume
the same session with fresh generation/context. Acceptance atomically promotes
the candidate, reconciles, closes the session, and resumes implementation.
Returning a drafting session archives only session-created entities; immutable
draft revisions remain noncurrent history. Initial planning uses this same path;
`planning_draft` owns no action branch.

### P13-S04.4 Reconciliation

Acceptance compares selected revisions and derived action inputs, preserves
unaffected actions/receipts, and invalidates/reseeds affected work and containing
boundary/finalization/publication evidence.

It may select a new generation for an active materialized P/I/S/C/T path, add
valid descendants, revise/remove future unmaterialized declarations/incoming
edges, and allocate initiatives for remaining work. It may not rewrite history,
reuse tombstoned paths, reparent/convert materialized paths, erase accepted
evidence, or reattribute work.

An underestimated materialized cycle retains its path/prior generation. Its new
generation can preserve completed work and bind remaining work to new
initiatives/cycles. Direct reopen uses this engine with a selected closure.

## P13-S05 Sprawl review and resolution

### P13-S05.1 Evidence

`sprawl_review` follows the exact current initiative correctness receipt and
uses `pisct-sprawl-reviewer` with `$pisct:sprawl-review`. Its prompt freezes
initiative generation, planning, correctness receipt, repository basis,
configured evidence, and inbound resolution links. It has empty write authority
and no Git span. It does not enter the correctness graph.

### P13-S05.2 Results

```text
SprawlReviewResult
├── result_id, initiative/action paths and generations
├── context_digest
├── verdict: clean | report | report_with_escalations | blocked
├── normalized result bytes/digest
├── prerequisite correctness receipt and repository basis
└── currentness/resolution state
```

| Verdict | Action state/effect |
| --- | --- |
| `clean` | accepted; satisfies closure |
| `report` | accepted; retains opportunities; satisfies closure |
| `report_with_escalations` | returned; records blocking evidence; grants no authority |
| `blocked` | blocked; records why review cannot finish |

Wrong-stage reports, invalid bounds/verdicts, changed retries, and stale
prerequisites fail without mutation. Exact retry is byte-identical.

### P13-S05.3 Generic resolution

A planning candidate may bind exact current blocking evidence ID/digest to
selected new/materially revised target paths/generations in the same project.
Bindings are bounded, duplicate-free, generation-ordered, acyclic, and stored
with the accepted candidate snapshot. Invalid, stale, cross-project, unrelated,
or cyclic bindings reject publication/acceptance.

Sprawl escalation may target a newer source-initiative generation or newly
allocated remediation initiatives. It remains unresolved until every target has
current accepted correctness and later `clean`/`report` sprawl evidence. A
target escalation carries later blocking evidence; `blocked` resolves nothing.
Project finalization requires current accepted sprawl for every initiative and
no unresolved link. Only coordinator planning allocates targets; reviewers never
expand scope.

## P13-S06 Verification and cleanup

### P13-S06.1 Check policy

Advance `.pisct/checks.json` to schema 2. Checks declare workflow verification
profile IDs instead of stage IDs. Role, disposition, provider, working directory,
timeout, and output bounds retain their behavior. Workflow/check-policy loading
validates all references; verification binds both digests.

For this repository:

- tasks run exact RED/GREEN and task deterministic checks;
- cycle review runs affected Rust unit/library tests plus required focused
  integration contracts;
- initiative review runs formatting, all-target Rust tests, required/advisory
  Clippy, comprehensive/stress conformance, release build, Node, plugin, and
  guidance checks;
- sprawl runs only adopted read-only evidence; and
- project finalization runs version/manifest, generated-plan, Git-integrity, and
  publication checks.

Evidence reuse requires unchanged Git tree, planning snapshot, workflow digest,
check-policy digest, and relevant toolchain/configuration. Version-only
finalization preserves initiative evidence; any other source/behavior change
invalidates it and returns to planning.

### P13-S06.2 Role-owned processes

PISCT defines ownership, not a supervisor. Workers and reviewers terminate/wait
for every process/session they start before return. Coordinators close their
processes and audit known worker/reviewer cleanup before advancing. Repository
guides may name long-running commands, canonical stop commands, and safe audit
commands. Without them, roles track exact handles/sessions they created. Only
proven owned processes may be terminated; interfering unknown processes block.

The MCP executor continues to reap only its own process groups on timeout or
cancellation. This internal behavior is not a target-repository capability.
Incomplete cleanup blocks as cleanup failure, never a false test failure.

The repository-guide template gains optional source-backed process inventory
guidance and creates no placeholders where no long-running operation exists.

### P13-S06.3 Cycle cleanup

After every successful cycle authority-remote readback, the coordinator proves
known processes closed, resolves affected Rust authority roots from committed
manifests/guidance, runs `cargo clean` once per root, and records the outcome in
the selected `cycle_cleanup` action. It is cleanup, not correctness/publication
evidence. Non-Rust repositories submit not applicable with source-backed
repository-kind evidence.

The accepted receipt is:

```text
CycleCleanupReceipt
├── cleanup_id, cycle path/generation, action ID/generation
├── exact cycle publication receipt ID/digest and remote readback SHA
├── repository/workspace authority roots and digest
├── role-owned process audit summary/digest
├── per-root result: cleaned | not_applicable
├── cargo invocation and bounded outcome for every cleaned root
└── context digest and recorded sequence
```

Success requires every applicable root to report a successful `cargo clean` and
all known role-owned processes closed. It accepts the action and gates the next
declared cycle, initiative review, and project finalization. The receipt creates
no Git span and does not change the published Git basis.

Failure uses the existing bounded blocked coordinator submission and preserves
the accepted publication. The cleanup action remains the exact blocker. After
the cause is resolved, administrative return invalidates that attempt, creates a
fresh cleanup action generation bound to the same current publication receipt,
and permits a new prompt/run/submission. Exact retry of either blocked or accepted
submission returns its original receipt; changed reuse writes nothing.

## P13-S07 Project finalization

`project_finalization` is selected only after all current initiatives have
accepted correctness/sprawl closure and no resolution is open. Its prompt selects
`$pisct:versioning`, exact version authority, initiative full-gate evidence,
planning, repository basis, and allowed paths.

It may change only source-backed version fields and coupled lockfile/plugin
fields. It creates one logical Git span through existing coordinator Git
validation. Product source, tests, behavior, dependencies, features, policy, or
unrelated documentation are rejected and require planning.

Version decisions are project-scoped and bind decision ID, project
path/generation, major/minor/patch/none classification, prior/result versions,
included initiative/sprawl evidence, repository/planning basis, and digest.
Exactly one is current per project generation.

Project review freezes accepted finalization and all initiative/sprawl closure.
Generation/project publication follow acceptance. Cycle/project publication have
distinct kinds and retry identities.

## P13-S08 Persistence, replay, dashboard, and errors

Advance to exact family identity `pisct:coordination:v10` with no migration,
alias, compatibility view, or dual-write. Its singleton family metadata contains
exactly the existing sorted keys `schema_contract_digest`, `schema_identity`, and
`workflow_contract_digest`; `schema_identity` is the v10 value, the schema digest
is derived from the complete compiled v10 catalog, and the workflow digest is
derived from the complete validated definition. Initialization publishes the
runtime only after catalog installation, exact metadata write/readback, ledger
validation, and projection rebuild commit atomically.

Store/rebuild definition identities/digest, sessions/drafts/
candidates/reconciliation, sprawl/results/resolution, finalization/version,
cycle/project publication/cleanup, profile-bound verification, and bounded
readback.

Any absent family initializes directly as v10. Every pre-v10, future, partial,
extra, altered, digest-mismatched, unavailable, or corrupt family fails before a
store/runtime handle is published, is never migrated/reset/overwritten, and is
byte-preserved with its sidecars.

Every mutation appends one canonical transaction and retry receipt. Rebuild
validates definition/check digests, session uniqueness, immutable generation
ancestry, resolution acyclicity, prerequisites, and no-Git-span rules. Old,
future, partial, corrupt, or mismatched stores fail before MCP publication and
remain byte-preserved.

| Condition | Failure |
| --- | --- |
| stale assignment/session/cursor/basis | retryable stale result/current guard |
| active work at planning publication | retryable quiescence result/blockers |
| invalid resolution/prerequisite | rejected input; no mutation |
| unsupported stage/profile/protocol | definition/policy load failure |
| wrong stage submission | invalid input; no mutation |
| incomplete process cleanup | cleanup blocker |
| post-publication `cargo clean` failure | publication retained; handoff incomplete |

Status/dashboard exposes current session/candidate, blockers, separate sprawl,
resolution, verification profile/basis, finalization/version, and publication
state without new mutation authority. Replay, exact retry, reopen, purge, schemas,
help, and conformance remain deterministic.

## P13-S09 Behavioral matrix

| Case | Required outcome |
| --- | --- |
| Initial/replacement planning | same session engine; no author checkout |
| Draft with active work | allowed; frozen assignments unchanged |
| Publish with active/blocked work | exact blockers; no mutation/auto-return |
| Changes requested/session return | same session resumes or accepted plan restores |
| Materialized cycle revision | stable path/history; new generation/selective reseed |
| Underestimated scope | completed evidence retained; remaining work reallocatable |
| Future declaration | only unmaterialized declarations/edges revised/removed |
| Direct reopen | unified session/reconciliation with selected closure |
| Initiative/sprawl order | each correctness receipt precedes its separate sprawl |
| Sprawl clean/report | accepted; no Git span/new work |
| Sprawl escalation | generic planning resolution; no reviewer authority |
| Same/new initiative remediation | later correctness+sprawl resolves source |
| Bad resolution | rejected without mutation |
| Project SemVer | one project-scoped decision after all sprawl closure |
| Non-version finalization | rejected to planning |
| Task/cycle/initiative/project gates | focused/unit/full/finalization respectively |
| Definition fixture stage | no consumer catalog edits |
| Role-owned/unknown process | owner closes; unknown never killed |
| Cycle readback | process audit then `cargo clean`; failure blocks handoff only |
| Git control | planning/sprawl spans unchanged; worker/finalization controls work |
| Retry/replay/purge | byte-stable receipts/equivalent projections |

## P13-S10 Distribution and acceptance

Update README/API help and bundled PISCT sources to agree with implementation.
Workflow guidance owns lifecycle gates/process hygiene; focused skills link to
it. Coordination explains planning-mode operations/recovery. Sprawl/versioning
reflect initiative evidence and project versioning. Plugin discovery remains
directory-based. No installed skill, `no-mcp/`, raw parser, manifest interface,
dependency, feature, MSRV, or unsafe-policy change occurs.

P13 is accepted when exact evidence proves:

1. all 28 operations and P/I/S/C/T paths remain;
2. live author actions are absent and one planning capability serves initial,
   active, review-driven, and reopen changes;
3. stages/profiles/capabilities/dependencies derive from one definition;
4. planning quiescence, immutable generations, and reconciliation match S04;
5. sprawl ordering, verdicts, generic resolution, and no-Git-span match S05;
6. verification selection/evidence reuse match S06 without an impact graph;
7. cleanup assumes no supervisor, never kills unknown work, and runs
   `cargo clean` after cycle publication;
8. SemVer occurs once at project finalization;
9. fresh persistence/replay/readback/contracts fail closed; and
10. documentation agrees while explicit exclusions remain untouched.

## P13-S11 Implementation and test outline

The implementation remains one single-repository cycle. The cycle plan owns task
ordering; this specification owns these module/API boundaries:

| Area | Required owned outcome |
| --- | --- |
| `coordination::workflow` | string-backed stage/profile/capability IDs, reusable prerequisite/action/policy rows, digest, validation, and schema generation |
| `coordination::role`, `mcp`, and tool registry | closed planning prompt/result variants, planning authorization, cleanup/finalization actions, sprawl/result/resolution inputs, unchanged 28 names, and exact help |
| lifecycle planning/reopen modules | one event-sourced session engine, quiescence, draft return, candidate review, immutable generation/reconciliation, and direct-reopen constraint |
| sprawl/finalization lifecycle modules | separate sprawl result projection, generic resolution graph, cycle cleanup receipts, project finalization/version decision, and eligibility derivation |
| check policy and verification | schema-2 profile references, definition/policy cross-validation, exact profile selection, digest binding, and evidence reuse/invalidation |
| schema/family/replay/store | exact v10 catalog/metadata, events/projections, retry, rebuild, purge, and byte-preserving rejection |
| dashboard/status/rendering | bounded read-only presentation of sessions, blockers, sprawl, resolution, cleanup, verification, and finalization |
| bundled skills/docs/profiles | implemented workflow, role-owned process rules, optional repository process inventory, project versioning, and current API/storage documentation |

New internal modules are permitted only when they own one row above; they must
replace, not duplicate, old author/reauthoring or stage-catalog paths. No public
Rust front-door module is added. Public serialized contracts change as specified,
so the compatibility classification is breaking/fresh-baseline. Dependencies,
features, edition, MSRV, unsafe policy, and generated product artifacts are
unchanged.

Named focused evidence must include:

- `definition_fixture_stage_reuses_primitives_without_consumer_catalog_edits`;
- `workflow_rejects_unknown_profile_capability_and_prerequisite_references`;
- `planning_prompt_opens_initial_and_active_sessions_without_assignment`;
- `planning_candidate_publish_requires_project_quiescence`;
- `candidate_review_is_immutable_and_rejects_draft_mutations`;
- `unreserved_candidate_withdrawal_resumes_draft_and_loses_race_to_review`;
- `planning_return_and_reopen_preserve_immutable_generation_history`;
- `reconciliation_reallocates_remaining_work_without_reparenting_materialized_paths`;
- `sprawl_waits_for_same_initiative_correctness_and_project_waits_for_all_sprawl`;
- `sprawl_escalation_requires_acyclic_project_local_planning_resolution`;
- `planning_and_sprawl_never_create_git_spans` with worker/finalization controls;
- `cycle_cleanup_receipt_gates_next_cycle_initiative_and_project`;
- `cycle_cleanup_failure_preserves_publication_and_recovers_with_fresh_generation`;
- `project_finalization_records_one_project_version_decision`;
- `non_version_finalization_change_returns_to_planning`;
- `verification_profiles_select_task_cycle_initiative_and_project_gates`;
- `v10_family_initializes_exactly_and_rejects_v9_future_partial_extra_and_mismatched_families_byte_preserved`;
- `planning_sprawl_cleanup_and_finalization_replay_retry_reopen_and_purge_are_deterministic`;
- MCP schema/help conformance proving 28 unchanged operation names and removed
  live `author`/`authored_planning` values; and
- guidance traces for target repositories with and without documented
  long-running processes, including unknown-process no-kill behavior and
  post-cycle `cargo clean` ordering.

The complete existing conformance, dashboard, Node/plugin, offline locked Rust,
Clippy/no-unsafe, release-build, and deterministic guidance checks remain final
initiative evidence. No implementation sequence or cross-repository handoff is
required.
