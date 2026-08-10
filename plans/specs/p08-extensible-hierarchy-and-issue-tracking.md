# P08 Extensible Hierarchy And Issue Tracking Specification

## P08-S01. Outcome

P08 restores the hierarchy's intended long-lived behavior and adds a durable
issue domain. Completion closes one accepted body of work; it never makes a
project, initiative, sequence, or cycle permanently unable to receive another
valid child. A coordinator can explicitly reopen any completed non-leaf
`P/I/S/C` item, author an additive descendant branch, review its replacement
planning snapshot, execute only new or materially affected work, repeat the
required enclosing reviews and publication, and retain all unaffected accepted
history.

The same coordination plane also provides first-class issues attached to any
`P/I/S/C/T` item. Issues have server-owned identity, bounded content, priority,
state, optimistic revision, comments, immutable history, bounded readback, and
dashboard visibility. They are not planning-review findings, planning
documents, tasks, or lifecycle gates.

The completed repository has these properties:

1. every active completed project, initiative, sequence, or cycle can enter a
   new explicitly scoped reauthoring session;
2. the session can allocate the valid child kind and a complete descendant
   branch without granting authority outside the reopened parent;
3. replacement-snapshot review and reconciliation preserve unaffected accepted
   actions, reviews, Git evidence, revisions, allocation history, and prior
   publication evidence;
4. new work repeats every review, versioning, generation, and publication stage
   whose observable basis changed;
5. equivalent reopen and issue-mutation retries return their original receipts,
   while changed or stale requests have no effect;
6. issues can be created, edited, commented on, transitioned, listed, and read
   on every hierarchy kind, including completed or archived items;
7. issue history and current issue state rebuild exactly from the append-only
   role ledger and survive supported schema migration; and
8. direct service behavior, MCP stdio, compiled discovery/help, dashboard,
   documentation, and bundled coordinator guidance expose one consistent
   contract.

P08 is owned entirely by the `surgeist-agent` repository. It is a public MCP,
persistence, lifecycle, replay, dashboard, documentation, and conformance
initiative.

## P08-S02. Non-goals

- No external issue service, remote synchronization, authentication system,
  user directory, notification delivery, webhook, email, label taxonomy,
  sprint, estimate, due date, or wall-clock SLA.
- No automatic conversion between an issue and a task, planning finding,
  specification section, or review report.
- No automatic lifecycle block from issue priority or state. A coordinator must
  resolve an issue into reviewed planning before it becomes implementation
  authority.
- No mutation of existing accepted descendant documents or dependencies merely
  because an ancestor is reopened. Reauthoring is additive hierarchy work plus
  the minimum reopened-parent document update needed to describe that addition.
- No deletion, reassignment, or reparenting of an issue. Its attachment is
  immutable; history is never rewritten.
- No task child, alternate hierarchy kind, free-form path, caller-assigned
  hierarchy code, or caller-assigned issue identity.
- No reopening of an archived parent. Archived items still support issue
  attachment and issue readback.
- No parallel reauthoring sessions inside one project. Existing unrelated work
  is preserved, but only one structural planning mutation owns the project at a
  time.
- No root-facade, sibling-crate, gitlink, root API-artifact, or cross-repository
  implementation in this leaf initiative.
- No new dependency, Cargo feature, unsafe allowance, CI workflow, repository
  hook, arbitrary executable, or shell-string verification surface.
- No compatibility alias for a retired P01 command and no resurrection of the
  deleted predecessor coordination plane.

## P08-S03. Current evidence and confirmed defects

The current source has one project-scoped lifecycle projection. P/I/S/C entity
rows contain identity, hierarchy, title, archive state, and document ownership,
but no independent completion or extension generation. `LifecycleStage::Complete`
has no successor, `coordinator_next` finds no eligible action at that stage, and
`coordinator_start` treats every already-started project as an idempotent no-op.

Child allocation itself already has the required durable properties. Each
immediate parent owns monotonic numbering for its one valid child kind; allocation
uses immutable history; events retain textual and internal parent identity; and
exact create receipts recover lost responses. The blocker is lifecycle authority:
`coordinator_create` requires a checked-out coordinator author assignment in
`authored_planning`, and no such assignment exists after completion.

Active replanning preserves unchanged accepted work and creates actions for new
tasks, but snapshot publication currently admits only authored planning,
planning review, or implementation. It cannot begin from a completed cycle,
sequence, initiative, or project. The current planning projection also permits
only initial authoring or implementation as an interrupted state.

An earlier predecessor plane implemented completed-task reopening and task
append to an open cycle. Its authoritative documents deliberately made an
explicitly closed cycle immutable, and commit `8d7a20e013a6f0716ad5d16e8196d2aa96b86b92`
later deleted that entire predecessor implementation. P03 restored active
project replanning but did not restore structural extension after a parent had
completed. Current lifecycle tests require project `Complete` to remain without
an eligible action. P08 therefore corrects both a lost behavior family and the
broader user requirement that every non-leaf parent remain extensible.

The current database also has planning/implementation findings, but those rows
are review evidence. They bind snapshots, revisions, sections, assignments, and
evidence records and may be invalidated when planning changes. Reusing findings
for user-managed issues would make issue identity and visibility depend on
review lifecycle. P08 adds a separate domain instead.

## P08-S04. Ownership, phases, and compatibility

