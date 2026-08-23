# P13 Initiative Sprawl Review

## P13-S00 Outcome

Add one plane-selected `sprawl_review` action for every initiative. It becomes
selectable only after that initiative's correctness review is accepted, and
every initiative sprawl decision must be accepted before the project review can
be selected.

Sprawl review is a read-only mechanical-opportunity review with durable plane
evidence. It is not a correctness boundary, does not supersede the initiative's
current correctness receipt, grants no implementation authority, and creates no
Git span.

## P13-S01 Scope and non-goals

This repository owns the workflow declaration, lifecycle execution, MCP input
and output schemas, frozen prompts, durable event/replay behavior, dashboard and
check-policy classification, conformance evidence, and current documentation.

The initiative does not:

- change Project/Initiative/Sequence/Cycle/Task paths or add a hierarchy level;
- let a reviewer or sprawl result turn opportunities into findings, issues,
  tasks, cycles, initiatives, or authorized implementation;
- let sprawl itself revise scope, planning, correctness receipts, or accepted
  source; the coordinator may separately author reviewed remediation planning
  within the current project as specified by P13-S04.2;
- add the initiative-closing version action, change publication order, or create
  tags, changelogs, releases, or registry publication;
- give a reviewer write authority, a commit requirement, or a Git span;
- add runtime-authored workflow configuration, dependencies, features, unsafe
  code, migration, aliases, or compatibility shims;
- edit installed skills, `no-mcp/`, raw-guidance parsers, CI, hooks, package or
  plugin versions, MSRV, or unrelated plans.

The exact fresh-only database family may advance when the durable contract or
schema digest changes. Prior-family migration is out of scope.

## P13-S02 Current evidence and resolved boundary

At cycle base `8ffeeb70b6dcecca7035db2ecb20cef0813c83db`, the compiled
workflow ends its initiative-level action chain at `initiative_review` and then
permits `project_review`. Bundled `skills/sprawl-review/SKILL.md` already defines
the missing initiative-closure role, evidence rules, and verdicts, while
`skills/workflow/references/closure-gate.md` requires a canonical plane action.

Correctness review receipts are keyed by hierarchy path and deliberately expose
one current accepted receipt per path. A second correctness receipt on the same
initiative path would make receipt selection ambiguous and incorrectly classify
mechanical opportunities as correctness findings. Therefore:

- the accepted `initiative_review` remains the initiative's current correctness
  receipt;
- `sprawl_review` owns a separate durable result bound to its action, generation,
  frozen context, accepted initiative-review evidence, and repository Git basis;
- project-review eligibility requires both the existing current initiative
  correctness receipts and accepted sprawl results for every initiative.

This is a new engine semantic, not merely another `BoundaryReview` row. The
declarative stage remains the owner of its identity, placement, authority,
submission policy, and invalidation class; closed Rust code implements the new
sprawl decision primitive.

## P13-S03 Workflow definition

Insert this production stage between initiative and project review:

| Field | Required value |
| --- | --- |
| Stage | `sprawl_review` |
| Active project stage | `implementation` |
| Engine primitive | sprawl review |
| Activation | accepted planning snapshot |
| Target | every initiative |
| Role/action | reviewer / review |
| Precedence | 8 |
| Dependency | accepted same-initiative `initiative_review` |
| Review kind | sprawl |
| Submission | sprawl decision |
| Invalidation | boundary |
| Terminal | false |

Shift `project_review`, `generated_planning_snapshot`, and
`authorized_publication` as specified below. Preserve all other stage identities
and precedence.

Escalation also requires one conditional definition-owned action stage:

| Field | Required value |
| --- | --- |
| Stage | `sprawl_remediation_planning` |
| Active project stage | `implementation` |
| Engine primitive | sprawl remediation authoring |
| Activation | current sprawl escalation |
| Target | project owning the escalated initiative |
| Role/action | coordinator / author |
| Precedence | 9 |
| Dependency | exact unresolved sprawl result |
| Review kind | none |
| Submission | consumed by replacement planning publication |
| Invalidation | planning |
| Terminal | false |

`sprawl_remediation_planning` is not seeded by ordinary planning acceptance and
is absent from the clean/report path. `REPORT_WITH_ESCALATIONS` derives exactly
one such action for the current unresolved result. Shift `project_review`,
`generated_planning_snapshot`, and `authorized_publication` to precedences 10,
11, and 12. A project-review action is never selectable while a current
remediation-authoring action or unresolved binding exists.

The action topology and selector implementation must prove:

1. one sprawl action is seeded per initiative at the canonical initiative path;
2. its review generation is unique among review actions at that path;
3. it is ineligible until the exact current initiative-review action and receipt
   are accepted for the same planning snapshot;
