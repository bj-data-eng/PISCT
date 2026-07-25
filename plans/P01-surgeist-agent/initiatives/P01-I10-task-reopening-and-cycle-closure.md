# P01-I10 Task Reopening And Explicit Cycle Closure

## 1 Outcome

Make completion a reversible execution state and closure a separate explicit
publication state.

A coordinator can reopen one completed task with a required reason. The
transition atomically returns that task and every active, transitively dependent
completed task to pending, rejects overlap with dependent work that is still
checked out or blocked, and invalidates the current holistic-review verdict.
The immutable event ledger retains the exact affected task set and invalidated
review.

An open cycle can receive another task even when all current tasks are complete.
The pending addition makes its derived phase incomplete and invalidates its
current holistic-review verdict. A cycle becomes immutable only through an
explicit close command after all tasks are complete, a current clean holistic
review covers the exact published commit, and publication has been proven by the
coordinator.

## 2 Non-Goals

- No cycle reopening after explicit closure.
- No automatic creation, numbering, or selection of a replacement cycle.
- No deletion or rewriting of events, commands, task dependencies, review
  records, or Git attribution.
- No automatic cancellation or check-in of checked-out or blocked dependent
  work.
- No transient worker, reviewer, or session identity.
- No remote Git or hosting query from the MCP server; remote publication proof
  remains coordinator-owned.
- No cloud Turso, synchronization, authentication, authorization, CI, hook,
  registry publication, root-repository, or sibling-crate change.
- No compatibility tool alias, deprecated command spelling, alternate
  identifier form, or direct database escape hatch.
- No dependency, feature, MSRV, public crate-front-door, history-import manifest,
  coordination-run, handoff, or candidate contract change.

## 3 Ownership And Current Evidence

`surgeist-agent` owns the runtime coordination state machine, commands and MCP
schemas, append-only event ledger, local Turso projection and migration, replay,
queue derivation, Git-attribution index, loopback dashboard, README, and bundled
coordination guidance.

The current schema-eight implementation establishes these facts:

1. `TaskStatus::Completed` has no outgoing transition.
2. `check_in_task` accepts only checked-out or blocked tasks.
3. cycle completion is derived when every active task is completed.
4. `add_task` already emits an immutable `TaskAdded` event but rejects a
   completed cycle.
5. cycle rows have no closure or holistic-review projection.
6. task dependencies have an audited transitive-closure table.
7. event and projection writes already commit in one immediate Turso
   transaction.
8. Git attributions are independent current projections backed by immutable
   record and supersession events.

The project directive is
`plans/P01-surgeist-agent/P01-task-reopening-and-cycle-closure-directive.md`.
Its normalized SHA-256 digest is
`sha256:9517eb668e5baaf313f5073d26e597ee90a5c9f9395bdeac1f61947eda2c06e9`;
any change to that evidence invalidates this specification review.

## 4 Runtime Model

### 4.1 Owner And Phase

The crate owns three runtime concepts:

| Concept | Phase | Representation |
| --- | --- | --- |
| Task execution | Runtime projection | Existing `TaskStatus` plus an explicit reopen command/event |
| Holistic review | Runtime evidence projection | One current review per cycle backed by every immutable review event |
| Cycle closure | Runtime publication state | Open or closed state stored on the cycle projection |

Authored MCP requests normalize into owned `Command` variants before store
resolution. Store preparation resolves paths, state, dependencies, and current
review evidence into immutable event payloads. Projection application consumes
only resolved event payloads and never reconstructs command-time choices.

### 4.2 Task States

`TaskStatus` remains:

```text
pending -> checked_out -> completed
                       -> blocked -> pending
              \------------------> pending
```

The final transition is `reopen_task`, and is legal only from `completed`.
`check_in_task` remains limited to checked-out or blocked work and does not
become an alias for reopening.

Reopening one task computes its active transitive dependents from
`coordination_task_dependency_closure`:

1. any checked-out or blocked dependent rejects the complete command without an
   event or projection change;
2. every completed dependent is included in deterministic hierarchy order in
   the `TaskReopened` event and returned to pending;
3. pending dependents remain pending and become ineligible through the existing
   dependency predicate;
4. archived dependents remain unchanged; and
5. the explicitly reopened task and invalidated completed dependents retain
   their identity, dependencies, history, and direct Git attribution.

### 4.3 Cycle Phases And Closure

An open cycle keeps the derived phases `planned`, `in_progress`, `blocked`, and
`complete`. An active closed cycle has phase `closed` regardless of its task
rows; archive presentation takes precedence as defined below.

Completion requires at least one active task and every active task currently
registered in the cycle to be completed. A cycle with zero active tasks remains
`planned` and cannot be reviewed or closed. Completion does not seal the roster,
preserve a review verdict, or prove publication.

Closure is an explicit terminal state. A closed cycle rejects:

- task addition or reopening;
- cycle rebasing;
- task checkout, check-in, block, or completion;
- new Git attribution directly to the cycle or one of its tasks; and
- another holistic-review or closure command.

Closure is execution immutability, not a prohibition on auditable
administration. `update_entity` may correct a closed cycle or task title or path,
`set_entity_archived` may archive or restore it, and
`supersede_git_commit` may retire, replace, or move an existing current
attribution from or into a closed cycle with its required reason. Supersession
must begin from an existing attribution and retains its immutable correction
trail; `record_git_commit` cannot create an unpaired attribution directly in a
closed cycle. These administrative commands retain stable internal identities
and do not create work. An archived closed cycle reports phase `archived`;
restoring it reveals phase `closed` again. No command reopens a closed cycle.

Closure requires at least one task and every task row, including archived tasks,
to be completed. This prevents restoration from exposing incomplete work inside
a closed cycle.

### 4.4 Holistic Review

`HolisticReviewVerdict` is the closed choice `clean | not_clean`. A current
cycle-review projection records:

- verdict;
- full reviewed commit SHA;
- review artifact URI and SHA-256 digest;
- recording ledger sequence;
- validity; and
- invalidating ledger sequence when invalid.

`record_cycle_review` requires an active, open cycle with at least one active
task and with every active task completed. A newer review replaces only the
current projection row; every earlier review event remains in the ledger.

Adding or reopening work invalidates a current review in the same transaction.
Cycle or descendant changes that alter the execution contract, task scope,
specification binding, or active roster also invalidate it. Git attribution
addition or correction invalidates an open review because it changes the
presented review scope. After closure, supersession remains an explicitly
allowed administrative correction: it can change the current recursive
attribution projection, but it does not alter or invalidate the immutable
terminal review and closure evidence. The timeline exposes the correction and
its reason.

### 4.5 Replay-Safe Review Invalidation

`CycleReviewInvalidationDefinition` contains one affected cycle identity and
its exact current review recording sequence. Command preparation resolves a
deterministically ordered `review_invalidations` vector embedded in every event
variant that can invalidate an open cycle review:

| Event payload | Invalidation trigger |
| --- | --- |
| `TaskAdded` | A task is appended to the reviewed cycle |
| `TaskReopened` | Completed work is reopened in the reviewed cycle |
| `CycleRebased` | The reviewed cycle changes specification revision |
| `EntityUpdated` | The reviewed cycle or one of its tasks changes path or title |
| `EntityArchiveChanged` | The reviewed cycle or one of its tasks changes active scope |
| `GitCommitRecorded` | New attribution targets the reviewed cycle or one of its tasks |
| `GitCommitSuperseded` | A correction changes current attribution in the reviewed cycle scope |
| `RepositoryHistoryImported` | One atomic import changes any reviewed open cycle scope |

