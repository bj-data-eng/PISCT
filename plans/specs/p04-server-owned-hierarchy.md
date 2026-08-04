# P04 Server-Owned Hierarchy Specification

## 1. Outcome

Make `surgeist-agent` the sole allocator of canonical project, initiative,
sequence, cycle, and task paths, then complete the deterministic black-box
conformance system needed to prove that allocation contract and the complete
agent-facing coordination lifecycle.

Agents continue to address existing entities with stable `Pxx/Ixx/Sxx/Cxx/Txx`
paths. No ordinary creation request chooses the new entity's numeric code.

This specification adapts the still-valid decisions from
`plans/P04-server-owned-hierarchy/` and `MCP-CONFORMANCE-HARNESS-PLAN.md` into
the standalone Surgeist workflow. Those earlier artifacts remain source
evidence; this file owns the desired-state contract for the resumed initiative.

## 2. Non-Goals

- Preserve no alias, dual mode, compatibility schema, or migration for the old
  ordinary creation API.
- Do not renumber an accepted or historical entity after the already-completed
  P03 correction.
- Do not make hierarchy paths globally unique across workspaces.
- Do not change Git object identity or repository topology.
- Do not add cloud storage, authentication, remote telemetry, or a general
  authorization system.
- Do not add a property-testing dependency or acquire any other external
  software without separate exact user authorization.
- Do not make variable real-agent behavior a deterministic correctness gate.
- Do not move root-owned product API artifacts or sibling internals into this
  repository.

## 3. Current Evidence

The current ordinary creation boundary accepts caller-authored path data.
Consequently it can skip a code, race another writer for a sibling, or repeat a
lost-response create as a distinct entity. The repository demonstrated the gap
when the completed coordination-core project was authored as P04 while P03 did
not exist.

Source inspection and realistic use also established these independent defects:

1. caller workspace authority can be derived from a truncated display key
   instead of canonical repository identity;
2. equal revision paths in different workspaces can collide or be ignored;
3. replay does not prove that a child's textual parent path and stored internal
   parent identity identify the same entity; and
4. atomic bootstrap import followed by lifecycle start can strand a completed
   author action while reporting a candidate as under review without creating a
   planning-review action; and
5. the normal cross-workspace conformance path rewrites repository projections
   directly, so its authority state is neither publicly constructible nor
   replayable and contradicts the harness boundary; and
6. planning promotion invalidates findings and review-evidence rows that no
   public operation can create, so their public lifecycle and replay contract is
   currently unprovable without forbidden fixture-owned database mutation.

At initiative intake, the conformance harness proved the raw stdio boundary,
transport limits, several lifecycle paths, restart behavior, and bounded
multi-process operation. Published C02 through C04 and the completed C05 source
at `af18e963b2ad7f1773251acc8978f71eb3f25d3e` subsequently supplied strict
declarative scenarios, an independent lifecycle oracle, generated coverage, and
the first complete dependency/replanning evidence set. Fresh remote readback
places that C05 source on `origin/main`, and its cycle plan has status `complete`.
The prose following the active-packet table in `plans/README.md` at that revision
still describes the preceding final-review action; the next planning transition
must reconcile that stale administrative summary without changing C05 history.

Those test layers also exposed a new harness defect. The same C05 case identity is currently
repeated across a 32-variant semantic enum, a 32-element runner inventory,
program and lifecycle matches, coverage ownership matches, and report assembly.
Generated lifecycle and dependency/replanning paths construct different receipt
types and close coverage through different authorities, while the seven
checked-in declarative scenarios and seven imperative overlays use another
registry and a handwritten dispatch match. Adding one ordinary semantic case
therefore requires coordinated edits across unrelated registries and matches,
and those parallel authorities can drift even though each local meta-test passes.

C05 is immutable historical characterization for correcting that defect. Its
reviewed 32-row matrix digest is
`d7f75dcebfd97984051006bb40ec86b6a9ec1278eb3480acd6bbc5eb436518fa`;
its exact rows are `TOP-01..10`, `NEG-01..14`, `RPL-01..03`, `RES-03`, and
`COV-01..04`; and its frozen rendered report digest is
`sha256:ded8a7e98216edb7941de6bf2000e628ad1340ea7b6b44008a83f0ff73018ba9`.
The four `COV` rows assert matrix ownership, report stability, tier policy, and
planning/publication handoff rather than product behavior. Under the current
test-evidence authority they cannot remain executable cases or earn behavioral
coverage. The correction preserves the 28 product-behavior rows and their
observable request/result/readback/cleanup evidence, retains the 32-row artifact
and old digest only as historical characterization, and replaces duplicated or
invalid harness evidence through Sections 13.9 and 13.10.

## 4. Ownership And Authority

`surgeist-agent` owns:

- hierarchy allocation and stable path parsing;
- normalized creation commands and immutable receipts;
- the append-only local Turso ledger and rebuildable projection;
- workspace, document, revision, lifecycle, and replay invariants;
- MCP request, response, help, schema, and compact-output contracts;
- Git attribution and verification state;
- the loopback dashboard and bundled plugin instructions; and
- focused Rust tests plus the production-boundary conformance harness.

Git remains authoritative for source objects, topology, repository history, and
commit identity. Turso remains authoritative for coordination documents,
immutable revisions, allocation history, lifecycle state, and current
projection. Internal UUIDs remain storage identities and are never an
agent-facing address.

The conformance harness is test-owned. It may consume production wire shapes,
but its lifecycle oracle, operation catalog, coverage model, scenarios, and
expected transitions must not import production transition logic.

## 5. Hierarchy And Allocation Model

The hierarchy is:

```text
Workspace -> Project -> Initiative -> Sequence -> Cycle -> Task
```

The target workspace owns project numbering. Each immediate parent owns the
numbering of its one valid child kind. Kind is inferred from the parent:

| Parent context | Allocated kind |
| --- | --- |
| target workspace | project |
| project | initiative |
| initiative | sequence |
| sequence | cycle |
| cycle | task |

Codes begin at one and use a two-digit minimum display. Allocation is monotonic
within its owner and consults committed history, including archived entities and
entities whose planning was later rejected. A committed code is never reused,
renumbered, or moved to another parent during one workspace incarnation.

The canonical numeric domain remains the existing unsigned 32-bit range
`1..=4_294_967_295`. Codes one through nine render as `01` through `09`; every
larger code renders as its base-10 digits with no leading zero. The kind letter
is immediately followed by that canonical representation. Parsing, strict
import, event replay, projection constraints, and ordinary allocation all use
the same range and formatting rule. A value above the maximum is invalid input.
When an owner's immutable historical maximum is `4_294_967_295`, allocation
returns `code_exhausted` without addition, wraparound, mutation, or code reuse.

A confirmed whole-workspace purge ends the incarnation. A replacement
incarnation starts its allocation histories at one. Failed or rolled-back
transactions consume no code. Numeric exhaustion is a typed atomic rejection.

## 6. Creation Domain Model

Creation crosses five explicit phases:

1. `AuthoredCreate`: optional parent path, normalized title input, expected target
   cursor, optional frozen coordinator reference, and caller request metadata.
2. `CreateRequestKey`: a private digest over canonical actor repository identity,
   the normalized parent text or project-root sentinel, normalized title, and
   expected cursor plus either the exact frozen coordinator reference or the
   parentless-bootstrap sentinel. It contains no generated UUID and identifies
   one target-partitioned exact public retry before current-state validation.
3. `NormalizedCreateIntent`: request key, inferred entity kind, canonical actor
   workspace and incarnation, target workspace and incarnation, immediate owner,
   normalized title, expected cursor, optional workspace bootstrap, and optional
   cross-workspace authorization provenance.
4. `CommittedCreateReceipt`: immutable request and intent identity, event
   identity, allocated code and path, target cursor, actor provenance, target
   provenance, authorization provenance when applicable, and the exact public
   success value.
5. `CoordinatorCreateResult`: the distinct stable public success value returned
   for both first execution and exact retry.

The request key, normalized intent, workspace bootstrap, authorization
provenance, receipt, actor identity, target identity, and owner identity are
private semantic types. `CoordinatorCreateResult` is a public wire type and is
never used as the persisted receipt or authorization model. Construction
validates parent kind, workspace ownership, incarnation, cursor, title, and any
frozen authorization before mutation.

After canonical actor resolution, receipt lookup uses actor workspace, actor
incarnation, and `CreateRequestKey` before current authorization-state or
stale-cursor rejection. Because every child key commits the frozen path,
generation, and context digest, identical parent text, title, and cursor under
different target assignments cannot collide. An exact retry therefore recovers
a lost response after later target events or assignment completion. A changed
public field produces a different request key and follows ordinary
authorization, cursor, and conflict validation. A receipt never crosses an
actor or target incarnation.

## 7. Public MCP Contract

Expose exactly one ordinary creation operation:

```text
coordinator_create(
    parent?,
    title,
    expected_workspace_cursor,
    authorization?
)
```

`parent` is absent only for project creation. The operation returns the inferred
kind, allocated canonical path, resulting target-workspace cursor, and non-UUID
actor/target workspace provenance consistent with existing read conventions.

The closed input type is:

```text
CoordinatorCreateRequest {
    parent: optional canonical P/I/S/C/T string,
    title: normalized nonempty UTF-8 string,
    expected_workspace_cursor: unsigned 64-bit integer,
    authorization: optional CoordinatorCreateReference
}

CoordinatorCreateReference {
    path: canonical existing P/I/S/C/T string,
    generation: unsigned 64-bit integer,
    context_digest: canonical sha256 digest string
}

CoordinatorStartRequest {
    path: canonical project string,
    execution_workspace: optional WorkspaceProvenanceKey string
}
```

All three objects reject unknown fields. Create optional fields are omitted or
JSON `null` only according to the parentless/child rules below; no default
supplies a cursor or authorization. An omitted or JSON `null` start
`execution_workspace` selects the owning caller workspace. A supplied JSON value
must be a string at the protocol boundary; a string with a noncanonical
provenance value is the domain-level `invalid_input` case below. A canonical
value selects one active execution workspace after caller ownership of the
project is established; it never establishes caller authority and never accepts
a display label, internal UUID, or canonical repository path. The exact
successful create result and advertised output schema are:

```text
CoordinatorCreateResult {
    kind: "project" | "initiative" | "sequence" | "cycle" | "task",
    path: canonical allocated P/I/S/C/T string,
    workspace_cursor: unsigned 64-bit integer,
    actor_workspace: WorkspaceProvenanceKey string,
    target_workspace: WorkspaceProvenanceKey string
}
```

Every public workspace-cursor field uses one inlined integer schema with
`minimum: 0` and `maximum: 9223372036854775807`, including create/import
requests and results, creation context, status, purge confirmation, help, and
structured-error generations. A JSON integer outside that schema is a protocol
error before domain handling.

All five success fields are required. Same-workspace creation returns equal
actor and target values; cross-workspace creation returns the two distinct
resolved values. The result contains no title echo, parent echo, internal UUID,
incarnation, receipt ID, assignment ID, retry flag, authorization value, free-
form detail, or optional field. Exact retry returns the byte-equivalent semantic
object originally stored with the receipt.

`WorkspaceProvenanceKey` has the exact form
`repo-sha256:<64-lowercase-hex-digits>`. It is the full SHA-256 digest of the
canonical UTF-8 Git common-directory identity and is stable across linked
worktrees of that repository. The store uniquely binds each full key to the
canonical identity and verifies that binding on resolution and replay. A
same-key/different-identity observation is `corrupt_ledger`, so two distinct
repositories cannot coexist under one provenance key in valid state.

The former `<title>-<12-hex>` value is retained only as
`WorkspaceDisplayLabel` for human-facing compact text and dashboard labels. It
is never authority, provenance, a database key, an API selector, or a URL
selector. JSON reads, structured errors, dashboard selectors, creation results,
receipts, and authorization bindings use the full `WorkspaceProvenanceKey`.
Workspace incarnation remains a separate private identity and is never encoded
in the public provenance key.

Parentless project creation requires `authorization` to be absent. Every child
creation requires the exact frozen reference already returned in the current
coordinator prompt:

```text
authorization = {
    path,
    generation,
    context_digest
}
```

This object is a lifecycle assignment reference, not a target workspace token.
It contains no assignment UUID, workspace identity, entity UUID, or caller-
chosen new path. Its path names the existing authorized scope and must be the
submitted parent or its ancestor. The generation and context digest partition
the request to one frozen assignment. The server still resolves and validates
all actor, target, incarnation, snapshot, parent, and internal identities.
Unknown fields are rejected.

`coordinator_prompt` returns this exact JSON model:

```text
CoordinatorPromptResult {
    prompt: PromptEnvelope,
    creation_context: CoordinatorCreationContext | null
}

CoordinatorCreationContext {
    authorization: CoordinatorCreateReference,
    target_workspace: WorkspaceProvenanceKey,
    expected_workspace_cursor: unsigned 64-bit integer
}
```

Both top-level fields are required. `prompt` is the byte-stable frozen assignment
envelope. `creation_context` is an object only when the still-current assignment
has role `coordinator`, action `author`, lifecycle stage `authored_planning`,
state `checked_out`, and no invalidation, and its target workspace/incarnation
remains current. It is JSON null for every other coordinator action. An eligible
action whose target cannot be resolved fails the prompt read instead of
returning an unusable partial context.

The authorization object is copied exactly from the frozen assignment path,
generation, and context digest. Its bytes do not change during refresh. The
target key and allocation cursor are read live from the target runtime and
cursor row in the same read transaction that validates the assignment; neither
becomes part of the frozen context digest. Compact prompt output renders all
three creation-context values as exact machine-copyable lines, and JSON output
uses the schema above.

After `stale_generation`, the coordinator calls `coordinator_prompt` again for
the same assignment path. If the assignment is still eligible, the result
retains the exact authorization and returns the latest target cursor; the
coordinator retries its intended parent/title with that cursor. If the
assignment is no longer current, prompt validation fails and the coordinator
uses `coordinator_status` or `coordinator_next` to obtain a new assignment.
`coordinator_prompt` help, schema, compact output, skills, profiles, and
conformance scenarios describe this as the sole cursor refresh path.

For parentless project creation, `coordinator_status` without a path remains a
non-creating read. Its existing `workspace.cursor` is the current project-
creation cursor when an active caller mapping exists and is null when none
exists; null maps only to the documented bootstrap cursor zero. After a
parentless `stale_generation` or `stale_workspace`, the coordinator re-reads
that status before retrying. No caller guesses a nonzero cursor.

`coordinator_create` advertises fully inlined closed input and output schemas and
the exact annotations `readOnlyHint: false`, `destructiveHint: false`,
`idempotentHint: true`, and `openWorldHint: false`. Its compact and JSON help use
the same request/result names and state that it creates one atomic server-owned
path. Expected domain failures use the structured error contract below;
malformed MCP envelopes remain protocol errors.

Wrong JSON types, unknown fields, or integers outside the advertised wire type
are protocol errors. A structurally decoded request is `invalid_input` when a
child omits or explicitly nulls `authorization`, a parentless create supplies
one, or a reference field is noncanonical or otherwise semantically malformed.
`authorization_denied` applies only after a complete canonical reference has
parsed and lookup or current-state validation yields zero, multiple, wrong-
scope, wrong-workspace, stale, invalidated, or otherwise unauthorized
candidates.

Creation, start, and checkout-authority failures use the existing structured-
error channel, never an MCP protocol error or a partial success. The stable
public failure object contains
`code`, human-readable `message`, `retryable`, optional `path`, optional
`expected_generation` and `observed_generation`, and optional non-UUID
`actor_workspace` and `target_workspace` provenance. Both provenance fields use
`WorkspaceProvenanceKey`. For create, `path` is the submitted parent when one
parsed successfully; generation fields are present only when both target-
workspace cursor values are known. For start and checkout resolution, `path` is
the submitted project or action path once parsed and both generation fields are
always absent. A resolved selected execution workspace is the actor and the
resolved project owner is the target. A non-owner start reports its resolved
caller as actor because no target owner was selected. Actor and target
provenance are otherwise present only after their canonical resolution and
never expose an internal entity, repository, or incarnation UUID.

`retryable: true` means the coordinator can safely reacquire current state and
retry; it does not promise that an unchanged stale request will succeed. An
exact retry that finds a committed receipt returns the original successful
`CoordinatorCreateResult`, including its original cursor and provenance, rather
than a failure. Stable codes and retryability are:

- `invalid_input`, false: malformed title/path, an invalid parent/child kind, an
  absent, inapplicable, or semantically malformed frozen reference, or a
  noncanonical execution-workspace string;