4. project review is ineligible while any current initiative sprawl action is
   pending, checked out, blocked, returned, completed-but-unaccepted, stale, or
   invalidated;
5. accepting every sprawl action makes project review eligible when its existing
   correctness dependencies also pass;
6. scoped checkout cannot bypass either ordering rule;
7. normal acceptance, replanning, boundary changes, accepted-task reopening, and
   direct reopening invalidate and reseed sprawl through definition-owned
   boundary invalidation without a consumer-maintained stage catalog.
8. escalation derives one project-scoped remediation-authoring action; ordinary
   sprawl acceptance derives none, and exact retry never duplicates it.

The normal persisted project-stage progression remains unchanged:

```text
unstarted -> authored_planning -> planning_review -> implementation
  -> generated_planning_snapshot -> authorized_publication -> complete
```

## P13-S04 Sprawl decision model

The MCP submission contract adds a sprawl report selected only for a frozen
`sprawl_review` assignment. The canonical result has:

```text
SprawlReviewResult
├── verdict: clean | report | report_with_escalations | blocked
└── result: bounded non-empty exact reviewer result
```

Submission mapping is exact:

| Reviewer verdict | Submission disposition | Action result | Workflow effect |
| --- | --- | --- | --- |
| `CLEAN` | accepted | accepted | permits later project review |
| `REPORT` | accepted | accepted | retains opportunities; permits later project review |
| `REPORT_WITH_ESCALATIONS` | changes requested | returned | remains in implementation and requires corrective reviewed planning |
| `BLOCKED` | blocked with bounded summary | blocked | remains in implementation until reviewability is restored |

`REPORT` opportunities are evidence only. They cannot create work, expand the
initiative, reopen accepted correctness, or authorize source changes. A
correctness escalation is intake for a corrective planned cycle within the
current project authority; it cannot create a new initiative or expand scope by
itself.

For a blocked submission, the existing bounded `summary` input is normalized as
the exact `result` of a `blocked` sprawl decision. The canonical submission
receipt exposes the same `SprawlReviewResult` for all four verdicts; non-sprawl
submissions omit that field. Thus blocked retry, digest, event, projection,
replay, readback, and invalidation use the same stage-specific evidence contract
as accepted and escalated results rather than an untyped side channel.

The exact result bytes and digest are bound into the append-only role event,
retry identity, canonical submission receipt, replay validation, and readback.
Malformed verdicts, empty/oversized results, report/stage mismatches, ordinary
boundary reports on sprawl, sprawl reports on other stages, and retry payload
changes fail without mutation.

Sprawl decisions do not enter the correctness review graph, author boundary
findings, replace current initiative receipts, or alter finding lineage.

### P13-S04.1 Corrective planning after escalation

`REPORT_WITH_ESCALATIONS` records a current escalated sprawl result and moves the
checked-out sprawl action to returned-with-corrective-planning-required. That
returned action is not eligible for checkout or a second verdict. It grants no
planning write authority and seeds no task, cycle, or initiative. The same
atomic decision derives the one `sprawl_remediation_planning` coordinator action
defined by P13-S03; that action is the only new authority created by escalation.

The coordinator must use the existing implementation-stage replanning route:

1. check out the exact remediation-authoring action and choose one source-backed
   placement under P13-S04.2;
2. author the bounded planning and, only for the new-initiative placement,
   allocate through that action's narrow creation authority;
3. publish a replacement immutable planning snapshot through the existing
   planning publication command, atomically consuming the action;
4. let the existing `replanning_requested` transition select `planning_review`;
5. obtain acceptance of the replacement planning snapshot;
6. complete the reconciled corrective tasks and boundary reviews through the
   normal dependency graph; and
7. obtain a new initiative review before the replacement sprawl action can be
   selected.

Publishing the replacement snapshot atomically invalidates the returned action
and dependent project review while retaining the escalation as current
remediation-required evidence. Planning acceptance uses the existing
reconciliation rules to preserve unaffected execution and reseed every
invalidated action with a fresh generation. Only a later accepted sprawl result
that closes the exact remediation binding under P13-S04.2 can resolve the
escalation and contribute to project-review eligibility.

The replacement snapshot must differ in immutable selected revision authority
and remain inside the current project. An identical or cross-project candidate
is rejected; the sprawl verdict itself cannot allocate a path or create an
initiative. Retry replays the same escalation receipt without another event.
Direct reopen, planning reconciliation, purge, and projection rebuild reproduce
the same current/escalated/remediation-pending/resolved result and action state.
If valid corrective planning cannot be authored, the escalation remains the
explicit blocker.

### P13-S04.2 Coordinator-owned remediation placement