| Concept | Owner | Phase | Compatibility |
| --- | --- | --- | --- |
| Reopen request/result and issue request/results | `coordination::role` and MCP adapter | protocol | three additive MCP tools plus additive status/stage shapes; three new variants in the public closed `ToolName` enum |
| Parent completion and reauthoring session types | focused private lifecycle-extension module | model/service | new closed private states and one public stage |
| Reauthoring transitions and planning reconciliation | `coordination::lifecycle` | service | existing lifecycle gains explicit rewind/resume paths |
| Issue identity, content, priority, state, revision, and commands | focused private issue module | model | new closed domain |
| Reopen and issue events/receipts | role ledger and lifecycle command boundary | persistence | additive event families, strict historical decoding |
| Reopen and issue current/history projections | focused reducers and store readers | persistence/read model | additive canonical v7 schema |
| Reopen eligibility/status | lifecycle status producer | read model | additive scoped status field |
| Issue paging/history | dedicated issue reader | read model | new bounded read-only tool |
| Dashboard issue summaries and reopen state | dashboard projection | read model/UI | additive separate views; findings unchanged |
| Raw transport and compiled descriptors | MCP conformance harness | protocol test | final inventory grows from 23 to 26 tools |

The public Rust front door retains its existing reexports, but its closed
`ToolName` enum gains `CoordinatorIssue`, `IssueRead`, and `CoordinatorReopen`.
Adding variants to that exhaustive public enum is a breaking Rust API change for
downstream exhaustive matches. MCP changes remain additive at the method level
but deliberately change the exact closed tool inventory, lifecycle-stage schema,
scoped status result, help descriptors, and plugin documentation. Existing
request and result schemas for the original 23 tools remain byte-equivalent
except where `coordinator_prompt` and `coordinator_status` must expose
reauthoring state. No other public Rust type or reexport changes.

The persistence identity changes from canonical v6 to canonical v7. Exact v6
and exact canonical v5 databases remain supported migration inputs under the
atomic chain in P08-S15. Unknown, partial, modified, future, or relationally
corrupt families continue to fail closed.

## P08-S05. Parent completion model

### P08-S05.1. Semantic owner

The lifecycle owner derives whether one non-leaf entity is complete from the
current accepted snapshot and non-invalidated action projection. Entity-table
rows do not gain a mutable `complete` boolean. Completion is evidence-backed
state, not manually authored metadata.

Only active entities represented by the current accepted snapshot are eligible.
A parent with no task-bearing descendant is incomplete. Historical invalidated
actions do not satisfy completion.

### P08-S05.2. Closed completion predicates

| Parent kind | Completion predicate |
| --- | --- |
| Project | project lifecycle stage is `complete`, with its current authorized-publication action accepted |
| Initiative | every current descendant task implementation/review is accepted, every current descendant cycle holistic review is accepted, and this initiative's current sprawl and SemVer actions are accepted |
| Sequence | it contains at least one current task-bearing cycle, and every current descendant task implementation/review and cycle holistic review is accepted |
| Cycle | it contains at least one current task, every current task implementation/review is accepted, and its current holistic review is accepted |
| Task | never a parent and never eligible for structural reopening |

The predicate is independent of issue state. An archived, unknown, wrong-
workspace, snapshot-absent, invalidated, or incomplete parent is not reopenable.

### P08-S05.3. Readback

Scoped `coordinator_status` adds a required `reopen` field:

```text
reopen: null | {
  state: "incomplete" | "eligible" | "reauthoring",
  generation: unsigned integer,
  interrupted_stage: lifecycle stage | null,
  opened_sequence: unsigned integer | null
}
```

The value is null only for a task. `generation` begins at zero and advances once
for every successfully opened session on that exact parent. `eligible` means
the closed predicate was true in the same read transaction. `reauthoring`
identifies the one active session. Compact status renders the same state and
generation without exposing internal entity or session UUIDs.

## P08-S06. Reauthoring session model

### P08-S06.1. Phase separation

P08 adds `LifecycleStage::Reauthoring` and public
`LifecycleStageInput::Reauthoring`. Initial `AuthoredPlanning` has no accepted
snapshot and may establish the entire project. `Reauthoring` always has an
accepted base snapshot, an eligible completed parent, an interrupted project
stage, and an exact parent scope. Those different invariants must not share one
loosely flagged state.

One private `ParentReauthoringSession` owns:

- server-generated session identity;
- workspace, project, parent entity identity, canonical parent path, and kind;
- monotonically increasing parent reopen generation;
- exact accepted base snapshot identity and digest;
- project lifecycle stage interrupted by the reopen;
- normalized nonempty reason;
- fresh coordinator author action and its generation;
- opening event/workspace sequence;
- the identities of entities created through the session; and
- state `authoring | candidate_review | resumed | returned`.

Only one `authoring` or `candidate_review` session may exist in a project.
Completed and returned session history remains immutable.

### P08-S06.2. Opening transition

`coordinator_reopen` performs one atomic transition:

1. resolve and authorize the caller as the owning workspace for the submitted
   hierarchy path;
2. parse a non-task P/I/S/C path, resolve the exact active entity identity, and
   evaluate its completion predicate;
3. require the submitted expected reopen generation to equal current state;
4. require no other active reauthoring session and no checked-out or blocked
   assignment in the project;