- `workspace_unavailable`, true: trusted request metadata omits the turn
  workspace object or contains no active workspace;
- `workspace_ambiguous`, true: trusted request metadata names more than one
  active workspace and therefore cannot select one caller;
- `workspace_untrusted`, false: trusted request metadata contains an invalid
  path/details shape, or the selected path cannot establish one canonical,
  UTF-8, non-bare Git worktree with a symbolic commit-bearing HEAD and valid
  derived workspace title;
- `coordination_rejected`, false: unknown or archived parent, a different
  execution workspace selected after project start, or a missing/rejected
  accepted policy or structurally invalid execution Git/worktree basis;
- `authorization_denied`, false: a complete canonical reference resolves to
  wrong-workspace, ambiguous, stale, or otherwise invalid authorization state;
  a start caller does not own the submitted project; or a path call has more
  than one foreign project binding for its actor repository and project path;
- `stale_generation`, true: no receipt exists and the expected target cursor
  differs from the observed cursor;
- `stale_workspace`, true: trusted caller or target metadata names a prior
  workspace incarnation, or a canonical execution-workspace key has no active
  runtime mapping or resolves to a workspace ID/incarnation different from its
  frozen project binding, and current workspace state must be resolved again;
- `code_exhausted`, false: the immediate owner's numeric code space is full;
- `cursor_exhausted`, false: the target workspace allocation cursor is
  `9_223_372_036_854_775_807` and cannot advance without wraparound;
- `backend_error`, true: local Turso or transient Git inspection failed and the
  exact intent may be retried because receipt lookup precedes mutation; and
- `corrupt_ledger`, false: projection or replay invariants failed and serving
  must stop.

For `code_exhausted`, a child allocation reports its submitted parent in
`path`; a parentless project allocation omits `path` because its owner is the
workspace rather than a hierarchy entity. Both forms include equal expected and
observed target generations plus resolved actor and target workspace
provenance.

`message` text is diagnostic and is not a machine-stable discriminator.
Projection/replay corruption discovered before MCP serving exits the process
nonzero with the `corrupt_ledger` code in its structured startup diagnostic and
opens no stdio service, dashboard listener, or runtime record.

The public cutover is complete only when:

- `coordinator_start(path)` requires an existing project, accepts no title, and
  only starts or resumes lifecycle; its optional `execution_workspace` selects
  the active repository in which that project's work executes;
- `coordinator_edit` contains only typed document-section and dependency edits;
- `CoordinatorEditRequest.create`, `CreateEntityInput`,
  `CoordinatorStartRequest.title`, `ensure_project`, and all associated branches,
  schemas, examples, help, and tests are removed;
- no ordinary request accepts a new entity path or numeric code;
- inventory, annotations, compact help, JSON help, schemas, errors, and examples
  describe the same no-alias contract; and
- guarded atomic `admin_import` remains the sole explicit-path creation surface.

The final tool inventory is exactly these 23 names:

```text
admin_correct
admin_import
admin_purge
commit_validate
coordinator_create
coordinator_edit
coordinator_generate
coordinator_next
coordinator_prompt
coordinator_publish
coordinator_start
coordinator_status
coordinator_submit
coordinator_verify
dashboard_open
document_read
document_search
git_evidence
reviewer_prompt
reviewer_verify
tool_help
worker_prompt
worker_verify
```

The compiled registry, router, `tools/list`, compact/JSON help, documentation,
role tests, operation catalog, and conformance inventory all expose that exact
set. No other tool alias remains. The resource inventory is unchanged and
contains exactly one resource, `ui://surgeist/dashboard-launcher.html`, with MIME
type `text/html;profile=mcp-app`; there are no resource templates. Unknown
resource URIs retain the standard resource-not-found response.

## 8. Workspace And Target Resolution

Caller workspace authority is resolved from canonical Git repository and
worktree identity supplied by trusted request metadata. A basename, display
label, truncated digest, process directory, project code, or caller-authored
workspace token cannot establish authority.

Caller resolution is a read-only precondition and completes before receipt
lookup, authorization lookup, allocation, bootstrap, or any durable write.
Missing turn metadata and a missing or empty `workspaces` object return
`workspace_unavailable`. More than one workspace entry returns
`workspace_ambiguous`; the server never chooses by order or repository
similarity. Both are retryable because the coordinator may invoke the same
intent again from one correctly bound Codex workspace.

Malformed workspace details, an empty, relative, over-limit, control-bearing, or
noncanonical path, non-UTF-8 canonical identity, a non-Git or bare repository,
detached or missing HEAD, an untrusted Git open, an unsupported Git/model value,
or inability to derive a valid workspace title returns
`workspace_untrusted`, not `invalid_input` or `authorization_denied`. It is not
retryable because the selected caller basis itself is invalid. A task-join,
filesystem canonicalization, or status-inspection failure that does not prove
the basis invalid returns `backend_error` and is retryable.

All caller-resolution failures have no state effect. They contain `path` only
when the submitted parent parsed successfully, omit generation fields, and omit
both actor and target workspace provenance because canonical caller resolution
did not complete. Their messages may identify the internal resolution class but
are not machine-stable. Focused tests exhaustively map every
`CallerWorkspaceError` and applicable `GitAdapterError` variant to one public
class. Production-boundary scenarios exercise every public class and each
practically constructible metadata/repository condition.

A parentless create targets the canonical caller repository. If that repository
already has one active runtime mapping, the operation uses its workspace and
incarnation and allocates the next project. If it has no active mapping, the
expected cursor must be zero and the create carries a private
`WorkspaceBootstrap` containing server-generated workspace and incarnation
identities plus the workspace title, `WorkspaceProvenanceKey`,
`WorkspaceDisplayLabel`, and canonical repository derived from trusted caller
metadata. One `EntityCreated` event atomically projects both that workspace and
P01, and the resulting workspace cursor is one. The public `title` names P01; it
never controls workspace identity or title.

An active mapping is never silently replaced. Conflicting or stale runtime
identity returns `stale_workspace`. Only confirmed whole-workspace purge removes
the active incarnation; the next parentless create then creates a new
server-generated incarnation at cursor zero and allocates P01 again. Concurrent
identical bootstrap requests converge on one receipt. Concurrent different
titles at cursor zero serialize: one creates P01 and every loser receives
`stale_generation`.

`coordinator_start` first resolves the caller's own active workspace and requires
the submitted project to belong to that workspace; cross-workspace execution
mapping is not a substitute for owner authority. When `execution_workspace` is
omitted, the caller workspace is selected. When it is present, the server
resolves that exact active `WorkspaceProvenanceKey` to its canonical repository.
The first start appends one role event containing the selected execution
workspace ID, incarnation, provenance, canonical repository, stable repository
identity, lifecycle stage, and seeded actions. Those private execution identities
are one frozen value; provenance alone never denotes the selected incarnation.
Applying that event atomically replaces the project's creation-time repository
link and starts lifecycle. Start resolution branches after path parsing and
owner validation. When no lifecycle exists, the selected canonical provenance
must resolve one active execution runtime or returns `stale_workspace`. When a
lifecycle already exists, the server first compares the selected canonical key
with the frozen execution provenance before looking up the selected runtime. A
different key is always `coordination_rejected`, whether active, inactive, or
unknown. Only the same frozen key proceeds to active identity lookup: an exact
workspace-ID/incarnation match is idempotent, while absence or replacement is
`stale_workspace`. Neither failure changes the existing binding, lifecycle, or
allocation cursor. Start cannot allocate or rename hierarchy. It does not load
an accepted check policy, register a Git worktree, inspect the selected execution
worktree, or freeze a Git or prompt basis. Its
`OperationResult.context_digest` is absent; its cursor is the unchanged target
allocation cursor.

After this owner-facing start, path-based calls from an execution repository
resolve in this exact order:

1. query non-owner project bindings for the caller's canonical repository,
   derived provenance, and submitted project path before requiring an active
   caller runtime;
2. compare every candidate's frozen execution workspace ID and incarnation with
   the caller's current active runtime;
3. return `stale_workspace` before local fallback or policy/Git work when a
   candidate has no active execution runtime or any frozen identity differs;
4. select the one exact foreign owning workspace when exactly one current
   candidate remains, even when the caller workspace contains the same textual
   project path;
5. fall back to the caller's own active project only when no foreign binding
   exists; and
6. reject two or more exact foreign matches as `authorization_denied`, not
   `corrupt_ledger`, without selecting the owner fallback or changing any state.

For one stale foreign candidate, the failure includes the path, current or
derived actor provenance, and target owner provenance. For more than one stale
candidate, target provenance is absent because no target is selected. Both
generation fields are absent. Purging or replacing the execution workspace does
not edit the target ledger; it makes the frozen binding stale and cannot confer
authority on the replacement incarnation.

The project owner always resolves its own project through the owner-only start
path even when the execution repository differs. On the first eligible
`coordinator_next` from the selected execution repository, the server loads the
accepted check policy from that caller worktree and HEAD, validates and
registers that exact worktree against the target project, checks out the Git
assignment, and freezes its policy, repository, worktree, branch, base commit,
and write roots. That checkout records the selected execution workspace as actor
and the project workspace as target. Policy or Git-basis failure leaves the
action pending and creates no assignment, registration, or frozen context. A
missing, rejected, or structurally invalid accepted policy or worktree returns
`coordination_rejected`, not retryable, with the submitted path and resolved
actor/target provenance. A transient policy or Git inspection failure returns
`backend_error`, retryable, with the same resolved provenance.

Every child creation resolves one private `CoordinatorCreateAuthorization` from
the supplied frozen reference and assignment store. A candidate authorization
must:

- have role `coordinator`, action `author`, lifecycle stage
  `authored_planning`, state `checked_out`, and no invalidation;
- bind the caller's exact canonical repository and worktree basis;
- bind the current actor workspace and incarnation;
- bind one current target workspace and incarnation plus its project and
  authorized-scope internal entity identities;
- have an authorized scope that is the submitted parent or its ancestor;
- retain the exact assignment ID, generation, context digest, planning snapshot
  ID and digest, and repository-basis digest; and
- observe the same target cursor supplied by the request.

The frozen context digest is recomputed from canonical bytes that include the
actor and target workspace/incarnation identities, target project and authorized
scope entity identities, assignment path and generation, planning snapshot
basis, and repository basis. A stored digest mismatch or cryptographic key
collision is `corrupt_ledger`, never an alternate target match.

Lookup begins with actor identity plus the supplied path, generation, and context
digest, then resolves the frozen internal target identities; it never searches
by non-global parent text alone. Exactly one candidate must survive all checks.
Zero, multiple, completed, blocked, returned, accepted, stale, invalidated, or
snapshot-divergent candidates return `authorization_denied`.

Same-workspace work records equal actor and target identities. Cross-workspace
work records distinct identities from the selected frozen assignment. Two
assignments may authorize the same textual parent, title, and cursor in different
target workspaces because their generation/context partitions and target
incarnations produce distinct request and receipt keys.

The normalized intent, creation event, and receipt persist the complete private
authorization provenance: supplied reference, assignment ID, generation,
context digest, actor and target workspace/incarnation identities, target project
and scope entity identities, exact parent entity identity and text, planning
snapshot ID and digest, and repository-basis digest. Replay validates every
linkage. Receipt lookup by the same supplied reference precedes current
assignment-state validation, so an exact lost-response retry returns its
original success after that assignment advances; a new intent must satisfy a
current authorization.

Compact workspace labels remain display-only values. Full
`WorkspaceProvenanceKey` values are the public selectors and provenance keys.
Events and receipts preserve those keys plus distinct private typed actor,
target, and incarnation identities without exposing internal UUIDs.

## 9. Atomic Storage Contract

One local Turso immediate transaction performs:

1. canonical actor runtime resolution or parentless workspace-bootstrap
   preparation;
2. exact-retry receipt lookup by actor incarnation and request key;
3. target, authorization, incarnation, parent, and cursor validation;
4. owner-scoped next-code allocation from immutable history;
5. checked path construction;
6. entity and initial document creation;
7. one append-only `EntityCreated` event insertion, including optional workspace
   bootstrap and authorization provenance;
8. projection application;
9. immutable receipt insertion; and
10. target cursor advancement.

The transaction commits one complete replayable effect or no effect. Every
known constraint, backend, projection, receipt, or pre-commit failure leaves no
workspace, entity, document, event, receipt, cursor movement, or consumed code.
If commit acknowledgement is uncertain, an exact retry determines the outcome
only through the receipt and can observe at most one complete effect.

Creation receipts are unique by actor workspace, actor incarnation, and
target-partitioned request key, and bind exactly one normalized target intent,
event, and path. The receipt separately stores target workspace/incarnation and
resolved assignment identity; readback verifies they match the key's frozen
reference before returning success. Distinct concurrent intents serialize under
target cursor guards. Concurrent exact retries converge on one receipt and one
semantic effect. A receipt with an actor- or target-incarnation mismatch is
ineligible and cannot block or satisfy work in a replacement incarnation.

### 9.1 Workspace Allocation Cursor

The public wire field remains `workspace_cursor`, but its one semantic type is
`WorkspaceAllocationCursor`. It is an unsigned 64-bit allocation generation for
one active workspace incarnation. It is not a count, maximum, or sum of
`coordination_events`, `coordination_role_events`, Git journal events,
projection sequences, document generations, assignment generations, or
verification runs.

A missing workspace has no persisted cursor. Parentless status represents that
state as JSON null, and only the documented bootstrap path interprets it as the
virtual expected value zero. A bootstrapping `EntityCreated` or
`BootstrapImported` transaction creates the workspace, incarnation, and cursor
row directly at one. An active workspace always has exactly one cursor row for
its current incarnation.

Exactly these committed event classes advance the cursor once:

| Cursor-bearing event | Advance |
| --- | --- |
| `EntityCreated`, including atomic workspace-plus-P01 bootstrap | current plus one |
| `BootstrapImported`, regardless of packet document count | current plus one |

No other event class advances it. Document edits, revision or snapshot
publication, findings, assignment checkout or submission, planning review,
lifecycle transitions, dependency edits, verification evidence, Git
observation, generation, publication, correction, reads, exact-retry receipt
readback, and projection rebuild leave it unchanged. Whole-workspace purge
validates the supplied current cursor, terminates the incarnation, and removes
its cursor row; it has no resulting active cursor. A replacement incarnation
again has virtual zero before its first atomic create or import.

The cursor domain is exactly `0..=9_223_372_036_854_775_807`. Public Rust types
remain unsigned, and every advertised input/output JSON schema declares that
exact maximum. Turso stores the value as one nonnegative `INTEGER`. The private
`WorkspaceAllocationCursor` conversion rejects negative SQL values and public
values above the maximum, then performs checked addition. An attempted advance
from the maximum returns `cursor_exhausted` with equal expected and observed
generations, resolved provenance when available, no receipt, and no state
change.

Receipt lookup occurs first. For a new intent, one immediate transaction reads
the target cursor row, compares the exact expected integer,
allocates from immutable history, appends the one cursor-bearing event with the
checked next value, applies its projection, updates the cursor row, inserts the
receipt containing that same value, and reads the result back before commit.
The event, cursor row, receipt, and public result must contain one identical
value. A mismatch is `corrupt_ledger`.

Replay merges no independent sequence counters. For each workspace incarnation
it filters only the two cursor-bearing event kinds in global event order,
requires their embedded cursor values to be exactly the contiguous sequence
`1..=last`, rebuilds allocation history and the active cursor row from those
events, and requires the projected row and every eligible receipt to equal the
applicable event. A missing, duplicate, skipped, regressed, malformed, or
post-maximum value is corruption. An import may create many allocation-history
rows but contributes one cursor value.

Turso's immediate transaction supplies the serialization point for two, three,
or seventeen writers. Identical receipt keys converge on the original result.
Distinct intents presented with one expected cursor have at most one success;
every loser observes `stale_generation`, re-reads the live cursor through the
role-appropriate read, and submits a new intent.

### 9.2 Strict Import Transaction

`admin_import` remains the sole explicit-path surface and never calls the
ordinary allocator. Its closed request and success models are:

```text
AdminImportRequest {
    project_folder: normalized repository-relative Pxx project folder,
    expected_workspace_cursor: unsigned 64-bit integer
}

ImportResult {
    workspace: WorkspaceProvenanceKey,
    project_path: canonical Pxx string,
    packet_digest: canonical sha256 digest string,
    workspace_cursor: unsigned 64-bit integer,
    document_count: unsigned 32-bit integer,
    retired_allocation_count: unsigned 32-bit integer
}
```

The request denies unknown fields and `admin_import` advertises
`idempotentHint: true`. Before opening a transaction, the server resolves the
canonical caller, reads the bounded project folder without following links, and
normalizes the complete packet. This read-only phase cannot register a
workspace or mutate coordination state.