The coordinator, not the reviewer, chooses exactly one remediation placement in
the replacement planning proposal:

| Placement | Authority and closure |
| --- | --- |
| Revise the existing initiative | Author reviewed corrective cycles/tasks under the source initiative. Its later accepted replacement sprawl result resolves the escalation. |
| Add a remediation initiative | Allocate one new initiative under the same current project through normal coordinator planning, then author and review its bounded cycles/tasks. Its accepted initiative review and later accepted sprawl result resolve the source escalation. |

Checkout freezes the exact escalation result identity/digest, source initiative,
project, accepted planning snapshot, current correctness receipt, repository
basis, and one-use allocation cursor. Its creation capability permits only:

- revisions and new cycle/task descendants under the source initiative; or
- exactly one newly allocated direct initiative child of the same project and
  the descendants needed to describe its bounded remediation.

It forbids another project, a second new initiative, sibling edits outside the
chosen placement, implementation, Git publication, and any Git write. Creation uses
the existing `coordinator_create` operation with this distinct frozen reference;
all old authored-planning references keep their existing behavior.

The replacement planning publication carries a typed remediation binding from
the exact escalated result identity and digest to the chosen initiative path and
the checked-out authoring action. For a new initiative, the path must have been
causally allocated by that action, belong to the same project, and appear in the
replacement snapshot. For existing-initiative revision, the target is the
source initiative and the snapshot must select changed or additive owned
planning there. A reviewer cannot choose or mutate the binding.

Publication validates the frozen assignment, current result, cursor, placement,
selected revisions, worktree, and retry identity, then atomically marks the
authoring action accepted/consumed, records the binding, publishes the candidate,
creates the ordinary planning-review action, and applies the existing
`replanning_requested` advance. Manual `completed`, `accepted`, return, or
generic submission of the remediation-authoring action is forbidden. Exact
publication retry returns the same receipt; changed reuse, a consumed reference,
or any stale field writes nothing.

Planning review rejects a missing, duplicate, stale, cross-project, unselected,
or multiply targeted binding. Acceptance makes the binding current, keeps
project review ineligible, and seeds only the ordinary actions implied by the
accepted planning snapshot. The target initiative then completes its normal
tasks, cycle reviews, initiative review, and sprawl review.

The target sprawl prompt freezes the source escalation result and remediation
binding as prior evidence. `CLEAN` or `REPORT` on that target atomically records
the target result and marks the source escalation resolved by its exact result
identity. `REPORT_WITH_ESCALATIONS` carries or replaces the unresolved evidence
under a new result; `BLOCKED` resolves nothing. Project review requires every
initiative's ordinary accepted sprawl evidence plus no unresolved escalation or
remediation binding. A resolution chain must be acyclic, remain inside one
project, and terminate at a current accepted sprawl result.

Adding a remediation initiative does not reopen, revise, or erase the source
initiative's correctness receipt. It is a coordinator-authored, planning-reviewed
project decision justified by durable sprawl evidence, not reviewer-driven scope
expansion.

## P13-S05 Frozen authority and profile routing

Checkout remains read-only but freezes the same repository identity, worktree,
base commit/tree, status digest, planning snapshot, checks, constraints, and
stale-context digest used by reviewers. It additionally binds the accepted
same-initiative review action/receipt required by P13-S03.

For `sprawl_review`, `reviewer_prompt` returns profile
`pisct-sprawl-reviewer` and skill `pisct:sprawl-review`; it must not return the
ordinary correctness-review profile as the primary role. `reviewer_verify`
applies unchanged stale-context and bounded-evidence checks. Any unavailable,
ambiguous, stale, or mismatched prerequisite fails closed.

The accepted Git basis is evidence only. Checkout may use the existing empty
reviewer write authority and reservation mechanics, but no sprawl submission may
call worker Git completion or insert into `coordination_git_spans` or
`coordination_git_span_commits`. Acceptance, report retention, escalation, block,
return, retry, reopen, replay, and purge all preserve that rule.

## P13-S06 Checks and process behavior

The source-owned check policy assigns the accepted warning-denied Required
Clippy check and the adopted non-denying Advisory Clippy check to
`sprawl_review`, for reviewer/coordinator roles as applicable. Advisory Clippy no
longer uses `initiative_review` as its proxy. Do not add full project closure
gates to sprawl review; those remain at their existing holistic/publication
levels.

Sprawl prompt evidence identifies active commands and the no-fetch/offline
constraints from current policy. A review may inspect already-produced evidence
or run its configured read-only checks. It must not start long-running service
processes. Test and publication workflows retain the existing stale-process
hygiene and post-publication `cargo clean` rules.