5. freeze the current accepted snapshot and observed project stage;
6. create a fresh parent-scoped coordinator author action at `reauthoring`;
7. append `ParentReauthoringOpened`, apply its session/action/lifecycle
   projections, persist an exact receipt, and advance the role cursor in one
   mutation transaction; and
8. return the committed result.

The event records all server-derived identities and the exact prior stage so
replay never re-evaluates mutable hierarchy or action state to guess the
transition.

The project-stage transition is exactly:

```text
<observed completed-parent stage> -> reauthoring
```

At `reauthoring`, `coordinator_next` selects only the session's coordinator
author action. Every pre-existing project action is paused by stage selection
but retains its state, assignment-free reservation state, generation, snapshot
basis, and evidence. Replay requires the event's observed stage to equal the
pre-event project projection and its completion definition to identify the
submitted parent at the recorded accepted snapshot.

### P08-S06.3. Candidate publication and review transition

Candidate snapshot publication while the project is at `reauthoring` validates
the complete additive branch and records the candidate against the active
session, but it does not change project stage or create an eligible review
action. The current author must then submit the normal two transitions:

```text
checked_out -> completed -> accepted
```

Author completion leaves the project at `reauthoring`. Author acceptance
atomically performs:

```text
project stage: reauthoring -> planning_review
session state: authoring -> candidate_review
author action: completed -> accepted
planning-review action: new pending action at stage planning_review
```

The planning-review action is bound to the candidate snapshot, accepted base
snapshot, session identity, reopened parent identity/generation, and original
pre-reopen project stage. At `planning_review`, `coordinator_next` selects only
that review action. No pre-existing project action becomes current merely
because its own stage equals the recorded pre-reopen stage.

Canonical v7 stores two distinct facts instead of overloading the existing
planning projection's `interrupted_stage` field:

- `candidate_origin`, the closed value `initial | active_replan |
  parent_reauthoring`; and
- `resume_stage`, the exact project stage observed before an active replan or
  parent reauthoring opened, null only for initial planning.

For a parent-reauthoring candidate, `candidate_origin` is
`parent_reauthoring` and `resume_stage` is the session's original pre-reopen
stage. `reauthoring` is never stored as `resume_stage`. The active session keeps
the same original stage independently so event/reducer validation can prove the
planning projection and session agree.

### P08-S06.4. Author return and candidate return

Returning a reauthoring assignment before a candidate snapshot is accepted
appends a dedicated session-return event, releases any reservation, invalidates
the session's unpublished author action, archives every entity created by that
session, and restores the exact interrupted project stage. The return event
retains those entity identities and allocation codes as immutable retired
history, so no code is reused and no unaccepted entity can execute or become an
ambiguous input to a later session.

A planning review that requests changes returns to `reauthoring` with a fresh
author generation scoped to the same parent and session. It does not create a
new reopen generation. The accepted base snapshot and interrupted stage remain
frozen until a replacement is accepted or the session is returned.

The exact changes-requested transition is:

```text
project stage: planning_review -> reauthoring
session state: candidate_review -> authoring
review action: checked_out or completed -> returned with structured report
candidate projection: cleared as current, retained as immutable history
author action: fresh pending generation at stage reauthoring
```

The session's original `resume_stage` is unchanged. A report-free
administrative return/release of the planning reviewer does not return to
authoring: it leaves the project at `planning_review`, keeps the session in
`candidate_review`, and creates or permits a fresh reviewer generation under
the existing recovery contract.

A full session return is valid only from its `reauthoring` author action in
`checked_out` or `blocked` state. It performs:

```text
project stage: reauthoring -> <session resume_stage>
session state: authoring -> returned
author action: checked_out or blocked -> returned
candidate projection: cleared if one was published but not accepted
```

It archives session-created entities, clears `candidate_origin` and
`resume_stage` from the current planning projection, releases the session
reservation, and makes the previously paused actions selectable under the
restored stage. A completed author must either be accepted into planning review
or be handled by an existing explicitly modeled administrative recovery; it
cannot use the ordinary session-return transition.

### P08-S06.5. Acceptance and completion of a session

Planning-review acceptance atomically performs:

```text
project stage: planning_review -> implementation
session state: candidate_review -> resumed
review action: completed -> accepted
candidate snapshot: promoted to accepted
candidate_origin/resume_stage: cleared from current planning projection
reconciliation: applied in the same event transaction
```

The event retains the original stage and candidate origin as immutable history.
Subsequent implementation and review actions use the normal project lifecycle.
Finishing the affected review/version/generation/publication closure does not
delete the session; it makes the parent's next reopen generation eligible when
its completion predicate again holds.

## P08-S07. Public parent-reopen contract

P08 adds the normal coordinator tool `coordinator_reopen`. It is not an
administrative correction.

```text
CoordinatorReopenRequest {
  path: canonical P/I/S/C path,
  expected_generation: unsigned integer,
  reason: normalized nonempty UTF-8, at most 2048 bytes
}

CoordinatorReopenResult {
  path: canonical reopened parent path,
  project_path: canonical project path,
  generation: unsigned integer,
  workspace_cursor: unsigned integer,
  operation: "parent_reopened"
}
```

The request and result deny unknown fields. The result's `workspace_cursor` is
the existing hierarchy allocation cursor and does not advance merely because a
session opened. The session's role event advances the independent role cursor.
The tool is mutating, non-destructive, idempotent for an exact request, and
closed-world.