The request cursor comes from `coordinator_status.workspace.cursor` under the
same parentless rules as project creation. A null cursor means only bootstrap
zero. After `stale_generation` or `stale_workspace`, the coordinator re-reads
status before retrying.

The final generated-plan manifest's `schema_version` is exactly
`surgeist-agent:coordination:generated-plans-manifest:v2`. In addition to its
document, revision, section, renderer, path, and digest evidence, the closed
manifest contains a required sorted `retired_allocations` array. Each entry is
the closed object:

```text
RetiredAllocation {
    path: canonical P/I/S/C/T string,
    disposition: "archived" | "planning_rejected"
}
```

The array is present even when empty. Packet documents prove active allocations;
retired entries prove used codes for entities that no longer have an active
document. An entry cannot duplicate a packet document, another retired entry, or
an existing active entity, and every ancestor must be represented by a packet
document, retired entry, or existing immutable allocation history.

For the workspace owner and every hierarchy parent represented by the union of
existing immutable history, packet documents, and retired entries, allocated
child codes must equal the complete prefix `1..=maximum`. A predecessor may
therefore be proved only by an entity in this packet, a typed retired entry in
this packet, or already-committed immutable history in the same workspace and
incarnation. The importer never synthesizes, reserves, or assumes a missing
code. A fresh packet containing only P04 is invalid unless P01 through P03 are
represented as packet projects or retired allocations. The same rule applies
independently beneath every immediate parent.

After packet normalization, one immediate Turso transaction:

1. looks up an immutable import receipt by
   `WorkspaceProvenanceKey`, canonical repository identity, packet digest, and
   expected cursor;
2. resolves the active workspace/incarnation or prepares a private bootstrap;
3. validates the expected cursor, path collisions, ancestors, complete
   allocation prefixes, generated-manifest evidence, documents, sections, V01
   revisions, and snapshot;
4. creates the workspace and incarnation inside the transaction only when no
   active mapping exists and the expected cursor is zero;
5. appends one replayable `BootstrapImported` event containing the optional
   workspace bootstrap, packet hierarchy, retired allocation history, revisions,
   and snapshot;
6. projects the complete imported state;
7. inserts the immutable import receipt and exact `ImportResult`; and
8. advances the workspace cursor once.

An import into a missing workspace therefore returns cursor one. An import into
an active workspace requires its exact current cursor and returns that cursor
plus one. It may add one non-colliding project packet and its history; it never
edits, replaces, merges, re-parents, or republishes an existing entity,
document, revision, snapshot, or allocation record.

Exact retry lookup precedes active-state and cursor rejection. A retry with the
same repository, packet digest, and expected cursor returns the original
`ImportResult`, including after later workspace events. A receipt is eligible
only while its recorded workspace/incarnation is the active mapping; purge makes
old receipts ineligible. A changed packet is a new intent. Concurrent identical
imports converge on one event and result. Concurrent different cursor-zero
imports serialize: one succeeds and every loser receives `stale_generation`.

Every parse, packet, continuity, collision, cursor, projection, or pre-commit
backend failure leaves no workspace, incarnation, allocation history, entity,
document, revision, snapshot, event, receipt, or cursor movement. Unproven gaps,
malformed history, and packet-internal collisions are `invalid_input` and not
retryable. Collisions with committed state are `coordination_rejected` and not
retryable. Cursor mismatch is `stale_generation` and retryable. Backend failure
is `backend_error` and retryable; an uncertain commit acknowledgement is resolved
only through exact receipt lookup.

### 9.3 Incompatible Schema Cutover

This initiative replaces schema identity
`surgeist-agent:coordination:v4` with
`surgeist-agent:coordination:v5`. Only a completely absent configured database
family is initialized directly as v5. A family is completely absent only when
the configured primary path and its exact same-directory
`<database-filename>-wal` and `<database-filename>-shm` paths all do not exist.
An existing zero-byte primary, a valid local database header with no user
schema, or a sidecar-only family is not empty and is never initializable.

Before opening a write-capable Turso connection, startup classifies the family
in this fixed precedence:

1. `family_absent`: none of the three paths exists;
2. `family_unavailable`: path metadata or bytes cannot be inspected;
3. `family_unsafe`: any present path is a symlink or is not a regular file;
4. `orphan_sidecar`: the primary is absent and either sidecar exists;
5. `zero_length`: the primary has zero bytes;
6. `malformed`: the family cannot be parsed read-only as one local Turso store;
7. `empty_schema`: the store has no user schema;
8. `missing_identity`: user schema exists without a schema-identity value;
9. `identity_mismatch`: the identity is not exactly
   `surgeist-agent:coordination:v5`;
10. `structure_mismatch`: the v5 identity exists but the exact required v5
    schema does not; or
11. `exact_v5`: identity and complete structure match.

The complete v5 structural authority is the DDL-only compiled `SCHEMA_V5`
constant and its adjacent typed `SchemaContract` in
`src/coordination/schema.rs`. Fresh initialization executes that DDL and inserts
the two derived metadata rows in the same immediate transaction. Its
unchanged object basis is the exact non-`sqlite_%` catalog produced by
`f63c8810082f34f41566e780d6f7c89bbb2cfcd1:src/coordination/schema.rs`.
Every baseline table, explicit index, trigger, column declaration, check,
unique constraint, primary key, and default remains byte-equivalent in
the catalog SQL returned by Turso except for the following closed replacements
and additions:

| Object | Exact v5 structural change |
| --- | --- |
| `coordination_schema_metadata` | table shape stays `key TEXT PRIMARY KEY, value TEXT NOT NULL`; its complete row set is exactly `schema_identity = surgeist-agent:coordination:v5` and `schema_contract_digest = sha256:<64-lowercase-hex>` |
| `coordination_workspace_runtime` | exact columns are `workspace_id TEXT PRIMARY KEY`, `provenance_key TEXT NOT NULL UNIQUE`, `incarnation TEXT NOT NULL`, `canonical_repository TEXT NOT NULL UNIQUE`, and `display_label TEXT NOT NULL`; provenance has length 76, prefix `repo-sha256:`, and a 64-character lowercase hexadecimal suffix; repository and display label are nonempty |
| `coordination_workspace_cursor` | new table with `workspace_id TEXT PRIMARY KEY`, `incarnation TEXT NOT NULL`, `cursor INTEGER NOT NULL`, and `last_event_id TEXT NOT NULL UNIQUE`; require `cursor BETWEEN 0 AND 9223372036854775807` |
| `coordination_allocation_history` | new append-only table with `workspace_id TEXT NOT NULL`, `incarnation TEXT NOT NULL`, `owner_key TEXT NOT NULL`, nullable `owner_entity_id TEXT`, `entity_id TEXT NOT NULL`, closed `kind`, `numeric_code INTEGER NOT NULL`, `canonical_path TEXT NOT NULL`, closed `disposition`, `event_id TEXT NOT NULL`, and `cursor INTEGER NOT NULL`; primary key is `(workspace_id, incarnation, canonical_path)`; unique keys are `(workspace_id, incarnation, entity_id)` and `(workspace_id, incarnation, owner_key, kind, numeric_code)` |
| `coordination_create_receipts` | exact columns are `actor_workspace_id TEXT NOT NULL`, `actor_incarnation TEXT NOT NULL`, `request_key TEXT NOT NULL`, `target_workspace_id TEXT NOT NULL`, `target_incarnation TEXT NOT NULL`, `intent_digest TEXT NOT NULL`, `intent_json TEXT NOT NULL`, `event_id TEXT NOT NULL UNIQUE`, `kind TEXT NOT NULL`, `canonical_path TEXT NOT NULL`, `result_cursor INTEGER NOT NULL`, `result_json TEXT NOT NULL`, and nullable `authorization_json TEXT`; primary key is `(actor_workspace_id, actor_incarnation, request_key)` |
| `coordination_import_receipts` | exact columns are `provenance_key TEXT NOT NULL`, `request_key TEXT NOT NULL`, `canonical_repository TEXT NOT NULL`, `workspace_id TEXT NOT NULL`, `incarnation TEXT NOT NULL`, `packet_digest TEXT NOT NULL`, `expected_cursor INTEGER NOT NULL`, `event_id TEXT NOT NULL UNIQUE`, `result_cursor INTEGER NOT NULL`, and `result_json TEXT NOT NULL`; primary key is `(provenance_key, request_key)` |
| `coordination_entity_projection` | add `owner_key TEXT NOT NULL`; replace the nullable-parent numeric unique constraint with `UNIQUE(workspace_id, owner_key, kind, numeric_code)`; project rows require `owner_key = 'workspace'` and null parent, while child rows require `owner_key` equal to their nonnull immediate-parent entity ID |
| `coordination_project_repository_projection` | exact columns are `project_entity_id TEXT PRIMARY KEY`, `repository_id TEXT NOT NULL`, `execution_workspace_id TEXT NOT NULL`, `execution_incarnation TEXT NOT NULL`, and `execution_provenance_key TEXT NOT NULL`; provenance has the exact `WorkspaceProvenanceKey` shape; creation/import store the owner identity and `ProjectStarted` atomically replaces all four execution-binding values together |
| `coordination_events` | remove `workspace_created` and `project_registered` from the closed kind set; add `incarnation TEXT NOT NULL` and nullable `allocation_cursor INTEGER`; only `entity_created` and `bootstrap_imported` require a nonnegative in-domain cursor, every other kind requires null, and `(workspace_id, incarnation, allocation_cursor)` is unique |
| `coordination_document_revisions` | replace globally unique `revision_path` with `UNIQUE(workspace_id, revision_path)`; replace revision numbering uniqueness with `UNIQUE(workspace_id, document_id, revision_number)` |
| `coordination_bootstrap_packets` | replace global packet-digest primary key with `PRIMARY KEY(workspace_id, packet_digest)` |
| `coordination_projection_metadata` | retain its core-ledger replay counters but require schema identity exactly `surgeist-agent:coordination:v5`; those counters are never the public workspace cursor |

`owner_key` is the literal `workspace` only for project allocation and the
immediate parent entity UUID for every child. Its table check requires
`owner_entity_id IS NULL` exactly for a project and otherwise requires
`owner_entity_id = owner_key`. `kind` is exactly `project`, `initiative`,
`sequence`, `cycle`, or `task`. `disposition` is exactly `active`, `archived`,
or `planning_rejected`. Numeric codes use the Section 5 domain. Every cursor
column uses `INTEGER` with the same inclusive
`0..=9_223_372_036_854_775_807` check.

The explicit v5 index set is the unchanged baseline index set plus
`coordination_allocation_next` on
`(workspace_id, incarnation, owner_key, kind, numeric_code DESC)`. Unique
constraints above provide the receipt, path, entity, provenance, and cursor
indexes; no duplicate convenience index is added. The explicit trigger set is
the unchanged baseline trigger set, adjusted only for the replaced table SQL,
plus `coordination_allocation_history_no_update`,
`coordination_allocation_history_no_delete`,
`coordination_create_receipts_no_update`,
`coordination_create_receipts_no_delete`,
`coordination_import_receipts_no_update`, and
`coordination_import_receipts_no_delete`. Their delete guards use the existing
`coordination_purge_guard` rule. No other trigger is added. The existing
`coordination_entity_parent_kind` trigger is replaced in place so it validates
same-workspace immediate-parent kind and the exact
`owner_key`/`owner_entity_id` relationship. Like the baseline, v5 declares no
SQL foreign keys; typed transaction checks, triggers, and mandatory replay own
referential validation.

The v5 source defines a closed sorted `SchemaObject` record containing object
type, name, owning table, and exact catalog SQL. Startup executes `SCHEMA_V5` in an
isolated in-memory Turso database, reads every catalog object whose name does
not begin `sqlite_`, maps a null SQL value to the empty string without otherwise
rewriting the returned bytes, sorts by `(type, name, table, sql)`, and hashes
the canonical JSON array as `sha256:<64-lowercase-hex>`. That array and digest
form the compiled `SchemaContract`; initialization writes that computed digest
rather than substituting a placeholder into DDL. No hand-maintained second
table or trigger list participates in classification.

An existing family is `exact_v5` only when all of these predicates hold:

1. its complete non-`sqlite_%` sorted catalog array equals the compiled array;
2. its metadata row set is exactly the two rows above;
3. its stored contract digest equals the compiled digest;
4. read-only replay validates cursor, allocation, provenance, receipt,
   revision, and parent-identity invariants.

An extra or missing user table, view, index, or trigger; renamed object; changed
column order/type/nullability/default; changed primary, unique, foreign-key, or
check constraint; changed partial-index predicate or column order; changed
trigger body; unexpected metadata row; or digest mismatch is
`structure_mismatch`. Only `sqlite_%` engine-owned objects are excluded. The
classifier performs this comparison through a read-only connection and never
executes DDL, repair SQL, or metadata updates against the inspected family.

The classifier is read-only and records no runtime state. `family_absent`
permits one atomic v5 initialization before normal opening. `exact_v5` permits
normal opening and subsequent replay. Every other state exits with status 1
before an MCP frame, dashboard listener, shared-runtime record, write-capable
database connection, or file mutation. `family_unavailable` returns one bounded
startup diagnostic with `code: "backend_error"`, `retryable: true`,
`database_state: "family_unavailable"`, the exact configured `database_path`,
and `recovery: "inspect_database_family"`. `family_unsafe` returns the same
shape with `code: "backend_error"`, `retryable: false`,
`database_state: "family_unsafe"`, and the same inspection recovery.

Every remaining non-v5 state returns one bounded structured diagnostic with:

- `code: "schema_mismatch"`;
- `message`;
- `retryable: false`;
- `expected_schema: "surgeist-agent:coordination:v5"`;
- nullable `observed_schema`;
- exact `database_state` from the classifier;
- the exact configured `database_path`; and
- `recovery: "stop_and_delete_database_family"`.

`observed_schema` contains the exact bounded stored identity for
`identity_mismatch` and `structure_mismatch`; it is null for every other state.
A v4, missing-identity, unknown-identity, structurally different, malformed,
zero-length, header-only, or sidecar-only family is never migrated, replayed,
imported, purged, or deleted automatically.

`print-path` remains a non-opening command and reports the ordinary default
database path. Recovery requires the operator to stop every process using the
configured store, confirm the exact path, and delete the primary
database file plus only the same-directory `<database-filename>-wal` and
`<database-filename>-shm` sidecars when present. For the default path those are
`coordination.db`, `coordination.db-wal`, and `coordination.db-shm`. The next
start creates a new exact v5 family from `family_absent`. Ordinary guarded
`admin_import` may then
populate an explicit validated hierarchy; it never reads a v4 database.

There is no schema migrator, compatibility table/view, dual schema identity,
legacy event decoder, legacy replay branch, fallback open mode, or automatic
reset command. Conformance exercises every database-family classifier state,
proves its exact diagnostic and byte-for-byte non-mutation with no leaked
runtime artifacts, performs the documented stopped-server deletion for a real
v4 fixture, and proves clean v5 creation and ordinary P01 bootstrap.

## 10. Revision And Replay Contract

Document revision identity is scoped by workspace, not globally by textual
revision path. Equal `Pxx/.../Vxx` paths in separate workspaces remain distinct
and independently readable in one shared runtime.

Every child-creation event stores both:

- the canonical textual parent path; and
- the internal parent UUID resolved when the event was authored.

Replay resolves the textual path in the event's exact workspace and requires it
to identify the same stored parent UUID. A missing parent, wrong workspace,
wrong kind, textual mismatch, or UUID mismatch is corruption and stops replay.
Replay never repairs, guesses, or silently re-parents an event.

Each `ProjectStarted` role event stores the selected execution workspace ID,
incarnation, `WorkspaceProvenanceKey`, canonical repository, and stable
repository identity with the lifecycle stage and actions. Replay requires the
provenance key to derive from that canonical repository, validates every private
identity's canonical form, requires the project to exist in the event's owning
workspace, replaces exactly all creation-time execution-binding fields, and then
applies the lifecycle transition in the same transaction. Replay is self-
contained and does not require that frozen execution incarnation to remain
active; absence or replacement is a valid stale runtime condition detected
before later path checkout. A missing, duplicate, internally mismatched, or
later conflicting execution-binding event is corruption. No projection-only
repository rebinding is valid ledger state.

## 11. Planning And Lifecycle Contract

Ordinary project creation creates a project document. `coordinator_start` on
that new project atomically freezes its selected execution workspace and makes
initial authoring eligible. Only the owning workspace may perform that first
start. A child allocated during active implementation enters only the candidate
planning graph. Its path is durable immediately, but it cannot produce
implementation work until a replacement planning snapshot receives clean
planning review and promotion.