The vector is empty when no current valid review exists and contains every
distinct affected open cycle in deterministic hierarchy order.
`GitCommitSuperseded` can contribute at most two; one repository-history import
can contribute many. Closed cycles affected by a supersession contribute no
invalidation entry. A correction crossing a closed and an open reviewed cycle
invalidates only the open review; a correction between closed cycles has an
empty vector. Existing persisted payloads decode the additive field as an empty
vector; this is persistence-schema evolution, not an alternate MCP command or
compatibility alias.

Projection application accepts each invalidation only when the named cycle has
that exact valid review sequence, then marks every entry invalid with the
current event sequence. A duplicate cycle, missing review, or mismatched current
review state is projection corruption and aborts replay. This makes invalidation
deterministic without re-running command-time scope or review lookup.

## 5 Commands And Events

### 5.1 Reopen Task

The MCP command is:

```text
reopen_task(
  command_id,
  workspace_id,
  actor_workspace_id?,
  expected_workspace_sequence,
  task_path,
  reason
)
```

`reason` is required, trimmed, and non-empty. The task path must resolve to one
active completed task in an active open cycle.

The command emits one `TaskReopened` / `task_reopened` event containing:

- the explicitly reopened task identity;
- its prior completed state;
- every active transitive completed dependent identity in deterministic order;
- the required reason; and
- the replay-safe review-invalidation vector from clause `4.5`.

Projection application returns the named tasks to pending, clears checkout and
blocker fields, invalidates the named review, and advances affected
`last_sequence` values atomically.

### 5.2 Add Task

The existing `add_task` request and `TaskAdded` event remain the only append
contract. Its completed-cycle rejection is replaced by a closed-cycle
rejection.

Appending to an open complete cycle inserts the new pending task and
dependencies and invalidates the current review through the event's
`review_invalidations` vector in one event/projection transaction. Existing task rows,
dependency edges, events, and Git attribution are untouched.

### 5.3 Record Holistic Review

The MCP command is:

```text
record_cycle_review(
  command_id,
  workspace_id,
  actor_workspace_id?,
  expected_workspace_sequence,
  cycle_path,
  verdict,
  reviewed_commit_sha,
  artifact_uri,
  artifact_digest
)
```

The commit is a full 40- or 64-hex object ID. The artifact URI is non-empty and
the digest is canonical `sha256:<64 lowercase hex>`.

The command emits `CycleReviewRecorded` / `cycle_review_recorded`. The resolved
payload owns the cycle identity and complete review definition. Recording is
allowed only while the cycle remains open, at least one active task exists, and
all active tasks are completed. A zero-active-task cycle returns an invalid
hierarchy transition rather than vacuous review evidence.

### 5.4 Close Cycle

The MCP command is:

```text
close_cycle(
  command_id,
  workspace_id,
  actor_workspace_id?,
  expected_workspace_sequence,
  cycle_path,
  published_commit_sha,
  publication_attestation_uri,
  publication_attestation_digest
)
```

The attestation URI is non-empty and its digest is canonical
`sha256:<64 lowercase hex>`. The retained artifact is the coordinator's
immutable assertion that external remote-main readback proved publication. The
local server validates and records the assertion but does not dereference it,
query a remote, or independently prove its contents.

The command requires:

1. an active open cycle;
2. at least one active task and every task, including archived tasks, completed;
3. one current, valid, clean holistic review;
4. `published_commit_sha` equal to that review's full commit SHA; and
5. valid publication-attestation fields supplied only after the coordinator's
   external remote readback.

It emits `CycleClosed` / `cycle_closed` with the cycle identity, clean-review
sequence, published commit, and publication attestation URI and digest.
Projection application records terminal closure without changing any task,
review, dependency, event, or Git-attribution row.

### 5.5 Existing Mutator Matrix

Existing mutation behavior at an open reviewed cycle and a closed cycle is
exact:

| Command | Open reviewed cycle | Closed cycle |
| --- | --- | --- |
| `add_task` | Apply and invalidate review | Reject |
| `reopen_task` | Apply and invalidate review | Reject |
| `rebase_cycle` | Apply and invalidate review, including when currently complete | Reject |
| `update_entity` on cycle/task | Apply and invalidate review | Apply as administrative identity correction |
| `set_entity_archived` on cycle/task | Apply and invalidate review | Apply; archived phase masks closed until restore |
| `check_out_next_task` within cycle | Normal eligibility after invalidation-producing work | No eligible task; explicit task-state writes reject closed ancestry |
| `check_in_task` or `set_task_state` | Normal task-state rules | Reject |
| `record_git_commit` on cycle/task | Apply and invalidate review | Reject |
| `supersede_git_commit` affecting cycle scope | Apply and invalidate each affected open review | Apply retirement, replacement, or movement as audited correction; invalidate only another affected open review |
| `record_cycle_review` | Replace current review | Reject |
| `close_cycle` | Apply only under clause `5.4` | Reject |
| `apply_repository_history_import` | Existing atomic import plus open-review invalidation rules | Only exact reuse of a closed cycle, its tasks, dependencies, and current Git attributions; reject every create or update in that scope |
| `update_entity`, archive, or Git record outside cycle scope | Existing behavior | Existing behavior |
| `purge_workspace` | Existing explicitly authorized whole-workspace deletion | Same explicit whole-workspace exception |

Project-, initiative-, or sequence-level identity and archive changes do not
alter the stored closed cycle contract. Descendant canonical paths continue to
derive from current ancestor paths exactly as before.

## 6 Invariants And Errors

Every mutation retains workspace cursor and idempotency semantics. A failed
precondition emits no event and changes no projection row.

| Invalid request | Required domain failure |
| --- | --- |
| Reopen a non-completed task | Invalid hierarchy transition naming the task path and current requirement |
| Reopen or mutate a closed cycle | Invalid hierarchy transition naming the closed cycle path |
| Reopen while a transitive dependent is checked out or blocked | Invalid hierarchy dependency naming every conflicting dependent path |
| Record review for an empty active roster or before all active tasks complete | Invalid hierarchy transition naming the cycle path |
| Record review or close an archived hierarchy | Existing archived-entity failure |
| Close with no task rows or any incomplete active or archived task | Invalid hierarchy transition naming the cycle path |
| Close without a current valid clean review | Invalid hierarchy transition naming the missing, stale, or non-clean requirement |
| Close with a different publication SHA | Invalid hierarchy transition naming both exact SHA roles without internal IDs |
| Close with an empty or malformed publication attestation | Invalid model input before store mutation |
| Repeat closure under a different command ID | Invalid hierarchy transition naming the already closed cycle |

Internal IDs may appear in immutable payload storage but never replace canonical
paths in MCP diagnostics.

## 7 Persistence, Replay, And Migration

Fresh stores use schema `9`.

The cycle projection gains terminal closure state, close sequence, published
commit, and publication-attestation URI and digest. A current cycle-review
projection table stores the fields from clause `4.4`. Its rows are rebuildable
and are deleted with their workspace by the existing guarded purge.

Startup upgrades schema `8` to `9` atomically:

1. add the cycle closure fields with open defaults;
2. create the current cycle-review projection;
3. preserve every ledger, hierarchy, dependency, Git, coordination, and
   candidate row;
4. leave every existing cycle open because no historical explicit close event
   exists;
5. update the schema version only after the complete transition succeeds; and
6. roll back every change on failure.

Existing event variants remain byte-valid. New event variants replay closure,
review, and reopening deterministically. The eight event payloads in clause
`4.5` accept only the additive invalidation vector; historical forms of the
seven existing variants decode it as absent. Rebuild starts cycle
rows open and derives later state only from ordered events. Projection audit
verifies that a closed cycle has a valid clean review matching its published
commit, has canonical publication-attestation fields, has at least one task, and
contains no incomplete active or archived task rows.

