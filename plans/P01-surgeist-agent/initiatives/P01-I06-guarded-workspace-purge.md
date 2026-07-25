# I06 Guarded Workspace Purge

- Workspace: `surgeist-agent`
- Project: `P01` Surgeist Agent
- Initiative: `P01/I06`
- Owning repository: `surgeist-agent`
- Input directive:
  `plans/P01-surgeist-agent/P01-workspace-purge-directive.md`
- Directive revision:
  `sha256:7e6056ac51bd4be453da564886bb5c69ca076445827e40d85da994554a12a1ce`

## I06-O1 Outcome

`surgeist-agent` exposes one `purge_workspace` MCP operation that permanently
removes one exact coordination workspace from the local Turso database. The
operation deletes the workspace's complete event ledger and every derived
projection row in one immediate transaction while preserving all other
workspaces.

The caller must supply the exact current workspace incarnation and cursor plus
an exact confirmation bound to both. A fresh `get_workspace_cursor` call
returning `unknown_workspace` is the authoritative postcondition proof.

## I06-N1 Non-Goals

- No deletion below the workspace boundary. Projects, initiatives, sequences,
  cycles, tasks, specification revisions, events, and Git attributions do not
  gain individual deletion operations.
- No batch, wildcard, prefix, repository-derived, path-derived, or
  caller-selected table purge.
- No change to archive, restore, update, supersession, task, handoff, import,
  scheduling, Git verification, compact-read, or dashboard behavior.
- No deletion of Git objects, Git repositories, plans, plugin files, database
  files, or other filesystem content.
- No cloud support, remote database, non-loopback listener, authentication,
  authorization, policy engine, schema migration, compatibility layer, or new
  dependency.
- No administrative tombstone, purge event, synthetic workspace, or retained
  copy of the deleted workspace's payload.
- No dashboard purge control in this initiative.

## I06-E1 Current Evidence

The schema is version `7` and stores one global event ledger plus rebuildable
projection tables in `src/store.rs`. Every event and every primary projection
entity carries `workspace_id`. Relationship projections
`coordination_task_dependencies`,
`coordination_task_dependency_closure`, and
`coordination_run_participants` are partitioned indirectly through their task
or run parent.

`TelemetryStore::execute` serializes process-local writers with one Tokio mutex,
uses an immediate Turso transaction, retries bounded write contention, compares
the supplied cursor inside the write transaction, appends one event, updates
the projection, and commits atomically.

`rebuild_projection_if_needed` compares the maximum retained event sequence
with `coordination_projection_meta.last_sequence`. A purge that deletes the
highest event must therefore reset the marker to the retained ledger maximum.
Because `coordination_events.sequence` is an `INTEGER PRIMARY KEY` without
`AUTOINCREMENT`, a later event may reuse a deleted highest sequence.

The MCP currently exposes reversible `set_entity_archived` but no hard-delete
tool. `get_workspace_cursor` distinguishes a known workspace from an absent
workspace, but its current result contains only the workspace ID and numeric
sequence. `get_workspaces` is bounded, so omission from that list does not
prove deletion.

The installed database currently contains two isolated non-production
workspaces identified by the project directive. Their existence motivates the
capability but is not part of the implementation test fixture or an
authorization to purge installed data.

At cycle base `5081828e21c8ec9a375bccf755d7539adcf8d732`:

- `cargo test --offline --locked --all-targets` passes 143 tests;
- `cargo fmt --check` passes; and
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F
  clippy::too_many_lines -D warnings` passes.

## I06-B1 Ownership And Trust Boundaries

`surgeist-agent` owns workspace identity validation, purge confirmation,
transactional storage, MCP schema and annotations, structured failures,
deletion evidence, documentation, and focused skill guidance.

The active coordinator is the only caller permitted by workflow to invoke
mutations. The server does not authenticate that coordinator, and the
confirmation token is an accidental-destruction guard rather than an
authorization mechanism.

The purge owns only database rows partitioned by the target workspace. Textual
historical references to that workspace as an actor in another retained
workspace remain retained-workspace evidence and are not foreign-key ownership.
The operation must not search for or rewrite those strings.

Git remains commit authority and is never mutated. Plans remain semantic
authority for retained work. The append-only event invariant continues to hold
for every retained workspace; purge intentionally removes the target
workspace's ledger in full.

## I06-M1 Public Request And Result Model

Add the following public request:

```rust
pub struct PurgeWorkspaceRequest {
    pub workspace_id: String,
    pub workspace_incarnation: String,
    pub expected_workspace_sequence: i64,
    pub confirmation: String,
}
```

`workspace_id` uses the live command `WorkspaceId::parse` boundary because the
purge must address every workspace that existing MCP commands can create. It is
nonblank after Unicode `trim`, no more than 1,024 UTF-8 bytes, and rejects every
control scalar except TAB, LF, and CR. Those three controls remain accepted
exactly as they are for current commands; JSON escaping affects transport text,
not the normalized value or confirmation bytes. I06 does not change the
stricter repository-history import validator or any shared workspace
validation.

`expected_workspace_sequence` must be greater than zero. A workspace exists
only after at least one event, so zero cannot identify a purgeable target.

`workspace_incarnation` is the UUID event ID of the workspace's first retained
event, selected by its lowest sequence. It must be the exact lowercase,
hyphenated canonical text produced by `Uuid::to_string`; parsing and rendering
it again must preserve the supplied bytes. A new private semantic wrapper owns
that invariant. The value is never reused when the same workspace ID is
initialized again.

The one valid confirmation is the byte-exact UTF-8 string:

```text
purge:<workspace_id>#<workspace_incarnation>@<expected_workspace_sequence>
```

The server constructs the expected value from the normalized workspace ID,
incarnation, and cursor and compares it for exact equality. It does not trim,
case-fold, parse, or normalize the caller's confirmation. A mismatch is
`invalid_input`.

Normalization produces one private phase-specific value containing only the
validated workspace ID, incarnation, and expected cursor. It discards the
confirmation because successful normalization has already proven the coupled
invariant.

Add `workspace_incarnation: String` to public `WorkspaceCursor`. The store
derives it from the first event in the requested workspace. The compact
`get_workspace_cursor` summary remains unchanged; purge preparation requests
`format: "json"` because the required incarnation field is intentionally
absent from the minimal summary.

Add the following public results:

```rust
pub struct WorkspacePurgeResult {
    pub workspace_id: String,
    pub workspace_incarnation: String,
    pub purged_through_sequence: i64,
    pub deleted_events: u64,
    pub deleted_projection_rows: u64,
}
```

`workspace_incarnation` and `purged_through_sequence` equal the validated
target identity and cursor.
`deleted_events` counts deleted `coordination_events` rows.
`deleted_projection_rows` counts every deleted row in the thirteen projection
tables listed in `I06-S1`, including derived dependency-closure rows.
Metadata rows are excluded.

The request and result are reexported from the crate's public front door.
The new request, result, and tool are additive. Adding the required
`workspace_incarnation` field to the publicly constructible and deserializable
`WorkspaceCursor` is intentionally breaking. No parallel cursor type,
optional field, legacy JSON shape, compatibility alias, or fallback lookup
remains.

## I06-M2 Administrative Transition

`purge_workspace` is a dedicated administrative store transition. It is not a
`Command` variant, does not produce `EventPayload`, and does not use
`TelemetryStore::execute`.

This separation encodes the different lifecycle:

| Property | Coordination command | Workspace purge |
| --- | --- | --- |
| Retained ledger event | required | forbidden |
| `command_id` | required | absent |
| `actor_workspace_id` | required/defaulted | absent |
| expected incarnation | absent | required |
| expected target cursor | required | required |
| byte-identical replay | supported | not supported |
| postcondition | projected event state | target workspace absent |
| uncertain result recovery | retry command ID | read exact workspace cursor |

`PurgeWorkspaceRequest` intentionally has no `command_id` because no durable
target-workspace record may remain to support idempotent replay. It has no
`actor_workspace_id` because an unpersisted actor field would not provide audit
evidence.

The MCP annotations are:

```text
readOnlyHint=false
destructiveHint=true
idempotentHint=false
openWorldHint=false
```

## I06-S1 Transaction Contract

`TelemetryStore` adds one crate-owned purge entry point. It takes the same
process-local writer mutex used by ordinary commands and performs the
transition inside `TransactionBehavior::Immediate`.

Within one transaction, in this order:

1. prove at least one target `coordination_events` row exists;
2. read the target's first event ID and compare it to the supplied
   incarnation;
3. read the target's maximum event sequence and compare it to the supplied
   cursor;
4. count target event rows and all target projection rows;
5. delete relationship rows whose task or run parent belongs to the target;
6. delete direct workspace projection rows from children to parents;
7. delete every target event;
8. set `coordination_projection_meta.last_sequence` to
   `COALESCE(MAX(coordination_events.sequence), 0)`;
9. run the existing dependency-projection audit against retained rows; and
10. commit.

The complete projection deletion set is:

```text
coordination_task_dependency_closure
coordination_task_dependencies
coordination_run_participants
coordination_candidates
coordination_handoffs
coordination_runs
coordination_git_commits
coordination_tasks
coordination_cycles
coordination_sequences
coordination_spec_revisions
coordination_initiatives
coordination_projects
```

The relationship predicates resolve task and run ownership from
`coordination_tasks.workspace_id` and `coordination_runs.workspace_id`.
All remaining tables use an exact `workspace_id = ?` predicate. Dynamic table
names, interpolated identifiers, caller-supplied SQL, and partial commits are
forbidden.

The implementation uses the existing bounded contention policy:
`MAX_WRITE_ATTEMPTS`, the existing retry classifier, and the existing backoff.
Every retry opens a fresh immediate transaction and repeats existence and
incarnation and cursor validation.

No schema, index, trigger, or schema version changes.

## I06-S2 Isolation And Rebuild Invariants

The operation must preserve these invariants:

1. no retained event or primary projection row has the target
   `workspace_id`;
2. no retained dependency or run-participant row references a deleted target
   task or run;
3. every row belonging to another workspace is byte-for-byte unchanged;
4. the retained projection passes the existing dependency audit;
5. the projection marker equals the maximum retained event sequence, or zero
   when no events remain;
6. closing and reopening the store does not trigger a semantically different
   projection rebuild; and
7. the same workspace ID may later be initialized as a new workspace with
   cursor zero and no access to purged history.

The operation does not renumber retained global event sequences. Gaps are
valid. If the deleted workspace owned the highest sequence, future event
allocation follows Turso's existing row-ID behavior and may reuse that numeric
sequence. The non-reusable first-event incarnation, not cursor uniqueness,
prevents an old purge request from targeting the new workspace.

## I06-F1 Failure Contract

| Condition | MCP code | Retryable | Required state |
| --- | --- | --- | --- |
| blank, oversized, or workspace ID control other than TAB, LF, or CR | `invalid_input` | false | no store call |
| blank, malformed, or oversized incarnation | `invalid_input` | false | no store call |
| cursor is zero or negative | `invalid_input` | false | no store call |
| confirmation differs from exact derived value | `invalid_input` | false | no store call |
| workspace has no event | `unknown_workspace` | false | no write |
| first event ID differs from supplied incarnation | `workspace_incarnation_mismatch` | false | no write |
| current cursor differs from supplied cursor | `stale_workspace_cursor` | true | no write |
| bounded Turso contention is exhausted | `write_contention` | true | no partial purge |
| backend, count conversion, or projection audit fails | protocol `internal_failure` | n/a | transaction rolls back |

An unknown workspace is not silently treated as success. This preserves typo
detection before a first attempt.

After an uncertain transport result, the coordinator calls
`get_workspace_cursor` with `format: "json"` for the exact target:

- `unknown_workspace` proves the purge committed;
- the same incarnation and unchanged cursor permit reissuing the same purge
  request;
- the same incarnation and a different cursor require a fresh workspace read
  and a newly derived confirmation;
- a different incarnation proves the old target is gone and forbids reissuing
  the old purge against the replacement workspace;
- a protocol failure remains a server blocker.

## I06-A1 MCP And Agent Contract

Register exactly one new tool:

```text
purge_workspace
```

Its description states that it permanently removes the exact workspace ledger
and projection and requires an incarnation-and-cursor-bound confirmation. Its
input and output schemas are fully inlined and contain no unknown nested type.
The required input fields are exactly `workspace_id`, `workspace_incarnation`,
`expected_workspace_sequence`, and `confirmation`.

Successful output is the typed `WorkspacePurgeResult`. The tool does not gain a
summary format because current mutation tools return one bounded typed result,
and the result contains no hierarchy or event payload expansion.

Update the server instructions, README, and `skills/coordination/SKILL.md` to
make these rules explicit:

1. purge is only for an entire workspace known to contain no work worth
   retaining;
2. archival and correction tools remain the operations for real work;
3. the coordinator reads the target queue and exact cursor before purge;
4. installed data is purged only after an explicit user instruction naming
   that workspace;
5. the coordinator requests full cursor JSON and derives the exact confirmation
   from the returned incarnation and final cursor;
6. postcondition and uncertain-result recovery use
   `get_workspace_cursor`; and
7. agents never edit Turso directly.

No other focused skill repeats the purge procedure.

## I06-T1 Focused Test Contract

### Model tests

- `workspace_purge_normalization_accepts_exact_cursor_bound_confirmation`
- `workspace_purge_normalization_rejects_invalid_incarnation`
- `workspace_purge_normalization_rejects_nonpositive_cursor`
- `workspace_purge_normalization_rejects_mismatched_confirmation`
- workspace validation accepts embedded TAB, LF, and CR, rejects another
  control scalar, and preserves the exact accepted bytes in confirmation

### Store tests

- `workspace_purge_removes_complete_partition_and_preserves_another_workspace`
  creates target rows in every projection family, creates a retained second
  workspace, purges the target, and asserts exact counts and retained values.
- `workspace_purge_rejects_stale_cursor_without_writes` snapshots every target
  count before and after the error.
- `workspace_purge_rejects_unknown_workspace_without_writes` proves typo
  detection.
- `workspace_purge_rolls_back_when_retained_projection_audit_fails` injects
  test-only retained corruption, observes failure, and proves all target rows
  remain.
- `workspace_purge_keeps_projection_rebuild_consistent_after_reopen` uses a
  file-backed store, purges the workspace owning the highest event, reopens,
  and compares the retained queue and marker.
- `workspace_id_can_be_recreated_after_purge_without_old_history` creates a
  new project at cursor zero and proves only the new event is visible.
- `old_workspace_purge_request_rejects_recreated_incarnation_with_reused_cursor`
  purges the highest-sequence workspace, recreates its ID at the reused numeric
  sequence, and proves the original request cannot delete it.

The complete-partition fixture includes:

- project, initiative, revision, sequence, cycle, two tasks, direct dependency,
  and derived closure;
- Git attribution;
- coordination run and participants;
- handoff and candidate; and
- at least one archived or completed hierarchy state so deletion does not
  depend on activity state.

### MCP tests

- `workspace_purge_schema_and_annotations_are_exact`
- `workspace_purge_returns_bounded_deletion_evidence`
- `workspace_purge_failures_preserve_structured_workspace_contracts`
- `workspace_cursor_json_exposes_incarnation_without_expanding_summary`
- the existing full tool-schema inlining assertion covers both new schemas
- the existing mutation roster asserts no per-entity hard-delete tool appears

### Documentation and skill checks

- README and coordination skill name only `purge_workspace` for hard deletion.
- No direct SQL or database-file deletion is instructed.
- The focused skill validator passes for `skills/coordination`.
- Placeholder and trailing-whitespace scans pass for every changed normative
  document.

## I06-I1 Implementation Outline

`src/model.rs` owns the authored request, normalized purge request, workspace
incarnation validation, exact confirmation validation, cursor/result fields,
and deletion-count conversion invariants.

`src/store.rs` owns writer serialization, contention retry, immediate
transaction, count collection, ordered deletion, marker synchronization,
retained-projection audit, and store-focused tests. Responsibility-bounded
helpers keep every function below 100 physical lines.

`src/mcp.rs` owns registration, exact annotations, schema exposure, success
mapping, and existing workspace error mapping. Purge uses the established
`invalid_input` and `store_error` boundaries.

`src/lib.rs` reexports the intentional public request and result.

`README.md`, server instructions, and `skills/coordination/SKILL.md` own the
public and agent-facing procedure at their existing boundaries.

## I06-P1 Product Impacts

| Concern | Decision |
| --- | --- |
| Public API | Breaking required `WorkspaceCursor` field plus additive purge request, result, store behavior, and MCP tool |
| Anticipated SemVer | Incompatible pre-1.0 Cargo line: `0.2.0` to `0.3.0`; final classification follows initiative sprawl review |
| Dependencies/features | Unchanged |
| Schema/migration | Unchanged schema version `7`; no migration |
| MSRV | Preserve Rust `1.97` |
| Generated artifacts | None |
| Documentation | README, server instructions, and coordination skill |
| Dashboard | No UI or route change |
| Root integration | None required for the leaf capability |
| Safety | All owned Rust remains free of `unsafe` and lint suppression |

## I06-D1 Rejected Material Alternatives

- Per-entity hard deletion was rejected because it requires graph-aware ledger
  rewriting across descendants, revisions, dependencies, attributions, and
  coordination evidence; the observed invalid data is workspace-isolated.
- Archive-only handling was rejected because it intentionally retains the
  unrelated ledger and therefore does not satisfy permanent removal.
- Direct database maintenance was rejected because it bypasses the sole MCP
  coordination authority and cannot provide reusable validation or tests.
- A retained tombstone or purge event was rejected because the required state
  is complete removal of the target workspace and its unrelated history.
- Silent idempotent success for an absent workspace was rejected because it
  hides misspelled or never-existing workspace identifiers.
- Cursor-only confirmation was rejected because a recreated workspace may
  reuse a deleted highest sequence; the first event ID provides a non-reusable
  incarnation boundary.
- A schema migration or generic administrative-command framework was rejected
  because the existing schema can express an atomic partition purge and the
  broader commitment is unnecessary.

## I06-C1 Initiative Acceptance

I06 is complete only when:

1. `purge_workspace` exposes the exact request, result, annotations, and
   structured failures in this specification;
2. focused RED-GREEN evidence proves complete atomic deletion and isolation;
3. schema version `7`, dependencies, dashboard behavior, retained-workspace
   event semantics, and every non-purge MCP contract remain unchanged;
4. all configured tests, forced Clippy, formatting, release build, and skill
   validation pass;
5. task and holistic implementation reviews are clean;
6. the published candidate is verified on remote `main`;
7. the whole-crate sprawl review is completed and dispositioned;
8. crate and plugin versions receive the final SemVer classification; and
9. the installed plugin is refreshed and smoke-tested before any live purge is
   considered.