`admin_import` atomically imports its optional workspace bootstrap, allocation
history, hierarchy, V01 revisions, and candidate snapshot without creating
lifecycle actions. When `coordinator_start` encounters an imported candidate
with no accepted snapshot, it seeds the required initial planning-review action
directly. It must not create a redundant author action or leave a candidate
marked under review without an eligible reviewer action.

Planning rejection or archival preserves path and allocation history. Promotion
seeds new actions and invalidates only assignments whose frozen planning input
changed plus their dependency closure. Returned, interrupted, and restarted
planning resumes deterministically.

Every completed implementation task is reviewed immediately. A completed but
unreviewed task cannot unlock a dependent task. A cycle becomes eligible for
holistic review only after every task review is clean.

### 11.1 Structured Planning-Review Reports

Planning-review findings and review evidence are created only by a structured
report carried by the existing `coordinator_submit` operation for a checked-out
planning-review assignment. `reviewer_verify` remains read-only and
non-persisting; its output cannot stand in for a submitted report. The optional
report field is required for planning-review `accepted` and `returned` outcomes
and forbidden for every other role, stage, or outcome. For a planning-review
submission, the existing `summary` field must be omitted or JSON `null`; those
two wire forms normalize to the same absent value, and a non-null summary is
`invalid_input` without effect. The structured report is the sole authored
review content. For non-planning submissions, `review_report` may be omitted or
JSON `null`, those forms normalize identically, and the existing summary
contract remains unchanged.

The closed request addition is:

```text
review_report: null | {
  disposition: "clean" | "changes_requested",
  findings: [
    {
      revision_path: canonical terminal PISCT/Vxx path,
      section_id: canonical stable section identity,
      severity: "low" | "medium" | "high" | "critical",
      summary: normalized UTF-8 text,
      detail: normalized UTF-8 text
    }
  ]
}
```

`clean` is valid only with an `accepted` outcome and an empty list.
`changes_requested` is valid only with a `returned` outcome and one through 64
findings. Summary is trimmed, contains no control character, and is 1 through
512 UTF-8 bytes. Detail normalizes CRLF and CR to LF, contains no control
character other than LF, is nonempty after trimming for validation, and is at
most 16,384 UTF-8 bytes. The canonical stored detail retains normalized leading
and trailing whitespace; summary stores the trimmed value. The complete compact
JSON report is at most 1 MiB.

Findings must arrive in strictly ascending byte order by the tuple
`(revision_path, section_id, severity, summary, detail)`, where severity tokens
use their displayed byte spelling. Equality of that complete normalized tuple
is the duplicate predicate. Two entries targeting the same revision and section
are also invalid even when other fields differ. The server rejects noncanonical
order rather than sorting authored input. Every target revision and section must
belong to the checked-out assignment's frozen candidate snapshot.

The server allocates one opaque UUIDv7 review-evidence identity and, in canonical
list order, one opaque UUIDv7 identity per finding inside the first successful
transaction. Callers never author or predict these identities. Planning kind,
workspace, candidate snapshot, assignment, open disposition, and recorded
sequence are derived from the checked-out action. Unknown fields are denied.
Duplicate targets or tuples, unknown or cross-snapshot revisions, absent
sections, invalid bounds/order/severity/text, and report/outcome mismatch return
`invalid_input` without effect. Stale generation, context, workspace,
assignment, or candidate authority retains its existing exact public error.

Successful `coordinator_submit` retains the existing operation fields and adds
one always-present `review_report` field:

```text
review_report: {
  evidence_id, snapshot_id, disposition,
  finding_ids: [opaque UUIDv7 in canonical finding order]
}
```

The object fields are required and non-null; every identity is the canonical
lowercase hyphenated UUID string. `finding_ids` preserves canonical request
order. The field is JSON `null` for every non-planning-review submission.
Planning-review `detail` is exactly the disposition token `clean` or
`changes_requested`, never caller-authored text. Non-planning result detail
retains its existing summary behavior.

`coordinator_status` retains exactly the existing request discriminator:
omitted or `format: "summary"` returns compact text in `content[0].text`, while
`format: "json"` returns the complete `StatusView` directly in
`structuredContent`. No third read format is added. `StatusRequest` adds one
optional closed field allowed only with `format: "json"`:

```text
review_page: null | {
  finding_after: null | canonical lowercase hyphenated UUID,
  evidence_after: null | canonical lowercase hyphenated UUID,
  limit: 1..128,
  as_of_sequence: null | u64
}
```

Omitted and JSON `null` normalize to both cursors null, limit 128, and a null
as-of sequence. `review_page` requires a non-null canonical `path`; supplying it
for pathless workspace discovery is `invalid_input` and returns no `scope`. A
page on summary format, an invalid limit/cursor/as-of sequence, or a cursor that
does not identify a record inside the selected scope at the pinned sequence is
`invalid_input` without effect.

For a scoped JSON read with null `as_of_sequence`, the server captures the
workspace's current committed event sequence inside the same read transaction
that computes review rows and summary. The response exposes it as required JSON
`u64` `structuredContent.scope.review_as_of_sequence`. A subsequent page request
with either non-null cursor must send a non-null pinned value; a cursor with null
as-of sequence rejects. Non-null values greater than the current committed
workspace sequence reject. Supplying a non-null prior sequence with null cursors
restarts that historical page walk from its beginning. All non-review status
fields remain current at each request; only review pages and `review_summary`
are evaluated at `review_as_of_sequence`.

Review-record scope uses canonical segment boundaries, never string prefix.
For a planning finding, membership means its target document path (the terminal
`Vxx` removed from `revision_path`) equals the requested scope or is its
descendant. For an implementation finding, membership means `assignment_path`
equals the requested scope or is its descendant. Planning review evidence uses
its `assignment_path` under the same equals-or-descendant predicate. Workspace
and owning project must also equal the selected scope's resolved workspace and
project; equal textual paths in another workspace or project never match.

Full JSON adds `structuredContent.scope.planning.review_evidence` as a page
object `{ items, total, next_after }`. `items` is the first `limit` matching rows
whose bytewise `evidence_id` is greater than `evidence_after`, ordered by
`evidence_id`; `total` is the JSON `u64` count of every matching row independent
of cursor; `next_after` is the final returned identity when more matching rows
remain and JSON `null` otherwise. Each item has required non-null `evidence_id`, `snapshot_id`,
`disposition`, `assignment_path`, `generation`, `recorded_sequence`, and `state`
(`current` or `invalidated`), plus nullable `invalidated_sequence`. All UUID
fields use canonical lowercase hyphenated spelling and paths are canonical.

`structuredContent.scope.findings` is an independent page object with the same
`{ items, total, next_after }` contract using `finding_after` and bytewise
`finding_id`. Every finding item, planning or implementation, has required non-null
`finding_id`, `kind` (`planning` or `implementation`), `assignment_id`,
`assignment_path`, `generation`, `severity`, `summary`, `detail`, `disposition`
(`open`, `resolved`, or `rejected`), `recorded_sequence`, and `state` (`current`
or `invalidated`), plus nullable `resolved_sequence` and
`invalidated_sequence`. Planning findings require non-null `snapshot_id`,
`revision_path`, and `section_id`; implementation findings require those three
fields to be JSON `null`. Findings are ordered by bytewise `finding_id`.
Persistence retains an immutable `recorded_disposition` (`open` or `rejected`)
plus nullable transition sequences; it never overwrites the authored
disposition. Public `disposition`, `state`, `resolved_sequence`, and
`invalidated_sequence` are projections at `review_as_of_sequence`, not raw
latest-row values.

Full JSON also adds the following closed required
`structuredContent.scope.review_summary` shape. Every count and `*_id_count` is
a JSON `u64`; every `*_truncated` field is a JSON boolean; every displayed bucket
is present even when zero; arrays contain canonical lowercase hyphenated UUID
strings; and no unknown field is allowed:

```text
finding_counts: {
  planning: {
    open:     { current, invalidated },
    resolved: { current, invalidated },
    rejected: { current, invalidated }
  },
  implementation: {
    open:     { current, invalidated },
    resolved: { current, invalidated },
    rejected: { current, invalidated }
  }
},
review_evidence_counts: {
  clean:             { current, invalidated },
  changes_requested: { current, invalidated }
},
current_finding_ids,
current_finding_id_count,
current_finding_ids_truncated,
blocking_planning_finding_ids,
blocking_planning_finding_id_count,
blocking_planning_finding_ids_truncated,
current_review_evidence_ids,
current_review_evidence_id_count,
current_review_evidence_ids_truncated
```

Each identity array is the first at most 128 matching identities in bytewise
order. Its count is the complete matching count and `truncated` is exactly
`count > array.length`. `current_finding_ids` includes every finding whose state
is current. `blocking_planning_finding_ids` includes exactly planning findings
with open disposition and current state. `current_review_evidence_ids` includes
every evidence row whose state is current. Bucket counts equal the corresponding
full-status partitions, and identity prefixes equal the first matching full
records; public full/summary consumer tests prove both directions from the same
captured snapshot. Therefore
`finding_counts.planning.open.current > 0` decides blocking evidence even when an
identity prefix truncates.

Every summary bucket, total count, and identity prefix is computed over the
complete scoped record sets at `review_as_of_sequence` before either page cursor
is applied. A row belongs only when `recorded_sequence <= review_as_of_sequence`.
Its resolved or invalidated state applies only when the corresponding nullable
sequence is non-null and `<= review_as_of_sequence`; later transitions are
ignored for that walk. For every serialized evidence or finding item, a
transition sequence greater than the token is returned as JSON `null`.
Finding `disposition` equals immutable `recorded_disposition` until a
`resolved_sequence <= review_as_of_sequence`, then equals `resolved`; finding
`state` equals `invalidated` only when
`invalidated_sequence <= review_as_of_sequence`, otherwise `current`. Evidence
state follows the same invalidation rule. All identity, binding, authored text,
severity, recorded disposition, and recorded sequence fields are immutable, so
the complete serialized item bytes for one token cannot change after later
submission, resolution, or promotion. JSON page
items are the corresponding ordered slices of those same sets. Page-walking
from null cursors must yield each matching full record exactly once, and the
walked totals and derived partitions must equal `review_summary`.

Summary format renders exactly three additional LF-terminated lines after the
existing planning summary and before action rows. Keys appear in the order shown
and all counts are base-10 `u64`; booleans are lowercase `true` or `false`; each
identity list is comma-joined in its JSON-array order or `-` when empty:

```text
review_counts planning.open.current=<n> planning.open.invalidated=<n> planning.resolved.current=<n> planning.resolved.invalidated=<n> planning.rejected.current=<n> planning.rejected.invalidated=<n> implementation.open.current=<n> implementation.open.invalidated=<n> implementation.resolved.current=<n> implementation.resolved.invalidated=<n> implementation.rejected.current=<n> implementation.rejected.invalidated=<n> evidence.clean.current=<n> evidence.clean.invalidated=<n> evidence.changes_requested.current=<n> evidence.changes_requested.invalidated=<n>
review_current findings=<ids|-> findings_count=<n> findings_truncated=<bool> evidence=<ids|-> evidence_count=<n> evidence_truncated=<bool>
review_blocking planning_findings=<ids|-> planning_findings_count=<n> planning_findings_truncated=<bool>
```

Those lines are a deterministic rendering of
`structuredContent.scope.review_summary`; named parity tests parse the lines and
compare every field to that exact JSON object. Summary format omits authored
detail text but remains sufficient to decide current blocking evidence. Full
JSON is the only form carrying complete finding text and provides bounded access
to all historical records through page walking.

A valid report, planning-review assignment transition, local Turso worktree-
reservation release, report evidence, findings, lifecycle effect, and submission
receipt commit in one Turso transaction. This release mutates no Git object; any
future Git-object mutation continues to use Section 9's durable operation state.
Forced failure before commit leaves every report, finding, assignment,
reservation, lifecycle revision, allocation cursor, receipt, and
accepted/candidate basis unchanged.

The replayable receipt lookup key is SHA-256 over the domain-separated,
length-prefixed tuple `surgeist-agent:planning-review-submit:v1`, workspace
identity, canonical assignment path, big-endian generation, and context digest.
The bound request digest is SHA-256 over canonical compact JSON containing the
outcome, normalized report, and the canonical null summary. After canonical
path and caller-workspace
resolution, receipt lookup precedes current assignment-state or generation
validation. An equal request digest returns the stored original complete public
success payload, including allocated identities; a different digest for that
key returns `coordination_rejected` without effect. The append-only submission
event records the lookup key, request digest, normalized report, allocated
identities, exact snapshot/revision/section bindings, and complete public result.
Replay validates all fields without mutable documents or live Git and
reconstructs byte-equal receipt, finding, review-evidence, assignment,
reservation, and lifecycle projections.

A returned changes-requested report creates open findings and current evidence;
it does not resolve an earlier finding. `admin_correct.resolve_finding` alone
makes one exact open finding resolved and idempotently retains its immutable
content; resolving an invalidated or already resolved finding returns the
operation's existing no-effect/rejection class. Publishing a corrected candidate
does not itself alter findings or report evidence.

On candidate promotion, the accepted clean evidence for the promoted candidate
remains current. Every other current report-evidence row for that project becomes
invalidated because its whole snapshot is superseded; evidence in another
project remains current. An open planning finding becomes invalidated only when
its exact target revision is absent from the promoted snapshot. Any open finding
whose revision remains selected makes promotion `coordination_rejected` without
effect. Resolved findings remain resolved and are never rewritten as invalidated.
Each state transition sets its sequence exactly once; exact replay or retry
cannot advance it again. Promotion reconciliation, evidence invalidation,
reservation release, replacement seeding, accepted-basis advance, and their
receipt are one transaction and replay identically.

## 12. Error And State Matrix