The exact normalized request key binds actor and owning workspace incarnations,
repository identity, parent entity identity/path/kind, expected generation,
accepted snapshot, observed project stage, and reason. Receipt lookup precedes
current-state rejection. An exact lost-response retry returns the byte-equal
result; any changed request is a distinct intent and must satisfy current state.

After success, `coordinator_next` at the reopened parent or project selects the
pending author action. `coordinator_prompt` returns the ordinary frozen prompt
plus creation context. The prompt's action path is the reopened parent, stage is
`reauthoring`, and creation authorization is limited to that parent and its
descendants.

## P08-S08. Scoped additive authoring

### P08-S08.1. Allowed mutations

Within a reauthoring session, coordinator author authority permits:

- `coordinator_create` beneath the reopened parent or any descendant created in
  the session, using the normal direct-parent kind rules and allocation cursor;
- document editing and immutable revision publication for the reopened parent's
  document and entities created in the session;
- dependency edges whose target task was created in the session and whose
  dependency is any task in the same project; and
- one complete replacement planning snapshot rooted at the existing project.

It forbids:

- creating under a pre-existing descendant other than the reopened parent;
- editing, archiving, restoring, reparenting, or republishing a pre-existing
  descendant document;
- adding a dependency from a pre-existing task to a new task;
- touching a sibling or ancestor outside the reopened parent scope; and
- submitting a snapshot whose pre-existing selected revisions or dependency
  edges changed outside the reopened-parent revision explicitly authored by the
  session.

Each successful create persists the reauthoring session identity with the new
entity so later authorization and replay use identity, not path-prefix guesses.

### P08-S08.2. Required complete addition

Before replacement snapshot publication, the session must have created:

1. at least one direct child of the reopened parent; and
2. at least one task descendant of every newly created branch represented in
   the candidate snapshot.

The valid minimal additions are therefore:

| Reopened parent | Required new branch suffix |
| --- | --- |
| P | `I/S/C/T` |
| I | `S/C/T` |
| S | `C/T` |
| C | `T` |

One session may create multiple direct children and complete subtrees. Empty
shells, missing documents, unpublished revisions, or a candidate with no new
task are rejected without lifecycle effect.

### P08-S08.3. Existing create semantics

P08 retains server-owned codes, immediate-parent allocation, exact cursor
checks, immutable allocation history, internal/textual parent replay checks,
cross-workspace frozen authorization, and create receipts. Reauthoring changes
only which current author assignment can supply the frozen reference and which
parents that reference permits.

## P08-S09. Replacement review, reconciliation, and resumed closure

Publishing a valid replacement snapshot from reauthoring creates a planning-
review action bound to the accepted base, candidate snapshot, reauthoring
session, reopened parent, and interrupted stage. The author assignment is
completed/accepted through the existing coordinator submission boundary before
planning review becomes eligible.

Planning-review acceptance performs one atomic reconciliation:

- preserve every current accepted implementation/review action whose exact
  document/dependency inputs are unchanged;
- create implementation actions for every new task;
- invalidate only actions whose exact dependency or planning inputs changed;
- always invalidate and reseed the holistic review of an existing reopened
  cycle when tasks were appended to it;
- seed holistic review for every newly created cycle;
- invalidate/reseed sprawl and SemVer actions only for initiatives containing a
  changed or new cycle;
- invalidate/reseed project generation and authorized publication;
- retain every old event, finding/evidence record, revision, Git span,
  allocation record, accepted action, review, version decision, generated
  operation, and publication record as immutable history;
- mark superseded current projections explicitly rather than deleting them; and
- advance to `implementation` because every valid extension contains at least
  one new task.

Planning-review rejection preserves the base snapshot and returns to the same
session. A corrupt or partial reconciliation rolls back the report, lifecycle,
action, reservation, session, and receipt effects together.

After new task review, the normal lifecycle traverses holistic cycle review,
initiative sprawl review, SemVer classification, generated planning snapshot,
and authorized publication according to the affected current action graph.
Previously accepted unaffected actions satisfy their dependencies without
being rerun. Publication produces a new immutable project candidate and returns
the project to `complete` after all current work is accepted.

## P08-S10. Reopen concurrency, retry, and error matrix

| Condition | Result | Effect |
| --- | --- | --- |
| active completed P/I/S/C, current generation, no conflicting assignment/session | success with fresh generation | one event, action, session, receipt |
| exact successful retry, including after author checkout or later lifecycle progress | original byte-equal result | none |
| changed path/reason/generation after success | stale or rejected intent | none |
| task path | `invalid_input` | none |
| malformed path/reason or oversized reason | `invalid_input` | none |
| unknown/wrong-workspace parent | existing scoped authorization/not-found failure | none |
| archived parent | `coordination_rejected` | none |
| incomplete or invalidated parent | `coordination_rejected` with completion reason | none |
| stale reopen generation | `stale_generation` with expected/observed values | none |
| another active session in the project | retryable `coordination_rejected` | none |
| checked-out or blocked project assignment | retryable `coordination_rejected` | none |
| stale workspace/incarnation/repository binding | existing structured authority failure | none |
| replay identity, stage, completion basis, or receipt mismatch | `corrupt_ledger` | startup/mutation fails closed |
| candidate lacks required direct child/task/document/revision | `coordination_rejected` | session remains authoring |
| author returned before candidate acceptance | session returned; prior project stage restored | one modeled return event |