## P13-S07 Persistence, replay, dashboard, and API impacts

- The MCP tool inventory and operation names remain unchanged.
- Lifecycle-stage schemas gain `sprawl_review` and conditional
  `sprawl_remediation_planning` in definition order.
- Submission schemas gain only the stage-discriminated sprawl result shapes.
- Durable role events and canonical receipts bind the exact sprawl result.
- A stage-owned sprawl-result projection exposes at most one current result per
  sprawl action generation, distinguishes accepted, escalated, blocked, and
  invalidated currentness, and rebuilds only from the append-only event.
- Remediation bindings and resolution links are append-only, project-local,
  acyclic, retry-safe, and rebuildable; project eligibility fails closed on a
  missing, stale, ambiguous, unresolved, or cross-project link.
- Projection rebuild, retry, reopen, purge, and historical validation reproduce
  or reject the same sprawl state deterministically.
- Dashboard/status surfaces classify the action as initiative-scoped sprawl,
  distinguish it from initiative correctness review, and expose its current
  state without treating its result as a correctness receipt.
- The workflow contract digest and any exact source-owned expectations update to
  the new definition.
- If durable schema changes are required, advance to one exact fresh-only family;
  old, partial, future, extra, or digest-mismatched families fail before service
  publication and remain byte-preserved.

No new MCP operation, runtime dependency, feature, public Rust workflow API, or
generated product artifact is introduced.

## P13-S08 Behavioral matrix

| Case | Required outcome |
| --- | --- |
| One initiative | initiative review -> sprawl review -> project review |
| Multiple initiatives | each sprawl waits for its own initiative review; project waits for all sprawl results |
| Initiative review pending/blocked/returned | corresponding sprawl is not selectable |
| Other initiative accepted | does not unlock this initiative's sprawl |
| Sprawl `CLEAN` | durable accepted result; project may proceed when all peers pass |
| Sprawl `REPORT` | durable accepted opportunities; no work or Git authority |
| Sprawl escalations | durable current escalation; returned action cannot be retried; replacement snapshot enters existing planning review and invalidates/reseeds sprawl |
| Existing-initiative remediation | reviewed replacement planning; later accepted same-initiative sprawl resolves the source escalation |
| New-initiative remediation | coordinator allocates it under the same project; planning review accepts the binding; its accepted initiative and sprawl reviews resolve the source escalation |
| Remediation-authoring retry | exact publication retry is byte-identical; changed or consumed reuse writes nothing |
| Unauthorized allocation | ordinary reviewer/sprawl reference, cross-project parent, second initiative, or stale remediation reference is denied without mutation |
| Sprawl blocked | no project selection; canonical blocked result and exact summary bytes retained |
| Wrong report kind/stage | invalid input; no mutation |
| Same retry | byte-identical receipt; no duplicate event |
| Changed retry payload | conflict; no mutation |
| Scoped project checkout before sprawl | no eligible action |
| Replanning/reopen after sprawl | stale sprawl and dependent project actions invalidate/reseed deterministically |
| Sprawl submission | Git span table counts unchanged |
| Worker completion control | existing worker Git span still created and validated |
| Old workflow digest/family | fail closed before publication; bytes unchanged |

## P13-S09 Acceptance

P13 is complete when source and transport evidence prove:

1. the definition contains exactly one `sprawl_review` row in the specified
   order and all generic consumers derive its stage identity from that row;
2. per-initiative ordering and all-initiative project gating cannot be bypassed;
3. every verdict has the exact durable, replayable, fail-closed behavior above;
4. both remediation placements are planning-reviewed, project-local,
   non-bypassable, and close only through accepted sprawl evidence;
5. the conditional remediation-authoring action is the sole allocation authority,
   is narrowly scoped, one-use, retry-safe, and consumed only by replacement
   planning publication;
6. profile/check routing selects the sprawl role and both established Clippy
   policies without adding full closure gates;
7. initiative correctness receipts and finding lineage remain unchanged;
8. no sprawl path creates a Git span, while the worker control still does;
9. direct reopen, replanning, replay, rebuild, purge, dashboard, MCP schemas, and
   conformance remain deterministic;
10. all changed current documentation agrees with source and no installed skill,
   `no-mcp/`, raw parser, dependency, feature, version, MSRV, or unsafe boundary
   changes.

## P13-S10 Cycle decomposition

One cycle is sufficient:

- add the declarative stage and exact ordering model;
- add the durable sprawl submission, remediation-authoring capability, profile,
  and no-Git-span contract;
- close persistence, replay, dashboard, conformance, check policy, and current
  documentation under the changed workflow digest.

The cycle may use multiple logical tasks, but no later cycle or cross-repository
handoff is required.