| Condition | Required result | State effect |
| --- | --- | --- |
| parentless create, no active workspace, expected cursor zero | P01 success with new provenance and cursor one | one atomic workspace-plus-project event |
| missing turn metadata or missing/empty workspaces | `workspace_unavailable`, retryable; parsed parent path only, no generation or provenance | none |
| more than one active workspace | `workspace_ambiguous`, retryable; parsed parent path only, no generation or provenance | none |
| malformed workspace details/path or invalid canonical caller repository | `workspace_untrusted`, not retryable; parsed parent path only, no generation or provenance | none |
| transient Git caller inspection failure | `backend_error`, retryable; parsed parent path only, no generation or provenance | none |
| parentless create, no active workspace, expected cursor nonzero | `stale_workspace`, retryable; actor repository provenance | none |
| parentless create, active workspace, stale cursor | `stale_generation`, retryable; expected/observed generation and provenance | none |
| malformed title or parent | `invalid_input`, not retryable; parsed parent path only | none |
| child create with omitted/null or semantically malformed frozen reference | `invalid_input`, not retryable; parent path and actor provenance when resolved | none |
| parentless create with any frozen reference | `invalid_input`, not retryable; actor provenance when resolved | none |
| complete canonical reference with no uniquely valid current authorization | `authorization_denied`, not retryable; parent path and resolved provenance | none |
| parent kind cannot own a child | `invalid_input`, not retryable; parent path and resolved provenance | none |
| unknown or archived parent | `coordination_rejected`, not retryable; parent path and actor provenance | none |
| wrong-workspace or ambiguous parent authority | `authorization_denied`, not retryable; parent path and resolved provenance | none |
| cross-workspace assignment is not current `checked_out` coordinator authoring | `authorization_denied`, not retryable; parent path and resolved actor provenance | none |
| stale target cursor with no receipt | `stale_generation`, retryable; parent path, expected/observed generation, and resolved provenance | none |
| eligible coordinator author prompt | frozen prompt plus complete live `creation_context` | none |
| repeated prompt after stale target cursor | same authorization plus latest target key/cursor when assignment remains current | none |
| parentless project cursor read | unscoped status cursor, or null interpreted only as bootstrap zero | none |
| exact retry with committed receipt | original stable result | none beyond original effect |
| exact cross-workspace retry after assignment advancement | original five-field `CoordinatorCreateResult`; private receipt authorization provenance remains unchanged | none beyond original effect |
| same parent text/title/cursor under two target assignments | one independent success per distinct frozen reference | one effect in each target |
| changed intent at stale cursor | `stale_generation`, retryable; parent path, expected/observed generation, and resolved provenance | none |
| stale workspace incarnation | `stale_workspace`, retryable; parent path when present and non-UUID resolved provenance | none |
| workspace-owned project code exhaustion | `code_exhausted`, not retryable; path omitted, equal expected/observed generation, resolved actor/target provenance | none |
| hierarchy-parent child code exhaustion | `code_exhausted`, not retryable; parent path, equal expected/observed generation, resolved actor/target provenance | none |
| target allocation cursor is `9_223_372_036_854_775_807` | `cursor_exhausted`, not retryable; equal expected/observed generation and resolved provenance | none |
| successful non-allocation document, lifecycle, verification, correction, or Git mutation | operation-specific success | workspace allocation cursor unchanged |
| local Turso failure | `backend_error`, retryable; known path and resolved provenance | complete rollback or receipt-backed recovery |
| projection invariant failure | `corrupt_ledger`, not retryable; known path and resolved provenance | complete rollback; serving stops |
| concurrent exact retries | one stable result for all callers | one effect |
| planning-review accepted with one clean structured report | operation success with server-derived report-evidence identity and no findings | report evidence, assignment acceptance, reservation release, lifecycle transition, and receipt commit atomically |
| planning-review returned with one changes-requested report and valid findings | operation success with server-derived report and finding identities | report evidence, open findings, assignment return, reservation release, correction lifecycle transition, and receipt commit atomically |
| missing planning-review report, non-null planning-review summary, report/outcome mismatch, duplicate finding, invalid text/severity, or revision/section outside the frozen candidate | `invalid_input`, not retryable; exact assignment path and generation when resolved | none |
| stale report generation, context, workspace, assignment, or candidate | existing exact `stale_generation`, `stale_workspace`, or `authorization_denied` class | none |
| exact report retry after committed receipt | original stable result and derived identities | none beyond original effect |
| changed report retry for one committed assignment | `coordination_rejected`, not retryable; exact assignment authority | none beyond original effect |
| review page without path, on summary format, with zero/over-128 limit, malformed/out-of-scope cursor, cursor without as-of sequence, or future as-of sequence | `invalid_input`, not retryable; selected scope when resolved, otherwise no scope | none |
| valid import, missing workspace, expected cursor zero | atomic workspace plus packet success with cursor one | one `BootstrapImported` effect |
| valid import, active workspace, matching cursor | packet success with cursor advanced once | one `BootstrapImported` effect |
| first project start with an exact active foreign execution workspace | lifecycle success bound to that repository; caller remains owner and later checkout records distinct actor/target provenance | one atomic replayable `ProjectStarted` effect |
| start with omitted or JSON `null` execution workspace | owner is both selected execution and target workspace; no generation fields | one atomic replayable `ProjectStarted` effect |
| start with wrong JSON type for execution workspace | MCP `protocol_error` before domain handling | none |
| start with a noncanonical execution provenance string after P01 and owner resolution | `invalid_input`, not retryable; path and target owner provenance, no actor provenance or generation fields | none |
| first start with a canonical unknown or inactive execution provenance after P01 and owner resolution | `stale_workspace`, retryable; path and target owner provenance, no actor provenance or generation fields | none |
| start attempted by a canonically resolved non-owning caller | `authorization_denied`, not retryable; path and caller actor provenance, no target provenance or generation fields | none |
| exact repeated start while the active execution workspace ID/incarnation matches the frozen binding | original lifecycle state and current cursor | none beyond original effect |
| repeated start names the same provenance after its execution workspace was purged or replaced | `stale_workspace`, retryable; path, replacement/derived execution actor provenance, and target owner provenance, no generation fields | none |
| owner repeats start with any different canonical execution provenance, before active-runtime lookup | `coordination_rejected`, not retryable; path and target owner provenance, no generation fields; requested actor provenance present only when that different key resolves an active runtime | none |
| path call with no foreign execution binding and an active caller-owned project | caller-owned project selected | operation-specific effect only |
| path call with one foreign execution binding plus a same-path caller-owned project | foreign owning workspace selected | operation-specific effect only |
| path call with two or more foreign execution bindings for the caller repository and project path | `authorization_denied`, not retryable; path and actor provenance, no target provenance or generation | none |
| path call finds one foreign binding whose frozen execution workspace is absent or replaced | `stale_workspace`, retryable; path, current/derived actor provenance, target owner provenance, no generation fields | none; local same-path fallback is forbidden |
| path call finds multiple foreign bindings and any frozen execution workspace is absent or replaced | `stale_workspace`, retryable; path and current/derived actor provenance, no target provenance or generation fields | none; exact candidates and local same-path fallback are not selected |
| execution checkout with missing/rejected policy or structurally invalid Git/worktree basis | `coordination_rejected`, not retryable; path and resolved actor/target provenance, no generation fields | action remains pending; no assignment, worktree registration, or frozen context |
| transient execution-policy or Git-basis inspection failure | `backend_error`, retryable; path and resolved actor/target provenance, no generation fields | action remains pending; no assignment, worktree registration, or frozen context |
| import into missing workspace with nonzero cursor | `stale_workspace`, retryable | none |
| import into active workspace with stale cursor and no receipt | `stale_generation`, retryable | none |
| exact import retry after later events | original `ImportResult` | none beyond original effect |
| import with unproven allocation gap or malformed retired history | `invalid_input`, not retryable | none, including no workspace bootstrap |
| import collides with committed hierarchy or allocation history | `coordination_rejected`, not retryable | none |
| other import packet parse or semantic validation failure | `invalid_input`, not retryable | none, including no workspace bootstrap |
| import pre-commit backend failure | `backend_error`, retryable | none, including no workspace bootstrap |
| concurrent identical imports | one stable `ImportResult` for all callers | one effect |
| concurrent different imports at cursor zero | one success; losers receive retryable `stale_generation` | one effect |
| candidate planning not accepted | no implementation eligibility | candidate retained |
| imported candidate on start | planning review becomes eligible | no duplicate author action |
| replay cursor gap, duplicate, regression, malformed blob, or event/receipt/projection mismatch | structured startup `corrupt_ledger`, not retryable | replay stops and no service opens |
| replay parent path/UUID mismatch before serving | structured startup `corrupt_ledger`, not retryable | replay stops and no service opens |
| completely absent database family | initialize exact v5 and open | one new v5 family; no legacy effect |
| exact v5 database family | open and replay | no initialization effect |
| unavailable or unsafe database family | startup `backend_error` with exact classifier state and retryability, exit status 1 | no mutation and no service/runtime artifact |
| every other database-family classifier state | startup `schema_mismatch`, not retryable, exact classifier state, exit status 1 | no mutation and no service/runtime artifact |

Every validation, authorization, stale-state, exhaustion, or pre-commit backend
rejection preserves the public cursor and projection. An uncertain
post-commit acknowledgement can reveal only one complete receipt-backed effect
to the exact retry, never partial state. Failure objects are encoded as MCP
structured errors with the exact stable fields above; protocol-level malformed
tool calls remain the existing `protocol_error` path and are outside the
creation-domain matrix.

## 13. Conformance Architecture

The production `surgeist-agent-mcp serve` stdio boundary is the black-box system
under test. Scenarios use exact Codex workspace metadata, mutate only through
MCP, observe only public reads, and run against real temporary Git repositories,
isolated local Turso databases, and loopback runtime processes.

The completed harness provides:

- strict checked-in JSON scenarios with denied unknown fields;
- a closed scenario language with no shell, SQL, arbitrary command, sleep,
  hidden production endpoint, or test backdoor;
- JSON-pointer capture, whole-value references, explicit assertions, normalized
  restart comparison, and bounded diagnostics;
- an independent lifecycle oracle and deterministic generated sequences with
  retained seed and minimized failing prefix;
- independent operation, coverage, mutation-procedure, and interruption
  catalogs;
- canonical, negative, pairwise, generated, restart, and concurrency matrices;
- fast, comprehensive, and stress tiers using exact offline locked commands;
- two-, three-, and seventeen-process shared-runtime evidence; and
- UI interaction evidence plus a separate informative real-agent usability
  exercise.

Existing overlapping tests remain until replacement parity is proven.

### 13.1 Declarative Scenario Model

Every checked-in scenario is one UTF-8 JSON file deserialized with
`deny_unknown_fields` into this exact test-owned root model:

- `schema`, which must equal integer `1`;
- stable lowercase-kebab `id` and nonempty `summary`;
- `tier`: `fast`, `comprehensive`, or `stress`;
- `platform`: `any`, `unix`, or `non_unix`;
- one closed `database_fixture`;
- nonempty typed `coverage`;
- bounded `repositories`;
- bounded `clients`; and
- nonempty ordered `steps`.

`database_fixture` is exactly one of `family_absent`, `exact_v5`,
`family_unavailable`, `family_unsafe`, `orphan_wal`, `orphan_shm`,
`orphan_both_sidecars`, `zero_length`, `malformed`, `empty_schema`,
`missing_identity`, `identity_v4`, `identity_unknown`, or
`structure_mismatch`. The runner constructs the named family itself under its
temporary root from fixed test-owned builders and bytes; scenario JSON supplies
no path, SQL, schema, identity string, permissions, or arbitrary file content.
Each variant must produce the classifier state named in Section 9.3.
Platform-specific unavailable or unsafe construction requires matching
`platform` and has a separately cataloged counterpart where the same state is
constructible.

A repository declaration contains a stable ID, one normalized relative fixture
packet beneath `tests/conformance/fixtures/`, and zero or more named linked
worktrees. A client declaration contains a stable ID, repository ID, primary or
named worktree selector, and one closed workspace-metadata mode. The default
`canonical` mode is derived entirely by the runner. Negative modes are exactly
`missing_turn`, `missing_workspaces`, `empty_workspaces`, `ambiguous_workspaces`,
`malformed_details`, `relative_path`, `over_limit_path`, and `control_path`.
They construct only the named bounded metadata defect and cannot carry arbitrary
JSON or a caller-chosen workspace identity. Repository fixtures provide
non-Git, bare, detached-HEAD, missing-HEAD, noncanonical-path, and invalid-title
conditions. A client cannot supply an executable, database path, network
address, environment variable, workspace identity, arbitrary path, or command.

Every scenario step has a unique ID and exactly one internally tagged variant:

- `mcp_call`: client, tool, JSON-object arguments, expected result class,
  assertions, captures, and explicit state effect;
- `git_commit`: repository, bounded declared file changes, explicit author and
  committer times, message, and captured commit label;
- `git_dirty`: repository and bounded declared file changes;
- `git_clean`: repository and only fixture-owned paths declared dirty earlier;
- `server_restart`: gracefully restart the same fixture runtime and database;
- `leader_kill`: terminate the elected leader and wait for an observable exit;
- `parallel`: start a named group containing only non-nested MCP calls;
- `barrier`: wait for one previously started group and expose its ordered
  results; or
- `readback`: execute one public read tool and retain its normalized result.

A declared file change is a closed `write` or `delete` variant with a normalized
repository-relative path. `write` contains bounded literal UTF-8 content.
Absolute paths, path traversal, symlink escape, undeclared cleanup, and writes
outside the fixture repository are rejected.

An MCP call's expected class is exactly one of `success`, `tool_error`,
`protocol_error`, `process_exit`, or `timeout`. Every mutating call additionally
declares `state_effect` as `unchanged`, an exact cursor delta, or a named
post-call public readback. A read declares `state_effect: none`. Scenario data
cannot leave success/failure class or mutation effect implicit.

The loader enforces a one-MiB file limit, at most 32 repositories, 64 clients,
1,024 steps, and 4,096 total captures plus assertions per scenario. Generated
sequences use the same typed model and validator in memory rather than a second
execution language.

### 13.2 Captures, References, Assertions, And Diagnostics

Each completed call or control step may publish scenario-unique named captures.
A response capture maps one name to one valid RFC 6901 JSON Pointer. Fixture
controls capture only their typed outputs, such as a commit ID or normalized
path. A later JSON value may substitute one prior capture only through an object
whose sole field is:

```json
{ "$ref": "<capture-id>" }
```

Substitution replaces the whole JSON value and preserves its type. There is no
string interpolation, concatenation, expression, transform, fallback, direct
step traversal, forward reference, or reference to an uncompleted parallel
group. Fixture facts become ordinary named captures before the first step.

Assertions form one closed tagged enum:

- exact JSON value;
- JSON Pointer equals a literal or named capture;
- JSON Pointer present or absent;
- array length or exact ordered members;
- string equals, contains, starts with, or ends with a literal;
- tool-error code, retryability, path, and generation fields;
- compact text contains exact required semantic lines;
- two captured summary/JSON values are semantically equal;
- normalized public state is unchanged;
- cursor advances by an exact delta;
- selected action has exact path, role, stage, generation, and state;
- dashboard URL has exact workspace, project, and path selectors;
- Git span contains an exact captured commit set;
- normalized pre/post-restart values are equal; or
- repeated results converge to one declared semantic result.

No regular-expression, script, callback, arbitrary predicate, or unconstrained
whole-response snapshot assertion exists. Normalization may remove only
test-owned closed volatile-field classes for generated UUIDs, loopback ports,
process IDs, and measured timestamps; each removal is cataloged, and scenario
files cannot name arbitrary redaction pointers.

Static validation runs before any server or Git process starts. It rejects wrong
schema versions, unknown fields/variants, malformed or duplicate IDs, empty
coverage, duplicate captures, dangling or forward references, invalid pointers,
undeclared clients/repositories/worktrees/groups, unsupported platforms,
unmatched barriers, nested parallel controls, invalid fixture paths, calls
without an expected class, mutations without state effects, reads with mutating
effects, unknown coverage, and unanchored lifecycle/catalog links.

Parse and validation failures report source-relative file plus JSON location.
Runtime failures report scenario ID/file, deterministic seed, step ID and
zero-based index, client/repository IDs, MCP method/tool, normalized request,
expected/observed result, prior oracle state, captured stderr, last valid
protocol message, opt-in retained fixture path, and the exact command/filter to
rerun that scenario. Diagnostics redact only secret runtime tokens; local paths,
generations, context digests, cursors, and Git IDs required for reproduction
remain visible.

### 13.3 Fixture Ownership And Execution Boundary

The harness, not scenario data, owns temporary directories, exact local Turso
paths, loopback port-zero addresses, Git repository/worktree creation, fixed
server binary selection, process environment, deadlines, process groups,
protocol streams, and cleanup. It removes inherited `SURGEIST_*` values and
constructs the one canonical raw Codex workspace-metadata envelope for every
scoped call.

The only external executable used by fixture controls is the already-required
Git binary, invoked with runner-constructed argument arrays and checked status.
Scenarios cannot provide a command, executable, argument vector, shell, SQL,
direct Turso access, HTTP request, arbitrary filesystem operation, environment
mutation, clock value, network destination, or sleep. Synchronization waits on
protocol responses, process exits, runtime records, public readback, or explicit
barriers under deadlines.

Each ordinary scenario owns its runtime. Shared databases or multiple MCP
processes are permitted only in scenarios whose declared coverage requires that
topology. Teardown proves no child process, dashboard listener, shared-runtime
record, database sidecar, or temporary directory remains. Opt-in fixture
retention affects diagnostics only and never the asserted result.

Scenario discovery is sorted by repository-relative path. IDs, captures,
coverage reports, parallel results, and generated cases are emitted in stable
order. Generated cases retain their seed and use deterministic prefix
minimization; concurrency assertions concern serializable outcomes rather than
scheduler order.

### 13.4 Test-Owned Coverage Registry

The harness owns a closed `CoverageKey` enum with variants for:

- MCP tool and resource inventory;
- request discriminator and state-dependent operation variant;
- lifecycle stage, assignment state, submission outcome, and path kind;
- stable error code and critical invariant; and
- positive and negative transition edge.

Each strict scenario declares a stable scenario ID, source path, applicable
platform, minimum execution tier, and nonempty set of `CoverageKey` values.
Registry, scenario, and catalog data live under `tests/conformance/`; they may
consume raw discovered JSON schemas and wire values but must not import the
production tool inventory, request enums, transition reducer, or expected
results.

The kernel registry validates authored references before execution. Coverage
audit then compares public discovery and independently authored obligations with
actual cleanup-closed receipts. Unknown obligations, discovery asymmetry,
missing positive or negative transition evidence, and a tool without executed
success, rejection, schema, annotation, and help evidence fail the audit. Merely
registering a scenario or counting a linked row earns no credit.

### 13.5 MCP Operation Catalog

The checked-in test-owned operation catalog has one row per finite public
operation variant. Every row records:

- tool name and stable variant ID;
- discovered schema discriminator/value when request-shaped;
- named pre-state when state-dependent;
- required success and rejection scenario IDs;
- applicable platform; and
- the highest tier permitted to supply its required evidence.