No error may partially allocate a hierarchy code, advance a reopen generation,
change current lifecycle stage, release an unrelated reservation, or alter an
accepted snapshot.

## P08-S11. Issue domain model

### P08-S11.1. Identity and attachment

`IssueId` is a private semantic UUIDv7 identity generated by the server.
An issue binds one workspace, one stable entity ID, its canonical P/I/S/C/T path
at creation, and its entity kind. Attachment never changes. Path readback is
validated against the entity projection; replay rejects mismatched stored
identity/path/kind.

Issue creation accepts active or archived entities and does not require an
active project lifecycle, assignment, planning snapshot, repository checkout,
or document revision. This is what makes issues available on every item,
including completed parents and historical archived work.

### P08-S11.2. Content and bounds

Private semantic types own normalization:

- `IssueTitle`: trimmed, nonempty, no control characters, at most 512 UTF-8
  bytes;
- `IssueDetail`: LF-normalized, nonempty after trimming, permits newline/tab,
  no other control characters, at most 16,384 UTF-8 bytes;
- `IssueCommentBody`: the same newline/control rules, at most 16,384 UTF-8
  bytes; and
- `IssueTransitionReason`: trimmed/nonempty, no control characters, at most
  2,048 UTF-8 bytes.

`IssuePriority` is the closed choice `low | normal | high | critical`.
Priority expresses coordinator ordering only and never implies review severity
or lifecycle blocking.

### P08-S11.3. State and revision

`IssueState` is the closed choice:

```text
open | in_progress | blocked | resolved | closed
```

Every issue begins `open` at revision one. Every successful edit, comment, or
state transition advances its monotonic positive revision exactly once and
advances the workspace's independent issue cursor exactly once.

Every workspace issue cursor begins at zero. The first valid issue create must
submit `expected_issue_cursor: 0` and returns cursor one. An issue read on a
workspace with no issue events returns cursor zero, an empty page, total zero,
and no continuation. Issue cursors occupy the existing nonnegative signed-64-bit
persistence domain and reject overflow before mutation.

Allowed state transitions are:

| From | To |
| --- | --- |
| open | in_progress, blocked, resolved, closed |
| in_progress | open, blocked, resolved, closed |
| blocked | open, in_progress, resolved, closed |
| resolved | open, closed |
| closed | open |

Self-transitions and every unlisted transition are invalid. Every state change
requires a reason. Reopening a resolved or closed issue returns it to `open` and
retains the prior resolution/closure in history.

### P08-S11.4. History

Issue history is an immutable ordered sequence of:

```text
created | edited | commented | state_changed
```

Each entry records issue ID, resulting revision, actor workspace provenance,
role-event and workspace sequence, operation-specific normalized content, and
the resulting current priority/state where applicable. The role ledger has no
wall-clock contract; event order is authoritative. P08 does not invent
timestamps from process time.

## P08-S12. Public issue mutation contract

P08 adds `coordinator_issue`, a closed tagged mutation tool:

```text
CoordinatorIssueRequest {
  command:
    { operation: "create", path, expected_issue_cursor, title, detail, priority }
  | { operation: "edit", path, issue_id, expected_issue_cursor,
      expected_revision, title, detail, priority }
  | { operation: "comment", path, issue_id, expected_issue_cursor,
      expected_revision, body }
  | { operation: "transition", path, issue_id, expected_issue_cursor,
      expected_revision, state, reason }
}

IssueMutationResult {
  issue_id,
  path,
  operation: "created" | "edited" | "commented" | "transitioned",
  revision,
  issue_cursor,
  state,
  priority
}
```

All levels deny unknown fields. The caller supplies no issue identity on create,
entity identity, workspace identity, actor identity, event identity, revision
result, sequence, or history identity.

Issue writes are authorized to the workspace owner resolved from the submitted
path. They do not use assignment generations or worktree reservations because
issues remain writable before start, during execution, after completion, and on
archived entities. Wrong-workspace and ambiguous path resolution fail closed.

Every normalized mutation has an immutable request key and receipt. Receipt
lookup occurs before issue cursor/revision validation, so an exact lost-response
retry returns the byte-equal result. A changed request at the same old cursor or
revision returns `stale_generation` with the relevant expected/observed values
and performs no mutation.

An edit replaces title, detail, and priority together and leaves state unchanged.
A comment changes no issue metadata except revision/cursor and comment count.
A transition changes only state and records its reason. There is no no-op edit,
empty comment, silent transition, delete, or attachment change.

## P08-S13. Public issue read contract

P08 adds read-only `issue_read`:

```text
IssueReadRequest {
  path: canonical P/I/S/C/T path,
  query:
    { kind: "list", include_descendants, states?, priorities?,
      after?, limit, issue_cursor? }
  | { kind: "detail", issue_id, history_after_revision?, limit,
      issue_cursor? },
  format: "summary" | "json" | null
}
```

`limit` is 1 through 128. Missing state/priority filters select all values;
present arrays must be nonempty, unique, and canonical. List order is canonical
IssueId order. The continuation token is the last IssueId. Detail history order
is ascending revision, and `history_after_revision` is the last returned
revision.