Repository-history import format `3` remains unchanged and imports cycles open.
Historical closure requires the same explicit review and close events after the
atomic import; the manifest cannot invent review or publication evidence.
Changes to reviewed open cycles resolve every affected current review into the
`RepositoryHistoryImported.review_invalidations` vector before preview digest
construction; apply repeats that resolution and replay consumes the persisted
vector.

Import resolution treats a closed cycle as a read-only subtree:

1. the existing cycle and every existing descendant task must resolve to
   `ImportOperation::Reuse`;
2. task state, archive state, path, title, specification binding, and dependency
   declarations must exactly match the current projection;
3. Git attributions targeting the closed cycle or its tasks must use immutable
   `match` and exactly match current attribution;
4. a task or attribution create, any cycle or task update, or any changed
   dependency in that subtree is an import issue that rejects the complete
   preview and apply;
5. ancestor administration and new sibling cycles retain existing behavior; and
6. apply repeats the same closed-scope validation inside its transaction, so a
   closure after preview makes the preview stale and the complete apply fails
   without an event or partial projection.

Exact reuse emits no review invalidation because it changes no closed state or
current attribution.

## 8 Read And Dashboard Contract

`CycleSnapshot` adds these exact JSON fields after `phase`:

```text
holistic_review: CycleReviewSnapshot | null
closure: CycleClosureSnapshot | null

CycleReviewSnapshot:
  verdict: clean | not_clean
  reviewed_commit_sha: string
  artifact_uri: string
  artifact_digest: string
  recorded_sequence: integer
  valid: boolean
  invalidated_sequence: integer | null

CycleClosureSnapshot:
  published_commit_sha: string
  publication_attestation_uri: string
  publication_attestation_digest: string
  review_sequence: integer
  closed_sequence: integer
```

The exact compact cycle record becomes:

```text
C	<path>	<phase>	<review-state>	<active-or-archived>	<bound-revision-path>	<title>
```

`review-state` is exactly `unreviewed`, `clean`, `not_clean`, or `invalidated`.
A valid review uses its verdict value; any invalid review uses `invalidated`.
Phase independently distinguishes `complete`, `closed`, and `archived`.
Detailed review and closure evidence remains JSON-only.

This is an intentional additive JSON model change and an intentional breaking
change to the positional compact `C` record in the pre-1.0 MCP contract. No
alternate compact grammar or legacy field order remains.

The dashboard renders complete, review, invalidation, and closed states without
adding write controls. Closed cycles remain inspectable, retain their tasks and
Git review scope, and are visually distinct from merely complete cycles.

MCP tool descriptions, schemas, annotations, structured errors, server
instructions, and exact roster tests expose only the three canonical new
commands and current path notation.

## 9 Guidance Contract

README and bundled coordination guidance define the lifecycle facts:

1. task completion does not close a cycle;
2. appending or reopening work invalidates the current holistic review;
3. an active dependent must be reconciled before its completed dependency can
   reopen;
4. closure records one clean-reviewed commit and one publication attestation;
   and
5. later source work belongs to another cycle after closure.

The canonical workflow remains the sole owner of task review, holistic review,
cycle-plan status, publication, and remote-readback procedure. Lifecycle
guidance references that procedure and does not copy it.

The coordinator remains the only coordination-plane writer. Reopening does not
transfer ownership, create a worker identity, or weaken the fresh-queue and
cursor rules.

## 10 Test Contract

Focused tests must prove:

1. completed task reopening, required reason validation, and immutable event
   payload;
2. deterministic active transitive completed-dependent invalidation;
3. atomic rejection when a transitive dependent is checked out or blocked;
4. preservation of task identity, dependency edges, timeline history, and direct
   Git attribution;
5. append-after-complete success and append-after-close rejection;
6. review recording preconditions, replacement, invalidation, and retained
   ledger history;
7. closure preconditions, exact reviewed/published SHA equality, publication
   attestation validation and persistence, terminal rejection, and read
   representation;
8. zero-task, zero-active-task, archived-task, archived-closed, restore, and
   closed-cycle mutator behavior from clauses `4.3` and `5.5`, including
   supersession within and across open and closed cycle scopes;