Rows cover every tagged request branch, submission outcome, generation mode,
correction operation, publication target, create result/error, and
state-dependent selection result. The audit compares publicly discovered tagged
schemas with independently authored obligations and executed kernel receipts.
It rejects unknown receipt obligations, missing actual evidence, and mandatory
evidence executed only in a more expensive tier; catalog linkage or scenario
existence alone is not proof.

Every stateful MCP boundary first selects a finite private decision enum before
mutation. Its owning crate-private tests exercise each semantic decision through
real inputs and observable results. The independent operation catalog classifies
the public result and required receipt obligations without importing that enum;
no source mapping or registration count stands in for execution evidence.

### 13.6 Private Interruption Catalog

Every store-owned write transaction enters through one private wrapper that
requires a closed `MutationProcedure`. Private fields, narrow visibility, and
the consuming wrapper encode that construction boundary; exact-range review
verifies its implementation. Crate-private behavior tests exercise every
procedure through valid and interrupted transactions. Multi-transaction public
orchestration remains public crash/recovery coverage and is not mislabeled as
one atomic procedure.

Owning Rust modules define test-only exhaustive matches over
`MutationProcedure`, its finite `InterruptionPoint` enum, and private normalized
coordination, lifecycle, planning, Git-journal, Git-operation, and publication
enums. Every catalog row records:

- typed command or operation variant;
- transaction procedure and failpoint;
- expected rollback or complete-commit predicate;
- focused test ID; and
- replay-equivalence predicate.

The closed private matches remain compile-exhaustive. Executing the interruption
catalog fails when a procedure or failpoint is unclassified or when actual
rollback/commit, replay, and cleanup observations do not satisfy its independent
predicate. Row existence and a named test ID cannot satisfy that evidence.
Failpoint activation and catalog inspection remain `#[cfg(test)]` only and add
no public crate, MCP, environment, schema, or production runtime surface.

### 13.7 Tier Binding

Every scenario declares exactly one minimum tier:

- `fast` covers discovery and the receipt-backed catalog audit, at least one success and
  applicable rejection for every public tool, stable errors, and the critical
  author-review-implement-task-review-holistic lifecycle;
- `comprehensive` adds the full canonical, negative, pairwise, generated,
  restart, Git, verification, administration, and topology matrices; and
- `stress` contains only bounded process contention, repeated concurrency,
  leader loss, large-state, and timing-budget evidence.

The default all-targets test gate executes every fast scenario. The named
comprehensive runner executes fast plus comprehensive membership. The named
stress runner first executes the registry/catalog receipt audit and then stress
membership. A stress-only scenario cannot satisfy a required fast or
comprehensive catalog row. Scenario discovery, registry reports, and tier
membership are sorted and deterministic.

### 13.8 Generated Lifecycle Case Model

Generated lifecycle cases supplement named canonical and negative scenarios;
they do not replace them or define production semantics. The test-owned
`LifecycleOracle` remains the sole expected-state authority. A generator may
enumerate, order, and minimize already-modeled compatible cases, but it may not
invent an expected result, reinterpret an observed result, or certify its own
authored labels as executed evidence.

The generated lifecycle model excludes dependency-topology shapes. Dependency
add/remove behavior, no-dependency, chain, fan-in, fan-out, independent branch,
duplicate, self, cycle, unknown-target, and ordering cases form a separate
replanning and dependency matrix whose expected behavior is observed through
real topology edits and readiness readbacks. A dependency-shape label is never
an axis on an otherwise unrelated lifecycle call. The P04 sequence assigns this
matrix to a later cycle titled **Replanning And Dependency Topology**, after the
independent oracle/canonical-lifecycle cycle and the generated-lifecycle cycle.
Its entry evidence is both predecessor cycle verdicts plus the reviewed oracle
and scenario-language contracts. Its exit evidence is an exhaustive typed
topology inventory, real successful and rejected dependency edits, normalized
readiness/no-effect readbacks compared with the oracle, and reviewed active
replanning proposal, acceptance, rejection, invalidation, and reseeding cases.
Until the sequence and current cycle plan name that owner and remove their old
combined scope, no further implementation cycle may start.

The fixture model has three distinct phases:

| Phase | Test-owned representation | Required property |
| --- | --- | --- |
| authored | `GeneratedLifecycleAxes` | contains only closed symbolic axis values and one frozen seed |
| compatible | `CompatibleLifecycleCase` | names one reachable oracle pre-state, one admitted or rejected action, and the exact public template that can execute it |
| executed | `ExecutedLifecycleReceipt` | is constructed only after the real stdio result, required public readback, and oracle closure all complete |

No phase aliases another. Conversion from authored axes to a compatible case is
fallible and returns a typed incompatibility; conversion never substitutes a
canonical template, drops a missing step, or changes an axis value. An executed
receipt cannot be constructed from a generated document, scenario ID, coverage
row, step ID, or expected fingerprint.

The closed generated lifecycle axes are:

| Axis | Values | Applicability owner |
| --- | --- | --- |
| lifecycle action | fresh start, imported-candidate start, reserve, reseed, record completion, complete, accept review, request correction, return assignment, invalidate, attest publication, publish | `LifecycleAction` and its reachable oracle transition table |
| role | coordinator, worker, reviewer | the normalized public request that triggers the action |
| stage | not started, authored planning, planning review, implementation, task review, holistic review, publication eligible, published | the reachable oracle pre-state |
| path kind | project, initiative, sequence, cycle, first task, second task | the exact normalized request and readback key |
| authority mode | authorized, stale generation, wrong workspace, wrong assignment key | request metadata plus the oracle-owned assignment ledger |
| result class | success, coordination rejected, stale generation, authorization denied | the exact raw result and public no-effect/effect readback |

Protocol errors, process exit, timeout, restart, interruption, and contention are
not generated-lifecycle result values. They remain in the scenario-language,
recovery, and concurrency cycles that own those semantics. Document operations,
dependency shapes, Git evidence, verification providers, import, purge, and
administrative correction inventories likewise remain in their owning matrices;
their presence in the public catalog does not make them generated lifecycle
axes.

One axis tuple is compatible only when all of these predicates hold:

1. the oracle pre-state is reachable from one named public setup template;
2. lowering the exact unmodified request and that pre-state selects the named
   action or stable rejection before execution;
3. the selected role owns that public request in the named stage;
4. the target path exists in the template or the expected rejection is exactly
   the path/authority failure represented by the tuple;
5. the authority mode can be constructed without rewriting the selected action;
6. the expected result class equals the oracle result for that exact request and
   pre-state; and
7. the template provides an explicit public readback that closes the expected
   post-state or proves no effect.

The compatible tuple inventory is derived exhaustively from the closed oracle's
reachable pre-state/action cells and the fixed template families below. It is
not the unconstrained Cartesian product of the axes. A pair is required exactly
when two axis values coexist in at least one compatible tuple. A pair that
coexists in no compatible tuple is excluded with the first failed predicate
number and stable incompatibility category. Meta-tests prove that every authored
value appears in at least one compatible tuple, every required pair has at least
one compatible witness, every excluded pair has no compatible witness, and no
pair is both required and excluded.

The fixed public template families are:

| Family | Constructed pre-state | Executed behavior and closure |
| --- | --- | --- |
| fresh lifecycle | fresh canonical repository and exact-v5 store | authoring through ordinary task review and holistic closure using actual coordinator, worker, and reviewer calls |
| imported candidate | strict manifest-v2 import followed by public start | imported-candidate start and its planning-review seed, closed by workspace status |
| reservation and return | one exact eligible or checked-out assignment | reserve, same-key retry, return, and reseed with exact workspace/path/action/generation readback |
| correction and invalidation | accepted work plus one review finding or changed ancestor | request correction, return, and invalidate with exact dependency/readiness and assignment readback |
| post-holistic publication | clean holistic result and the four publication assignments | generation, attestation, and ordinary publication through their exact public results and final status |
| cross-workspace authority | two repositories or workspaces with controlled equal-path keys | authorized, stale-generation, wrong-workspace, and wrong-key results without display-label authority |

Every compatible case names one family and one exact ordered prefix within that
family. Missing family support or a missing required operation is a generation
error before any process starts. There is no fallback family, `filter_map`,
summary-only witness, narrative probe, or canonical-template substitution.

Coverage generation uses a deterministic greedy covering array over only the
required compatible pairs. Candidate tuples are ordered by their normalized
axis tuple. Each iteration selects the tuple covering the most still-uncovered
pairs; ties select the lexicographically first tuple. The case-count upper bound
is the compatible-tuple cardinality, the step bound is that count multiplied by
the validated maximum template length, and the minimization-evaluation bound is
the generated case count. Meta-tests derive and assert all three bounds from the
closed inventories; a literal copied from current output is not authority.

The runner records an `ExecutedLifecycleReceipt` only after transport
classification, raw-result comparison, explicit public readback, oracle
comparison, assertion evaluation, and capture completion. The receipt contains:

- frozen seed and generated case ordinal for reproduction only;
- actual tool name, normalized request arguments, client workspace, and target;
- normalized public pre-state and oracle revision before execution;
- exact raw success fields or stable error fields;
- normalized public post-state or no-effect readback;
- oracle transition result and confirmation that no pending expectation remains;
  and
- actual completed step identity and the template family that executed it.

After receipt construction, one total, fallible boundary derives an
`ObservedLifecycleTuple` from only the receipt's normalized request, client
workspace, target, normalized public pre-state, oracle revision and transition,
raw result, public post-state or no-effect readback, and closed assignment
ledger. It applies these rules in order:

1. lifecycle action is the unique `LifecycleAction` selected by the oracle from
   the actual tool, unmodified request, and normalized pre-state; no selection or
   multiple selections reject the receipt;
2. role is the unique coordinator, worker, or reviewer capability owning that
   actual tool/action pair; a tool usable by multiple roles must carry and
   validate the public caller capability or the receipt rejects;
3. stage is the unique oracle stage reconstructed from the normalized public
   pre-state at the recorded oracle revision; missing or contradictory stage
   facts reject;
4. path kind is reconstructed from the parsed actual target and normalized
   hierarchy readback: project, initiative, sequence, or cycle follows its
   typed segment, while first task and second task follow the stable ordered task
   position in that cycle; missing, duplicate, or out-of-range ownership rejects;
5. authority mode compares the actual client workspace, assignment key, and
   generation with the closed pre-state ledger, with stable precedence wrong
   workspace, wrong assignment key, stale generation, then authorized; a result
   inconsistent with that classification rejects;
6. result class is reconstructed from exact raw success fields or stable public
   error code as success, coordination rejected, stale generation, or
   authorization denied; unknown or multiply matching results reject; and
7. the derived tuple is equal field-for-field to the compatible case and its
   oracle transition is closed by the recorded readback; any mismatch rejects.

Required-pair and transition coverage, including its semantic digest, consumes
only this derived observed tuple and the authoritative receipt inputs enumerated
above. Seed, ordinal, authored tuple, case ID, template family, and completed
step identity remain reproduction or diagnostic data and cannot contribute a
pair, transition, or digest byte. Mutating an authored summary or label therefore
changes no semantic receipt, while mutating any authoritative request,
pre-state, authority, result, readback, or oracle-closure input must either
change the derived tuple or reject it. Named tests independently mutate every
authoritative input for all six axes, prove ambiguous and mismatched derivations
reject, and prove diagnostic identifiers alone cannot credit a pair or
transition.

Failure minimization re-executes fresh ordered prefixes through the same stdio
runner with the same seed. It chooses the shortest failing prefix and proves its
immediate predecessor passes, or that the first case fails. The exact rerun
command carries both a validated frozen seed and positive in-bound prefix length;
unknown, partial, zero, malformed, and over-bound filters reject before process
startup. Candidate-prefix execution does not recursively invoke minimization.

Rejected alternatives are deliberate: an unconstrained Cartesian inventory is
invalid because many lifecycle combinations are unreachable; independent
observations elsewhere in one scenario do not prove a pair; generator-authored
fingerprints are circular evidence; and dependency shapes cannot be represented
by prose or a dependency-free edit.

### 13.9 Case-Lifecycle Kernel And Migration

`tests/conformance/case_kernel.rs` owns one test-only case lifecycle shared by
checked-in declarative scenarios, generated lifecycle cases, C05
dependency/replanning cases, interruption cases, and retained
handwritten scenarios. It is an internal harness module and adds no production
crate, MCP, schema, feature, dependency, environment variable, or public Rust
surface. Suite modules continue to own domain-specific programs, independent
expectations, normalization, and diagnostics; the kernel owns only the common
phase transitions and the single authority that can mint evidence and award
coverage.

The kernel correction is the mandatory successor to completed C05 and the
mandatory predecessor of Section 11.1 structured planning-review reports. No
structured-report implementation or deferred `RPL-04..07`, `REC-01..09`, or
`RES-01/02/04/05` case begins until kernel migration, immediate touched-test
evidence correction, duplicate-authority retirement, publication, and handoff are
complete. The durable implementation boundaries are: establish the generic
kernel and valid integration-test boundary; migrate the 28 C05 product cases;
migrate generated and existing scenario execution; then close the evidence
defects in every changed kernel/conformance surface and record the untouched
inventory for the follow-on initiative. The implementation sequence may split those
boundaries further where file ownership or characterization dependencies require
an independently releasable cycle, but it may not reorder removal ahead of valid
replacement evidence.

The kernel model has these fixture/runtime phases:

| Phase | Owned representation | Required property |
| --- | --- | --- |
| normalized | `RegisteredCase` | one validated `CaseKey`, metadata, expectation provider, and exactly one execution driver |
| fixture | `PreparedCase` | public pre-state and independent expectation are frozen before execution admission |
| runtime | `ExecutedCase` | contains the consumed transport permit, actual execution trace, and fresh public post-readback |
| fixture | `ComparedCase` | consumes the prepared expectation and proves exact result/readback or no-effect closure |
| fixture | `CleanupClosedCase` | proves every allocated runtime, process, database artifact, sidecar, listener, reaper, and temporary root is closed |
| fixture | `AuthoritativeCaseReceipt` | can be constructed only from one compared, cleanup-closed execution and is the sole input accepted for coverage credit |

Private fields and consuming transitions make the order unskippable:

```text
RegisteredCase -> PreparedCase -> ExecutedCase -> ComparedCase
               -> CleanupClosedCase -> AuthoritativeCaseReceipt -> CoverageAudit
```

There is no constructor from a case ID, matrix row, authored label, expected
value, completed scenario report, or raw transport result directly to a later
phase. Each failed transition returns a typed kernel error that retains the
scenario ID, case ID, phase, stable rerun command, and the smallest applicable
step/operation identity. A failure before cleanup still transfers owned runtime
resources to a cleanup guard; diagnostic fixture retention remains an explicit
test-owned outcome and never counts as cleanup closure or coverage credit.

`ScenarioId`, `CaseId`, and their composite `CaseKey` are semantic newtypes.
They validate length and stable interchange syntax once and prevent a row ID,
scenario selector, coverage key, or reproduction label from being substituted
for another. `CaseMetadata` records the minimum tier, platform, family, stable
reproduction selector, and declared coverage obligations. It records no expected
result. `RegisteredCase` has private fields and is created only after catalog
validation proves unique keys, stable order, known coverage obligations, one
expectation provider, and one execution driver.

Two small sealed harness boundaries provide the intentionally variable behavior:

- `ExpectationProvider` reads only the registered case's test-owned matrix or
  semantic definition, fixture facts, normalized public pre-state, and
  test-owned oracle state. Its `prepare` result is opaque to the driver and is
  produced before any public call, failpoint, process action, or catalog proof
  executes. It may consume production wire values as data but must not call a
  production reducer, transition helper, expected-result helper, or the driver.
- `CaseDriver` receives a consumed execution permit, the already validated
  program binding, and fixture-owned transport/control capabilities. It returns
  actual raw results, the executed operation trace, and the explicit public
  readback request needed by the registered expectation. It cannot access the
  expectation provider or prepared expectation and cannot compare, clean up,
  mint a receipt, or award coverage.

These are meaningful harness substitution boundaries rather than mocking
interfaces: ordinary declarative programs and exceptional handwritten drivers
are distinct real execution implementations, while lifecycle and generated
expectation providers are distinct independent semantic implementations. The
traits remain private and sealed; downstream or production implementations are
not supported.

An ordinary case binds one matrix/semantic entry, one independent expectation,
and one declarative operation sequence in one `RegisteredCase` record. A
suite may derive repeated metadata from its matrix, but it cannot maintain a
second case-ID list or dispatch match. Adding an ordinary case therefore changes
only its authoritative matrix/semantic entry, its independent expectation, and,
its declarative sequence.