The first page may omit `issue_cursor` and receives the current workspace issue
cursor. Every continuation requires that exact cursor. Any intervening issue
mutation returns a structured stale-cursor failure instead of mixing page
epochs. An item/history cursor that does not belong to the selected scope and
filter is invalid input.

A detail query is exact-scope: the supplied `path` must equal the issue's
immutable attachment path. An ancestor path does not implicitly grant a detail
query descendant scope; callers list with `include_descendants: true` and then
use the returned exact item path. A known same-workspace issue submitted with an
ancestor, descendant, or sibling path returns `coordination_rejected` without
revealing alternate attachment content. An issue outside the resolved workspace
uses the existing not-found/authorization failure and reveals no existence.
History continuation validates the same exact attachment before returning any
entry.

JSON list results contain cursor, bounded items, total, and next token. Each
summary contains issue ID, path, title, priority, state, revision, created and
updated role sequence, and comment count. Detail adds full detail plus bounded
history and its next revision. Summary format renders the same cursor/count/
next facts and bounded issue rows; it never silently omits truncation.

`include_descendants: false` selects exact attachment. `true` uses parsed
hierarchy ancestry and never SQL string-prefix matching. A task has no
descendants. Sibling, similarly prefixed, other-workspace, and archived-target
boundaries are explicit tests.

## P08-S14. Issue and reopen persistence/replay

### P08-S14.1. Canonical v7 projections

Canonical v7 adds focused relations equivalent to:

| Relation | Responsibility |
| --- | --- |
| `coordination_parent_reauthoring_projection` | current/last generation, session state, parent/project identities, accepted basis, interrupted stage, author action, and sequences |
| `coordination_parent_reauthoring_entities` | entities allocated by one session for authorization and replay |
| `coordination_parent_reauthoring_receipts` | immutable normalized reopen request/result receipts |
| `coordination_issue_metadata` | one issue cursor per workspace |
| `coordination_issues` | current issue attachment/content/priority/state/revision/counts and sequences |
| `coordination_issue_history` | immutable issue operation entries keyed by issue/revision |
| `coordination_issue_receipts` | immutable normalized issue request/result receipts |

Foreign keys are represented through explicit validated identity lookups and
same-workspace checks consistent with the existing ledger/projection model.
Indexes support parent/session lookup, workspace issue cursor, scope/state/
priority listing, and issue history paging. Current projections may update only
through reducer application. History and receipts use purge-guarded no-update/
no-delete triggers.

### P08-S14.2. Role events and reducers

Add closed role-event families for reauthoring opened/returned and issue
created/edited/commented/transitioned. Event payloads contain normalized commands,
server-derived identities, expected/result generations or revisions, complete
projection definitions, and result receipts. Reducers validate every pre-state,
identity, transition, cursor, revision, and relation before applying it.

Rebuild clears the new current/history/receipt projections under the existing
controlled rebuild boundary and replays role events in sequence. It does not
scan event JSON on ordinary reads. Unknown event variants, malformed content,
invalid transitions, missing entities, duplicate revisions, cursor gaps,
receipt mismatches, or cross-workspace links fail closed as corruption.

### P08-S14.3. Transaction boundary

Each reopen or issue mutation uses a named mutation procedure/classification and
one transaction containing event append, role metadata advancement, all current
and history projection changes, and receipt insertion. Interruption before
commit has no observable effect. Interruption after commit but before response
is recovered by exact receipt readback. Purge removes all new workspace rows
only under the existing explicit purge guard.

## P08-S15. Schema v7 migration and family admission

Fresh path and memory databases initialize directly as exact canonical v7.
The database family recognizes exactly:

1. canonical v7: current and opened read/write;
2. canonical v6: immediate predecessor, migrated atomically to v7;
3. canonical v5: supported legacy predecessor, migrated through the exact
   compiled v6 additions and then v7 additions within one immediate transaction;
4. absent: initialized as v7; and
5. every other state: rejected without mutation.

Migration revalidates identity, metadata, catalog, relational ledger, and
concurrent state after acquiring the write boundary. It applies only compiled
version-specific additions, validates exact v7, and writes v7 metadata last.
No user row, event, finding/evidence association, receipt, allocation record,
document, snapshot, Git evidence, runtime binding, or projection is lost or
rewritten.

The v7 additions insert one `coordination_issue_metadata` row at cursor zero for
every existing workspace. Normal workspace bootstrap creates that zero row in
the same transaction as the workspace projection. Rebuild recreates zero rows
from the rebuilt workspace projection before replaying issue events, then
requires each issue payload's expected/result cursor to advance contiguously by
one. A workspace with no issue event therefore remains at zero after fresh
initialization, v5/v6 migration, restart, or full rebuild. Purge removes its
metadata with the workspace; a later new incarnation starts again at zero and
cannot resolve receipts from the purged incarnation.

A concurrent opener that observed v5/v6 before another process committed
migration reclassifies the committed exact v7 state and succeeds without
reapplying DDL. A commit whose acknowledgement is lost reopens as exact v7.
Partial additions, altered indexes/triggers, unknown metadata, future identity,
or post-migration contract mismatch fail closed. Migration interruption,
rollback, concurrent-open, and full row-equivalence evidence is required.

## P08-S16. Dashboard, documentation, and guidance

### P08-S16.1. Dashboard

The dashboard projection adds issue summaries as a separate model from review
findings. It loads bounded current rows per project and globally, reports total
and truncation, and uses this complete ascending sort tuple:

1. state rank: `blocked` 0, `in_progress` 1, `open` 2, `resolved` 3,
   `closed` 4;
2. priority rank: `critical` 0, `high` 1, `normal` 2, `low` 3;
3. updated role-event sequence in descending order; and
4. canonical IssueId in ascending order.

It does not load full issue history into the project snapshot.

The UI provides an Issues view/filter for P/I/S/C/T selection, showing title,
state, priority, attachment, revision, comment count, and truncation. Existing
Review findings remain named and rendered independently. The dashboard remains
loopback/read-only for issue mutation unless a later explicitly reviewed
initiative adds write routes; P08 issue writes use MCP.

Reopen eligibility/generation and active reauthoring state appear with the
selected hierarchy item's lifecycle summary. Dashboard and MCP consume the same
projection and numeric hierarchy order.

### P08-S16.2. Repository and bundled guidance

`README.md`, `docs/mcp-reference.md`, `docs/storage.md`, dashboard documentation,
plugin manifest text, and bundled coordination skill are updated from source to
describe:

- the 26-tool inventory and exact new tool responsibilities;
- explicit parent reopening after completion;
- scoped additive authoring and required replacement review/publication;
- the distinction between issues and findings/tasks/documents;
- issue retry, paging, cursor, and non-blocking semantics;
- canonical v7 with atomic v5/v6 migration; and
- the coordinator pattern for a persistent one-task-brief project: reopen the
  appropriate completed P/I/S/C parent, add a complete single-task descendant
  branch, review and publish it, and retain prior brief history.

Guidance must not claim that issue text is implementation authority. A
coordinator first resolves an issue into the appropriate planning artifact or
eligible normalized one-task brief.

## P08-S17. Error and behavior matrices

### P08-S17.1. Issue mutation

| Condition | Result | Effect |
| --- | --- | --- |
| valid create on any P/I/S/C/T, active/completed/archived | created revision 1 | event/current/history/receipt/cursor |
| valid edit/comment/transition at exact revision/cursor | updated result | one revision and cursor advance |
| exact successful retry | original byte-equal result | none |
| stale issue cursor or revision with changed request | `stale_generation` expected/observed | none |
| malformed/unknown/wrong-workspace path or issue | structured input/authority/not-found failure | none |
| issue path does not equal immutable attachment | `coordination_rejected` | none |
| invalid state transition or self-transition | `coordination_rejected` | none |
| empty/oversized/control-character content | `invalid_input` | none |
| update attempts attachment/identity/state through edit | schema rejection | none |
| mutation interruption before commit | retryable backend failure | none |
| lost response after commit | exact retry returns receipt | none |
| replay cursor/revision/history/receipt mismatch | `corrupt_ledger` | startup/rebuild fails closed |

### P08-S17.2. Issue reads

| Condition | Result |
| --- | --- |
| exact scope | only directly attached issues |
| descendant scope | exact item plus parsed descendants, no siblings |
| states/priorities filters | deterministic intersection |
| limit 1/128 with more rows | exact page and continuation |
| item/history continuation with matching cursor | next non-overlapping page |
| mutation between pages | stale issue cursor |
| unknown cursor in selected result set | invalid input |
| detail with exact attachment path | bounded issue and history page |
| detail with ancestor/descendant/sibling path | `coordination_rejected`, no content |
| detail with issue in another workspace | not-found/authorization failure, no existence leak |
| task descendant query | exact task issues only |
| archived item | normal readback |
| more dashboard rows than budget | bounded prefix plus exact total/truncation |

### P08-S17.3. Reauthoring closure

| Reopened parent | New descendant work | Reviews invalidated/reseeded |
| --- | --- | --- |
| C | one or more T | that C holistic; containing I sprawl/SemVer; project generation/publication |
| S | one or more C/T branches | new C holistic; containing I sprawl/SemVer; project generation/publication |
| I | one or more S/C/T branches | new C holistic; that I sprawl/SemVer; project generation/publication |
| P | one or more I/S/C/T branches | new C holistic and new I sprawl/SemVer; project generation/publication |

Unaffected accepted tasks, cycles, and initiatives retain their current action
identity, state, Git evidence, and review evidence unless exact prompt inputs or
dependencies changed.

## P08-S18. Module and implementation outline

The implementation uses responsibility-aligned modules:

- `coordination::parent_reauthoring`: semantic session model, completion
  evaluation, normalized reopen command/result, authorization scope, and
  reconciliation definitions;
- `coordination::issues`: semantic issue model, normalization, transitions,
  commands/results, and read filters;
- `coordination::issue_status`: bounded cursor-pinned current/history reads;
- `coordination::lifecycle::reducer::parent_reauthoring`: replay application for
  session/lifecycle/action effects;
- `coordination::lifecycle::reducer::issues`: replay application for issue
  current/history/receipt effects;
- `coordination::schema` and `schema_migration`: canonical v7 and exact version
  chain;
- `coordination::lifecycle`: orchestration only, delegating model/reducer/read
  responsibilities rather than absorbing them into the existing large module;
- `coordination::mcp` and `role`: thin protocol selection, closed schemas,
  workspace resolution, and typed errors;
- dashboard projection/UI modules: bounded presentation only; and
- conformance modules: public transport/oracle behavior without completion
  inventories or source-text proxy tests.