9. history-import exact reuse of closed subtrees and atomic rejection of cycle,
   task, state, dependency, or Git-attribution creation or update in those
   subtrees;
10. schema-eight upgrade preservation, rollback, reopen, and schema-nine replay;
11. projection rebuild equivalence with reopen, review, close, and every
    replay-safe invalidation event;
12. the exact compact and JSON read schemas, MCP roster, structured failures,
    and dashboard states; and
13. no regression in checkout eligibility, same-cycle acyclic dependencies,
    Git review aggregation, history import, purge, coordination runs, handoffs,
    or candidates.

Tests use only in-memory or disposable Turso stores. The installed coordination
database is not opened by implementation workers or reviewers.

## 11 Product And Repository Impacts

| Concern | Impact |
| --- | --- |
| Public Rust front door | Existing exports remain; additive serialized MCP models stay crate-owned |
| MCP | Three additive mutation tools and additive JSON fields; compact `C` record intentionally changes |
| Persistence | Schema `9` with exact atomic schema-eight migration |
| Event ledger | Three additive immutable event kinds; no rewrite or deletion |
| History import | Format `3` unchanged; imported cycles start open |
| Dashboard | Read-only lifecycle and review-state representation |
| Dependencies and features | Unchanged |
| Generated artifacts | None |
| MSRV | Preserve Rust `1.97` |
| Root integration | None |
| Safety | No executable `unsafe` |
| SemVer | Anticipated minor because the MCP and persisted lifecycle model expand |

## 12 Rejected Alternatives

1. Treating task completion as permanent closure was rejected because holistic
   review occurs only after task completion and can discover required work.
2. Reusing `check_in_task` for completed work was rejected because check-in
   returns reserved work and would erase the semantic difference between release
   and accepted-work invalidation.
3. Silently reopening checked-out or blocked dependents was rejected because it
   would cancel active coordination without proving assignment reconciliation.
4. Deleting prior review or completion events was rejected because the ledger is
   the authoritative audit history.
5. Making every completed cycle mutable forever was rejected because a published
   review range requires an explicit terminal boundary.
6. Inferring closure from task count, Git attribution, or handoff candidates was
   rejected because none proves the same clean-reviewed head was published.
7. Extending the history-import manifest was rejected because this initiative
   requires explicit review and publication evidence, not an authored historical
   assertion.

## 13 Initiative Acceptance

1. Every required outcome in project directive clause `1` is implemented through
   canonical MCP commands and immutable events.
2. Completion remains derived and reversible; closure is explicit, terminal,
   and tied to one valid clean review, an identical published commit, and one
   immutable publication attestation.
3. Reopening atomically invalidates the target, every active transitive completed
   dependent, and the current holistic review while preserving all history and
   Git attribution.
4. An open complete cycle accepts a new task and a closed cycle rejects new work.
5. Schema-nine migration and ledger replay preserve all existing installed-state
   semantics and leave historical cycles open.
6. Compact reads use the exact seven-field cycle record, JSON reads use the
   exact nested evidence shapes, and structured errors, server instructions,
   dashboard, README, and focused skills expose one consistent lifecycle.
7. `cargo fmt --check`, `cargo test --offline --locked --all-targets`,
   `node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs
   tests/widget_bridge.test.mjs tests/dashboard-fixture-lifecycle.test.mjs`,
   `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F
   clippy::too_many_lines -D warnings`, `cargo build --offline --locked
   --release --bin surgeist-agent-mcp`, `cargo run --offline --locked --bin
   surgeist-agent-mcp -- --help`, `cargo run --offline --locked --bin
   surgeist-agent-mcp -- print-path`, `git diff --check`, the canonical plan
   validator for the directive/specification/cycle, quick validation of
   `skills/coordination` and `skills/workflow`, and the canonical owned-Rust
   executable-`unsafe` scan all pass.