The exceptional escape hatch is explicit and narrow. A handwritten driver is
admitted only when the case requires process topology, private interruption,
concurrent scheduling, failure-artifact exchange, or another bounded control
that the closed declarative language intentionally cannot express. Its
registration records that capability and a stable justification. It replaces
only the declarative operation sequence: the same kernel still prepares the
independent expectation before execution, captures actual transport/control
evidence and fresh public readback, performs independent comparison, closes
cleanup, mints the receipt, and awards coverage. Convenience, existing imperative
code, or avoidance of migration is not an exceptional capability.

Preparation and execution follow this exact contract:

1. the kernel constructs the fixture and reads normalized public pre-state;
2. the expectation provider derives and seals the expected raw result,
   transition, required readback, and cleanup obligations without candidate
   execution data;
3. only a successfully prepared case receives one consuming execution permit;
4. the bound driver executes and returns the actual operation trace and raw
   result; it cannot cause the oracle or expected successor to advance;
5. the kernel obtains the expectation's explicit fresh public readback, including
   normalized no-effect readback after a rejection or administrative correction;
6. comparison consumes the prepared expectation and rejects missing, reused,
   mismatched, ambiguous, or post-execution-derived intent;
7. cleanup closes every owned resource and records zero residue or the exact
   retained diagnostic fixture; and
8. only the zero-residue, compared path can mint one authoritative receipt.

Calls that omit preparation, execute twice, compare against a different request,
omit required public readback, advance an oracle before comparison, reuse an
observation, skip cleanup, retain a fixture, reconstruct evidence from labels, or
submit a forged/duplicate receipt fail closed. Administrative mutations,
including `admin_correct`, always require their normalized public successor or
no-effect readback before expected state can advance.

The kernel registry is the sole execution inventory. Tier selection and exact
scenario filters are derived by grouping registered cases by `ScenarioId`; the
existing top-level scenario IDs, minimum tiers, and rerun commands remain stable.
The registry proves this bijection for every suite:

```text
registered case keys = independent expectation keys
                     = declarative program keys union exceptional driver keys
```

For a matrix-backed suite it additionally proves matrix row keys equal that set.
Generated suites prove generated compatible-case keys equal the executed prefix.
No `IMPERATIVE_OVERLAYS`-style list, per-case runner list, broad semantic routing
enum, or coverage owner/family match may remain as an independent authority.
Closed domain enums for real finite choices such as case family, result class,
operation, stage, or driver capability remain valid; they may not enumerate one
variant per case merely to route behavior.

`CoverageAudit` consumes only unique `AuthoritativeCaseReceipt` values. It
reconstructs the case key, family, result class, executed operations, normalized
pre/post readbacks, required-readback binding, and cleanup closure from receipt
evidence, compares them with the registered obligations, and rejects label-only,
unexecuted, duplicated, unknown, or residue-bearing credit. A registry, report,
matrix, test count, case label, planning record, review verdict, publication
state, or derived audit proof cannot create behavioral credit.

C05 migration preserves `TOP-01..10`, `NEG-01..14`, `RPL-01..03`, and `RES-03`
as 28 executed product cases with their public request/result/readback semantics,
interruption behavior, mutation rejection of actual evidence, exact
comprehensive filter, and zero-residue guarantee. The historical 32-row matrix
and frozen report remain unchanged evidence of what C05 previously asserted,
but they are not input to new coverage. `COV-01..04` are retired as executable
cases; their matrix/report/tier/planning assertions neither receive replacement
receipts nor appear in the new behavioral report. A new kernel report is derived
only from the 28 authoritative receipts and receives its own reviewed stable
format and digest.

During migration the legacy C05 executor may run only for characterization. Its
receipts cannot be combined with kernel receipts or satisfy kernel coverage.
Cutover requires field-for-field equivalence of the 28 independently executed
kernel receipts for requests, actual results, normalized pre/post public
readbacks, required-readback binding, interruption classification, and cleanup.
After that proof, the duplicated C05 semantic enum, runner inventory, receipt
minting path, coverage authority, per-case dispatch matches, planning-state test
helpers, and executable `COV` machinery are removed or reduced to domain helpers
derived from the kernel record.

All existing scenario work enters the kernel before migration completes:

| Existing work | Required final classification |
| --- | --- |
| seven checked-in schema-v1 scenarios | ordinary declarative registered cases using the existing strict loader/runner as their driver |
| generated lifecycle model | ordinary generated registered cases using its independent oracle; generated receipt and coverage types are replaced by kernel phases/projections |
| C05 `TOP`, `NEG`, and `RPL` rows | ordinary matrix-backed cases with declarative public-operation programs and independent expectations |
| C05 `RES-03` and cases requiring private interruption or process artifacts | explicitly justified exceptional drivers under the same kernel lifecycle |
| C05 `COV` rows | retained only in immutable historical artifacts; removed from executable tests, behavioral coverage, and the new report |
| retained legacy fast/comprehensive/stress overlays | migrate to ordinary cases where expressible; otherwise become individually justified exceptional drivers |
| scenario registry, tier selection, operation/coverage catalogs | derived consumers of the kernel registry and authoritative receipts, never parallel execution or credit authorities |

Temporary adapters may preserve observable behavior between published migration
cycles, but no adapter may mint a second authoritative receipt or award coverage.
Migration is complete only when every discovered scenario/case is classified,
all ordinary and exceptional paths use the kernel lifecycle, the old direct
dispatch and credit paths are absent or inert projections, behavioral tests prove
no public or kernel input can obtain unexecuted credit, and exact-range review
confirms no second construction authority remains.

Characterization and equivalence gates preserve stable scenario IDs, tier
membership, exact rerun filters, deterministic ordering, raw public requests and
results, normalized readbacks, oracle transitions, generated seed/prefix and
minimization behavior, failure diagnostics, valid product-artifact bytes and
contractual digests, process/interruption behavior, and cleanup guarantees. The
historical C05 report is excluded because its four coordination rows are not
product evidence. The final fast, comprehensive, and stress commands execute
only kernel-registered membership.

Rejected alternatives are deliberate. A universal scenario DSL would force
private interruption and process topology into an over-general abstraction and obscure
the handwritten escape hatch. A macro or generator that derives expectations
from the same row used to execute the candidate would create circular evidence.
A permanent compatibility adapter or dual coverage audit would retain the drift
the kernel exists to remove. One giant per-case enum would relocate rather than
eliminate the coordination burden.

### 13.10 Test-Evidence Boundary And Follow-On Retrofit

The current Surgeist test-evidence authority applies to every existing and new
Rust and Node test in this repository. Historical acceptance or a prior clean
review does not grandfather proxy evidence, coordination-state assertions,
private integration reach-through, timing assumptions, unsupported doubles, or
plan-step names.

P04 immediately corrects every test created or materially changed by the kernel
migration, all executable C05 coordination rows and planning-state tests, and
the private integration reach-through on which the shared conformance module
currently depends. An independently releasable follow-on test-evidence
initiative owns the complete retrofit of otherwise untouched `#[cfg(test)]`
modules under `src/`, targets under `tests/`, Node test targets, and executable
documentation assertions. That initiative is designed after the kernel is
published so it can reuse the final lifecycle instead of refactoring legacy
tests twice. Deferral changes implementation ownership and timing only: the
inventory below remains mandatory, no listed defect is waived, and invalid
legacy evidence cannot be cited as completion evidence in the meantime.

Every existing assertion receives exactly one classification:

| Classification | Required disposition |
| --- | --- |
| product behavior | retain or replace with one real stimulus and observable value, error, state, event, record, protocol response, or external effect |
| independent oracle or invariant | retain only when the expected value is requirement-derived before candidate execution and comparison uses actual observations |
| exact product artifact | parse or exercise the declared manifest, schema, generated artifact, wire document, asset, or documented literal through its consumer; inspect bytes only when those exact bytes are themselves the contract |
| characterization | label as non-completion evidence and retain only until valid replacement behavior is green |
| proxy or coordination evidence | remove after any product behavior it was standing in for has valid replacement evidence |

Rust source text, AST shape, tokens, symbols, call sites, match arms, module
privacy, constructor placement, absence of a helper name, file/test/scenario
counts, registration placement, and broad substring searches are never exact
product artifacts. Their current source-scan assertions are removed. Intended
architecture is encoded with private fields, consuming phase types, narrow
module visibility, owned constructors, and semantic errors, then reviewed from
the exact implementation range. Behavioral tests exercise those boundaries by
attempting valid and invalid construction or transitions; test code does not scan
the implementation to prove the implementation's shape.

Active specifications, sequences, cycle plans, status indexes, task heads,
review markers, reviewed digests, closeout prose, publication timing, and the
presence or absence of a future plan are coordination records, not product test
inputs. All executable C05 planning-authority and closeout assertions are
removed. This does not prohibit product tests from passing a strict
`plans/Pxx-*` bootstrap packet through `admin_import`: that packet is public API
input and the test must assert the resulting public behavior rather than the
repository's own current workflow state.

An integration target under `tests/` uses only the same library API, binary,
protocol, manifests, and assets available to an external consumer. The current
`#[path = "../../src/coordination/..."]` inclusions of private schema, digest,
and transaction-boundary modules are removed. Independent test-owned digest or
normalization logic remains test-owned; schema expectations are discovered from
the public MCP contract; private transaction behavior is tested in its owning
crate-private module. A black-box scenario may consume a bounded artifact emitted
by a deliberately selected private interruption unit test, but it may not compile
the private production module into the integration target or use its reducer as
an oracle.

Repository source evidence establishes the mandatory follow-on correction
families. A family already touched by the kernel cycles is corrected there and
removed from the handoff rather than repeated:

1. 537 Rust tests currently carry `Pxx_Cxx_Txx` planning prefixes. Every retained
   test is renamed for its triggering condition and observable outcome; stable
   scenario IDs and public rerun filters remain unchanged.
2. Rust source-shape assertions in production unit modules, runtime-contract
   integration tests, scenario tier/contract tests, lifecycle-oracle tests,
   generated-lifecycle tests, and C05 dependency/replanning tests are replaced by
   behavior through their real owning boundary or removed when they prove only
   layout.
3. C05 closeout tests that parse `plans/README.md`, the C05 cycle plan, task
   heads, status transitions, or future-plan absence are removed completely and
   provide no kernel or coverage input.
4. Generated-lifecycle assertions keep their independent combinatorial and
   receipt behavior but replace tests that search source for forbidden field,
   method, or ordering spellings with invalid-construction, derivation, receipt,
   and coverage stimuli.
5. Operation and coverage catalogs retain semantic asymmetry checks only when
   they compare public discovery or independently authored obligations with
   executed receipts. The existence, count, or placement of registrations and
   scenarios is not behavior evidence by itself.
6. Dashboard, widget, manifest, schema, and documentation tests identify the
   exact product artifact they protect. JavaScript behavior executes the shipped
   asset and asserts rendered state, navigation request, routing result, or
   process effect. A DOM double remains only after its supported DOM operations,
   events, mutation semantics, and omissions are explicit and sufficient for
   those effects; raw HTML/CSS inspection remains only for literal asset
   requirements that no available consumer can observe.
7. Asynchronous Rust and Node tests subscribe before triggering or poll fresh
   observable state with diagnostic deadlines. Existing timers used solely as
   rejection deadlines may remain; no timer, delay, or sleep can stand in for
   completion. Production polling intervals are not test evidence and are tested
   through their observable runtime outcome.

Replacement order is evidence-preserving. When an invalid proxy was the only
claim for product behavior, first add the smallest real-boundary behavior test
and establish its characterization or required RED/GREEN evidence, then remove
the proxy. When the proxy asserted only code layout or coordination state, remove
it without inventing replacement behavior. A behavior-preserving rename or
internal reorganization does not fabricate RED; new kernel behavior and any
production correction use focused RED/GREEN evidence through the owning API.

The kernel handoff records every remaining file, assertion family, current
classification, required disposition, owning consumer boundary, and focused
verification command. It does not create an executable enforcement script or
claim the remaining invalid tests as accepted evidence. The follow-on
initiative is complete only when no test outcome is a plan state,
review/publication state, source-code spelling, registration/test count, or
elapsed delay; every retained test name states condition and outcome; every
integration target respects the external boundary; each test double has an
explicit semantic justification; and each exact-artifact inspection names the
artifact contract. No replacement source-scanning test, CI rule, dependency, or
external tool is added.

## 14. Coverage Matrix

The operation and coverage catalogs account for:

1. initialization, discovery, resources, schemas, annotations, help, malformed
   protocol, transport bounds, and shutdown;
2. every tool success, applicable rejection, request discriminator, format,
   path kind, state-dependent branch, and stable error family;
3. initial authoring, bootstrap import, immediate task review, correction loops,
   structured planning-review reports, finding resolution, selective evidence
   invalidation, holistic closure, versioning, generation, and publication,
   including the constrained generated lifecycle model in Section 13.8;
4. dependency topology plus active replanning proposal, review, acceptance,
   rejection, invalidation, seeding, interruption, and resumption;
5. documents, ISO numbering, revisions, search, paging, snapshots, generation,
   drift, and orphan prevention;
6. direct and recursive Git evidence, topology, attribution, timestamps, stale
   basis, worktrees, operations, and replay;
7. required and advisory verification, applicability, failure, timeout,
   truncation, immutable policy, and platform behavior;
8. import, purge, modeled correction, recovery, and audit readback;
9. missing, empty, ambiguous, malformed, and untrusted caller metadata;
   multi-project, multi-workspace, replayable owner-selected execution workspace,
   same-code ambiguity, alias, non-Git, bare, detached, missing-HEAD, worktree,
   revision, replay, and dashboard-selector isolation;
10. graceful restart, pre-observation interruption,
    committed-but-unacknowledged recovery, and publication reconciliation;
11. process contention, leader loss, follower convergence, conflicts,
    independent writes, slow reads, and session limits; and
12. compact/JSON parity, response bounds, diagnostics, performance, dashboard
    interaction, and realistic path-only agent use.

## 15. Module And API Outline

- `domain.rs` owns request-key, bootstrap, normalized intent, authorization,
  receipt, structured review-report text and identity, actor, target, owner,
  `WorkspaceProvenanceKey`, and
  `WorkspaceDisplayLabel` semantic types plus the bounded
  `WorkspaceAllocationCursor` conversion.
- `path.rs` owns checked owner/child path construction and numeric exhaustion.
- `document.rs` owns the `EntityCreated` event, normalized planning-finding
  targets/content, and receipt payload semantics.
- `schema.rs` owns `SCHEMA_V5`, the compiled `SchemaContract`, exact startup
  classification, cursor storage, receipt persistence, workspace-scoped
  revision uniqueness, actor-incarnation request uniqueness,
  import-receipt uniqueness, owner allocation indexes, authorization
  provenance, and replayable constraints.
- `planning_store.rs` and `store.rs` own normalized creation and structured
  planning-review submission transactions, the domain-separated receipt key and
  request digest, workspace bootstrap, immutable history lookup, projection
  application, atomic import/bootstrap, and receipt/event replay validation.
- `lifecycle.rs` owns replayable owner-selected project execution binding,
  frozen execution workspace/incarnation validation, exact zero/one/many
  cross-workspace resolution, authorization resolution, candidate eligibility,
  bootstrap review seeding, report-aware planning-review completion, promotion,
  rejection, finding/evidence invalidation, dependency closure, and resumption.
- `request_workspace.rs` owns canonical repository/worktree resolution and
  trusted workspace bootstrap metadata.
- `role.rs`, `command_boundary.rs`, `mcp.rs`, `tool_registry.rs`, and
  `mcp_support.rs` own the sole public create operation, exact owner-only start
  request/result behavior, deferred execution-workspace checkout, its exact
  `CoordinatorCreateResult`, refreshable `CoordinatorCreationContext`, closed
  planning-review report request/result/status shapes on `coordinator_submit`,
  final 23-tool inventory, unchanged resource inventory, and removal of old
  request variants.
- `git_store.rs` owns atomic execution-worktree registration and Git assignment
  checkout; no owner-start path writes Git registration or frozen basis state.
- `read_output.rs`, `dashboard.rs`, and `bootstrap.rs` own public provenance,
  exact selectors, generated-manifest v2, retired allocation evidence, and
  strict explicit import.
- `tests/conformance/` and `tests/mcp_conformance.rs` own the independent
  black-box harness, operation obligations, scenarios, tier selection, and
  executed-receipt audit through public consumer boundaries. Integration tests
  do not include or call private production modules.
- `tests/conformance/case_kernel.rs` owns test-only `ScenarioId`, `CaseId`,
  `CaseKey`, registered/prepared/executed/compared/cleanup-closed phases,
  sealed expectation and driver boundaries, authoritative receipts, registry
  grouping, and the sole coverage-admission transition. Suite modules own only
  their domain expectations, declarative programs, exceptional drivers, and
  stable report projections.