Existing create allocation, document revision, planning review, Git evidence,
verification, publication, runtime, process, and search owners remain
authoritative. P08 calls them through their typed boundaries and does not copy
their rules.

## P08-S19. Required behavioral evidence

### P08-S19.1. Parent reopening

Named focused tests must prove:

- P/I/S/C completion predicates through actual accepted lifecycle behavior;
- each eligible kind reopens and allocates exactly its valid child/subtree;
- a cycle or sequence can reopen after its own completion while a sibling's
  later review stage remains pending;
- incomplete, task, archived, wrong-workspace, active-session, and active-
  assignment cases reject without effect;
- exact retry, changed retry, stale generation, transaction rollback, lost
  response, restart, and rebuild behavior;
- author return restores the exact interrupted stage and reservations;
- returned planning review restores the same scoped reauthoring session;
- scope cannot mutate a sibling or pre-existing descendant;
- replacement acceptance preserves unaffected accepted actions/Git spans and
  reseeds exactly the matrix in P08-S17.3;
- multiple reopen generations on the same parent retain every earlier session;
  and
- final generation/publication and remote-attestation behavior repeats against
  the replacement snapshot.

### P08-S19.2. Issues

Named focused tests must prove:

- attachment to all five hierarchy kinds across active, complete, and archived
  state;
- every valid/invalid state transition and reopening resolved/closed issues;
- normalization and exact byte bounds for title/detail/comment/reason;
- edit/comment metadata effects and immutable attachment;
- exact and changed retry, cursor/revision conflicts, interruption, rollback,
  restart, rebuild, and purge;
- exact/descendant scope, sibling/workspace isolation, filters, 0/1/128/129
  paging boundaries, stable continuation, and cursor drift;
- zero-cursor first read/create across fresh, migrated, rebuilt, purged, and
  re-created workspace incarnations;
- exact-path issue detail plus rejected ancestor, descendant, sibling, and
  other-workspace detail requests;
- migration from canonical v5 and v6 with row/event preservation;
- dashboard ordering, bounds, totals, truncation, and separation from findings;
  and
- planning review invalidation leaves issues unchanged.

### P08-S19.3. Public closure

Raw stdio and compiled discovery tests cover all three new tools, closed schemas,
annotations, help, compact/JSON output, errors, exact retry, and representative
P/I/S/C/T behavior. Existing 23 tool descriptors remain unchanged except for
intentional reauthoring/status dependencies. The lifecycle oracle gains explicit
reopen intents and no longer treats project `Complete` as permanently sealed;
`Complete` still has no automatic next action until `coordinator_reopen` succeeds.

Tests assert product behavior, persisted records, replay, protocol responses,
and dashboard views. They do not assert that a plan, scenario, test name,
coverage catalog, or completion inventory exists.

## P08-S20. Product impacts

- Public MCP: additive `coordinator_reopen`, `coordinator_issue`, and
  `issue_read`; additive reauthoring stage and reopen status; tool count 26.
- Public Rust API: breaking only through the three required new variants on the
  existing exhaustive `ToolName` enum; all other new types remain behind the
  MCP/service boundary and existing reexports remain unchanged.
- Persistence: canonical schema v7 with exact atomic v5/v6 migration.
- Dependencies/features: unchanged.
- MSRV: unchanged at the value declared by `Cargo.toml`.
- Generated artifacts: repository planning generation consumes replacement
  snapshots normally; no root-owned API artifact is edited here. The final leaf
  candidate handoff classifies the `ToolName` expansion as breaking and requires
  a separately authorized root integration cycle after leaf publication to
  promote the exact leaf pointer and refresh root-owned API audit artifacts.
- Dashboard: additive issue and reopen presentation, no alternate mutation
  authority.
- Documentation/plugin: source-aligned inventory, schema, lifecycle, and usage
  guidance updates.
- Security: owner-workspace authorization, closed schemas, bounded payloads and
  reads, no external network integration, no arbitrary executable, and no
  secrets.
- Unsafe: no Surgeist-owned `unsafe` in production, tests, fixtures, examples,
  build scripts, or generated Rust.

## P08-S21. Initiative acceptance

P08 is complete only when all of these are observable:

1. a completed P, I, S, and C can each be explicitly reopened and extended with
   its valid complete child branch through public MCP operations;
2. reopening a completed child while unrelated sibling closure remains pending
   preserves that sibling and resumes a coherent project lifecycle;
3. exact retry/replay/rebuild and failure atomicity preserve all earlier
   hierarchy, review, Git, snapshot, publication, and allocation evidence;
4. issues support create/edit/comment/transition/list/detail on every P/I/S/C/T
   kind with immutable history, revisions, cursors, bounds, and workspace/scope
   isolation;
5. issues remain distinct from findings and do not alter lifecycle eligibility;
6. exact canonical v5 and v6 databases migrate atomically to v7, while every
   unrecognized family fails closed;
7. dashboard, repository docs, plugin metadata, bundled coordination guidance,
   compiled schemas/help, and real stdio agree with source;
8. focused, full Cargo, conformance, dashboard/Node, formatting, strict Clippy,
   documentation, plugin/guidance, and repository-owned unsafe-absence gates are
   clean; and
9. every implementation cycle is independently task-clean, holistic-clean,
   published to authority `main`, and remotely read back before its successor
   begins.