- `assets/`, `.surgeist/checks.json`, `README.md`, `docs/`, `skills/`, and
  `agent-profiles/` own aligned user and agent guidance.

`agent-profiles/` is the sole in-repository MCP-facing profile source. It is
intentionally outside Codex's `.codex/agents/` discovery path. The separately
installed standalone `surgeist-agent` skill and standalone profiles are
development execution infrastructure outside this repository's mutation,
packaging, verification, and publication scope.

## 16. Named Test Outline

Focused Rust tests must prove:

- new workspace and independent parent allocation;
- exact `u32` code-domain parsing and rendering, maximum import/replay, maximum-
  plus-one rejection, and non-wrapping exhaustion;
- cursor isolation from role, document, verification, and Git events; exact
  SQL/public round trips; maximum rejection; contiguous replay; and
  event/receipt/projection equality;
- atomic parentless bootstrap to P01 at cursor one, bootstrap exact retry, and
  competing cursor-zero titles;
- historical non-reuse, rollback, exhaustion, and purge incarnation reset;
- exact retry before stale-cursor rejection and changed-intent rejection;
- concurrent retry convergence at two, three, and seventeen writers;
- workspace-scoped revision identity in one database;
- textual-parent/internal-parent replay corruption;
- canonical repository actor resolution, exact cross-workspace targeting,
  assignment-state/scope/snapshot rejection, and receipt recovery after
  assignment advancement;
- owner-only first start with omitted, same-workspace, and foreign execution
  workspace selection; exact retry; conflicting post-start selection; malformed,
  unknown, and inactive provenance; replay/reopen persistence; and absence of
  direct projection writes in production-boundary scenarios;
- executor purge and same-repository rebootstrap preserve the frozen private
  workspace/incarnation binding, make repeated start and foreign path resolution
  return exact `stale_workspace` fields, forbid local fallback and checkout, and
  remain replayable without treating legitimate staleness as ledger corruption;
- zero/one/many foreign path resolution with a same-path caller-owned project;
  exact foreign precedence; normal ambiguity failure fields; owner start with no
  policy, worktree registration, or context digest; and executor checkout that
  alone loads policy, registers the worktree, and freezes Git basis or leaves
  the action pending without residue;
- exact start schema/help and production-boundary assertions for omitted versus
  JSON `null`, wrong JSON type, noncanonical/unknown/inactive execution
  provenance, non-owner caller, exact retry, conflicting active/inactive/unknown
  reselection precedence, and every required path/provenance/generation field;
- full workspace-provenance derivation, linked-worktree equality, distinct-
  repository separation, collision rejection, and display-label non-authority;
- omitted/malformed versus well-formed-denied authorization and exact five-field
  cross-workspace retry output;
- eligible/omitted coordinator creation contexts, byte-stable authorization,
  live target-cursor refresh, stale assignment rejection, and parentless status
  cursor discovery;
- exhaustive caller-workspace error mapping, no-effect field presence, and
  black-box missing, empty, ambiguous, malformed, non-Git, bare, detached, and
  missing-HEAD behavior;
- equal parent text/title/cursor in separate targets with different frozen
  references and non-colliding receipts;
- every database-family classifier state, exact fail-closed startup diagnostic,
  complete catalog and metadata predicates, changed column/index/trigger
  rejection, unchanged family bytes, stopped-server sidecar-family deletion,
  and clean v5 recreation;
- manifest-v2 retired allocation parsing, per-owner contiguous history, P04-only
  gap rejection, atomic missing/active workspace import, exact and concurrent
  import retry, collision rejection, backend rollback, and purge isolation;
- strict scenario-root parsing, every step/control/assertion variant, static
  rejection families, reference typing, deterministic diagnostics, and tier
  membership;
- generated-lifecycle authored/compatible/executed phase separation, exhaustive
  compatibility classification, required-versus-excluded pair symmetry,
  deterministic covering and bounds, actual-receipt authority, exact filtered
  reproduction, and production-prefix minimization;
- case-kernel ID construction and registry bijection; preparation-before-
  execution typestate; absent, mismatched, reused, and post-execution expectation
  rejection; explicit administrative readback before oracle advance; execution,
  comparison, cleanup, receipt, and credit non-skippability; duplicate/forged/
  residue-bearing receipt rejection; ordinary and exceptional driver parity;
  and proof that exceptional drivers cannot mint evidence or coverage;
- complete migration inventory for all checked-in, generated, C05, legacy, and
  stress cases and stable scenario/tier/filter selection from the kernel
  registry, with every selected case producing actual execution, comparison,
  public readback, cleanup, and receipt evidence;
- C05 kernel equivalence for the 28 product-behavior rows, a new receipt-derived
  28-case report and reviewed digest, mutation classes, exact public
  result/readback evidence, interruption behavior, and zero residue; the four
  historical coordination rows produce no executable case, receipt, or credit;
- mutation of every generated lifecycle axis through its real request, pre-state,
  result, and readback owner, plus proof that summaries, labels, and authored
  fingerprints cannot satisfy semantic evidence;
- external-consumer conformance using only public library, binary, protocol,
  manifest, schema-discovery, and asset boundaries; private transaction behavior
  through its owning crate-private tests; and independent test-owned digest and
  normalization logic;
- runtime-contract, lifecycle, scenario, and dependency assertions through real
  inputs and observable results rather than Rust source spelling, registration
  counts, or repository planning records;
- shipped dashboard and widget behavior through supported consumer interactions,
  with exact literal artifact assertions only for declared byte contracts and
  explicit semantic bounds for retained DOM doubles;
- asynchronous completion through subscribed events or fresh observable-state
  polling with diagnostic deadlines, never elapsed delay as the asserted result;
- initial project authoring and imported-candidate planning-review seeding;
- structured planning-review report schema/help with unknown fields denied;
  clean and changes-requested success; exact UUIDv7 identity/order readback;
  zero, one, 64, and 65 finding bounds; summary/detail/report byte boundaries;
  CRLF normalization; omitted/null report and summary normalization; non-null
  planning-review summary; noncanonical order, duplicate target/tuple, bad
  severity, empty/control text, wrong outcome, missing report, and report on an
  inapplicable role/stage as exact no-effect rejections;
- full/compact report parity for every required zero and nonzero finding/evidence
  count bucket, bytewise identity prefixes at 0, 1, 128, and 129 records, exact
  `structuredContent.scope.planning.review_evidence`,
  `structuredContent.scope.findings`, and
  `structuredContent.scope.review_summary` paths, exact three-line summary
  encoding, count/truncation fields, and blocking decisions derived without
  detail text;
- finding/evidence page defaults and 1/128/129 bounds; independent cursors,
  unknown/out-of-scope cursor rejection, complete page walks, canonical
  equals-or-descendant membership at project/initiative/sequence/cycle/task
  scopes, pathless rejection, and workspace/project isolation with page totals
  and summary parity;
- review pagination as-of capture, historical restart, cursor-without-token and
  future-token rejection, plus submission, resolution, and promotion mutations
  between pages proving byte-equal complete paged items, masked transition
  sequences, pre-transition disposition/state, stable membership, and unchanged
  summary totals;
- cross-snapshot revision, absent section, stale workspace/generation/context,
  wrong assignment, and changed candidate authority with complete public
  error/readback closure;
- exact retry before staleness returns the original report identities/result;
  changed retry rejects; lost-response restart and replay reconstruct the
  receipt, findings, evidence, assignment, reservation, and lifecycle bytes;
- failure after reservation release and after evidence/finding insertion rolls
  back every event, projection, cursor, basis, receipt, and assignment effect;
- changes-requested correction, exact finding resolution, corrected-candidate
  publication, clean acceptance, retained-revision open-finding rejection,
  superseded-revision finding invalidation, whole-snapshot evidence
  invalidation, resolved-record preservation, and unrelated-project isolation;
- candidate ineligibility, selective invalidation, rejection, and restart;
- final router, help, schema, annotation, compact, and JSON parity; and
- import isolation, dashboard selectors, generated-plan scope, and runtime
  cleanup.

Production-boundary scenarios must independently prove those contracts plus the
complete catalog in Section 14. Private interruption tests cover every mutating
procedure at pre-commit, committed-but-unacknowledged, replay, and cleanup
boundaries.

## 17. Planning Artifact Reconciliation

The active standalone development packet for this initiative consists only of:

- `plans/specs/p04-server-owned-hierarchy.md`;
- `plans/sequences/p04-server-owned-hierarchy.md`; and
- exactly one just-in-time current file under `plans/cycles/`, followed by later
  cycle files only after each predecessor is reviewed, published, and handed
  off.

`plans/README.md` is the canonical planning-status index. It records the exact
reviewed path and normalized revision of each active artifact and classifies:

- `plans/P03-coordination-core-correction/**` as the completed immutable P03
  baseline at planning evidence commit
  `8e1851aa8c888ab4fcf08cdf250401f70bc3dcef`; and
- `plans/P04-server-owned-hierarchy/**` as the immutable superseded P04 export
  snapshot at that same full commit.

Those two legacy trees remain byte-stable historical evidence. Their former
plugin-installation, installed-runtime, and Codex-restart language is preserved
only as superseded history and is never a current instruction, acceptance gate,
generator target, or downstream planning reference. Active `AGENTS.md`, the
standalone packet, and implementation handoffs may cite the baseline commit or
this specification's exact sections, but may not cite a legacy task or cycle as
authority.

`coordinator_generate` conformance uses fixture repositories and temporary
outputs derived from accepted test snapshots. It neither rewrites the legacy
P03/P04 trees nor generates the standalone development packet. This initiative
does not import a deleted coordination database or operate an installed plugin
to reconstruct repository planning.

Planning reconciliation is complete only when the status index, reviewed active
packet, source/docs/profile references, and test fixtures agree on those
classifications; all legacy files still match
`8e1851aa8c888ab4fcf08cdf250401f70bc3dcef`; no active planning artifact requires
plugin installation, cache refresh, Codex restart, or plugin runtime operation;
and no generated output is treated as a second planning authority.

## 18. Product Impacts

The MCP creation surface changes incompatibly before 1.0. The crate version is
classified and updated only after the initiative's implementation and reviews
are clean. Cargo remains the version authority; the plugin manifest must match
the crate version when the plugin is packaged.

Generated planning moves atomically to manifest v2; source, generator, drift
verification, strict import, fixtures, documentation, and checked-in generated
examples change together. No manifest-v1 reader or fallback remains.

No new dependency is required. Existing local Turso, `gix`, Rust, Node, and
browser tooling remain in place. All Surgeist-owned Rust remains free of
`unsafe`. Documentation, examples, skills, profiles, dashboard assets, schemas,
help, generated plans, and conformance catalogs must describe one final
no-alias contract.

The crate MSRV remains exactly the `rust-version = "1.97"` declared by
`Cargo.toml`. This initiative must compile and pass its adopted checks under that
existing authority and neither acquires a different toolchain nor adds a
dependency to implement the execution-binding correction.

Plugin evidence in this initiative means static consistency across owned source:
`.codex-plugin/plugin.json`, `.mcp.json`, `skills/`, `agent-profiles/`,
documentation, schemas, and assets. It never means installing or updating the
plugin, refreshing a cache, restarting Codex, or operating a plugin runtime.

## 19. Initiative Acceptance

1. A new workspace allocates P01 and its next project allocates P02.
2. Every parent independently allocates consecutive children of the inferred
   kind through `4_294_967_295`; the next allocation rejects without wraparound.
3. Ordinary MCP accepts no caller-authored new entity path or code.
4. Every eligible coordinator prompt provides one frozen authorization and live
   target cursor; exact and concurrent retries converge while distinct frozen
   target references never share a receipt.
5. Every pre-commit rejection leaves cursor, history, receipt, and projection
   unchanged; uncertain acknowledgement recovers at most one complete receipt.
6. The cursor advances exactly once for creation or import, never for unrelated
   ledgers, round-trips its complete declared domain, and replay proves one
   contiguous allocation-event sequence without summing independent counters.
7. Archived and planning-rejected entities prevent reuse and remain auditable.
8. Candidate work is unavailable before accepted planning review.
9. Bootstrap import proves contiguous owner history, creates any missing
   workspace inside its one receipt-backed transaction, and followed by start
   always exposes its initial planning review.
10. Canonical repository identity resolves callers to full provenance keys;
    truncated display labels never establish authority or select state.
11. Owner-selected execution workspace binding is public, atomic, replayable,
    immutable after first start, and freezes private workspace/incarnation
    identity so purge or replacement cannot inherit authority; it is sufficient
    for path-based cross-workspace checkout without direct Turso access.
    Cross-workspace creation then records actor and target distinctly,
    distinguishes malformed from denied authorization, and retries only its
    original public result while retaining authorization provenance privately.
12. Every caller-metadata failure has one stable public class, exact retryability
    and field presence, and zero state effect.
13. Equal revision paths in separate workspaces remain isolated.
14. Replay rejects textual-parent/internal-parent disagreement.
15. Import remains atomic and the sole explicit-path creation surface.
16. No production or instruction behavior privileges one project code.
17. Every finalized operation and lifecycle transition has cataloged positive,
    negative, restart, and recovery evidence.
18. Required verification cannot be bypassed; advisory checks do not become
    boolean gates.
19. Two, three, and seventeen processes converge without duplicate effects,
    leaked processes, listeners, runtime records, or database residue.
20. Compact reads remain semantically complete, bounded, and materially smaller
    than full JSON for representative state.
21. Fast, comprehensive, stress, UI, static plugin-source, Rust, Clippy,
    release-build, generation, Git-integrity, and no-unsafe evidence is clean.
22. Dashboard selectors and realistic path-only use are deterministic and usable.
23. Final source, API inventory, help, schemas, reads, dashboard, instructions,
    profiles, documentation, tests, and generated planning agree.
24. `plans/README.md` identifies the reviewed active P04 packet, preserves the
    exact P03/P04 legacy trees, and leaves no active plugin-runtime planning gate.
25. Every non-initializable database family fails before service startup with
    its exact classifier diagnostic and no mutation; mismatch recovery is only
    documented stopped-server deletion followed by clean v5 creation.
26. The closed schema-v1 scenario language rejects every undeclared operation or
    reference before startup and deterministically links all admitted scenarios
    to catalog rows, tiers, and reproduction evidence.
27. Structured planning-review reports are publicly constructible, atomic,
    idempotent, replayable, and independently readable; promotion invalidates
    exactly the superseded findings and report evidence while preserving every
    unrelated current record.
28. One test-only case-lifecycle kernel is the sole authority for preparation,
    execution admission, observation comparison, cleanup closure, receipt
    construction, tier membership, and coverage credit across every existing and
    future conformance case.
29. Every ordinary case requires one authoritative matrix/semantic entry, one
    independently prepared expectation, and one declarative operation sequence;
    no case ID is repeated in an independent runner, dispatch, receipt, or
    coverage registry.
30. Every exceptional case records a bounded capability justification and uses
    the same pre-execution expectation, public readback, comparison, cleanup,
    receipt, and coverage lifecycle; handwritten code cannot certify itself.
31. The 28 C05 product-behavior cases produce equivalent raw results, normalized
    public readbacks, interruption classifications, and cleanup closure through
    kernel receipts and a new stable 28-case report. The immutable historical
    32-row artifact remains historical only; `COV-01..04` produce no executable
    case, receipt, report row, or behavioral credit. Duplicate C05 semantic
    routing, execution inventory, receipt authority, coverage authority, and
    planning-state helpers are absent or inert derived projections.
32. All checked-in declarative, generated lifecycle, C05, legacy imperative,
    private interruption, and stress scenario work is classified and migrated;
    the final tier runners execute only kernel registry membership and only
    executed cleanup-closed authoritative receipts can earn coverage.
33. Every test created or materially changed by the kernel cycles asserts a
    product behavior, independent invariant, or declared exact-artifact contract
    through its real owning boundary and has a condition/outcome name.
34. The shared conformance integration target no longer includes private
    production modules. Schema behavior is discovered through the public
    contract, private transaction behavior remains in crate-private unit tests,
    and test-owned expectations do not reuse production reducers or
    expected-result helpers.
35. Executable C05 coordination rows, planning-state/closeout tests, and any
    source-shape proxy touched by migration are removed rather than converted
    into kernel receipts or replacement source scans.
36. The kernel handoff carries the complete classified inventory and bounded
    disposition for all untouched legacy Rust and Node evidence into a separate
    follow-on initiative. Until that initiative is complete, those legacy tests
    cannot satisfy P04 acceptance merely because they pass.
