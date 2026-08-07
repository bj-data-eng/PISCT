# P06 Failure-Ownership Remediation Specification

## P06-S01. Outcome

This initiative brings failure ownership, recovery evidence, bounded result
selection, canonical hierarchy ordering, and behavioral test evidence to a
maintainable standard before further product work proceeds.

The completed repository has these properties:

1. cancelling a caller that is awaiting a child process does not detach the
   child tree or its output drains from the component that owns cleanup;
2. an incompletely cleaned Git command cannot be reduced to an ordinary command
   error or authorize worktree restoration from one observation of `HEAD`;
3. runtime authority records are validated and read through the same open file
   descriptor, remain bounded, and are never trusted from a Windows path outside
   the configured user's local application-data boundary;
4. cancellation of the public leader-serving future starts an owned shutdown
   reaper that releases the runtime lease after successful shutdown and retains
   it only when shutdown cannot be proven complete;
5. document-search payload accounting includes only results returned on the
   requested page;
6. dashboard entities, assignments, and dependencies use the domain's numeric
   hierarchy order and their fixtures contain only parser-accepted canonical
   paths; and
7. conformance scenarios assert product behavior without an authored
   completion-inventory gate or planning identifiers.

All changes are owned by the `surgeist-agent` repository. Source remains the
authority. This specification introduces no product feature.

## P06-S02. Non-goals

- No new MCP tool, resource, request, response, public Rust type, or public
  reexport.
- No change to the intentional opaque display behavior of runtime or service
  open failures.
- No compatibility work for historical planning, tests, fixtures, or
  noncanonical hierarchy paths.
- No root-facade, sibling-crate, generated product API, migration, or submodule
  work.
- No repository-wide test catalog, coverage count, source parser, plan parser,
  planning TSV, or test-completion assertion.
- No `unsafe` Rust, unsafe allowance, downloaded dependency, or external helper
  program.
- No claim that Windows behavior passed until the focused Windows commands are
  run on a Windows machine.

## P06-S03. Ownership, phases, and compatibility

| Concept | Owner | Phase | Compatibility |
| --- | --- | --- | --- |
| Process execution and cleanup | `coordination::process` | runtime/backend | internal-only |
| Repository mutation admission | `CoordinationRuntime` with `coordination::store` enforcement | runtime | internal-only |
| Generated Git mutation and recovery | `coordination::git_operation` | runtime/backend | internal-only |
| Git publication execution | `coordination::git_publication` | runtime/backend | internal-only |
| Shared runtime lease, record, and shutdown | `coordination::shared_runtime` | runtime/backend | internal-only |
| Search candidate selection | `coordination::search` | algorithm/backend | internal-only |
| Dashboard snapshot loading | `coordination::dashboard_projection` | algorithm/backend | internal-only |
| Conformance scenario evidence | `tests::conformance` | fixture | test-only |

The public front door in `src/lib.rs`, Cargo features, dependencies, package
version, MSRV, and serialization contracts remain unchanged. Private semantic
types may be added where they prevent cleanup completeness or mutation ambiguity
from being represented as prose.

## P06-S04. Current evidence and root causes

### P06-S04.1. Process cancellation

`coordination::process::execute_with_policy` owns a `tokio::process::Child` and
two spawned drain tasks directly in the caller's future. `kill_on_drop(true)`
kills only the direct child. Dropped Tokio join handles detach their tasks. The
only process-group termination, direct-child reap, terminator reap, and drain
closure path is reached from normal wait or timeout branches. Dropping the
future bypasses that path.

`coordination::shared_runtime::accept_connections` may abort a peer task after
the cooperative shutdown deadline. The abort can drop the service request future
that was awaiting process execution. The falsifiable defect is therefore: after
the awaiting caller is cancelled, an owned descendant in the spawned process
group can remain live and its pipe readers can remain detached.

### P06-S04.2. Git cleanup ambiguity

`generated_git_outcome` and `run_publication_git` convert complete and incomplete
cleanup into words inside ordinary string diagnostics. Generated-commit recovery
then observes `HEAD` once. When it still equals the expected parent, the code
restores the prior worktree and returns `GitFailed`. An unresolved hook or Git
descendant can mutate the repository after that observation. Publication likewise
cannot distinguish a completed timeout cleanup from an unresolved execution when
deciding whether external state is known.

The root cause is loss of a semantic cleanup disposition before mutation
recovery. The recovery boundary consequently cannot preserve evidence or keep
the repository mutation exclusion active for an unresolved mutator.

### P06-S04.3. Runtime-record authority

`read_record` validates path metadata, including a 4 KiB length, and subsequently
calls `fs::read` on the path. The second open can name a replacement object, so
neither the validated identity nor the bound belongs to the bytes that are
deserialized. The lease code provides the working comparison: it opens once,
validates descriptor and path identity, and performs a bounded descriptor read.

Unix validates owner-only mode, but Windows has no owner or ACL check and newly
created files inherit the containing directory's access. Because the record
contains the bearer token and endpoint, accepting an arbitrary configured shared
directory as the authority location can disclose runtime authority. Safe ACL
inspection or creation is not available through this repository's current safe
dependencies, and unsafe Rust or an external command is prohibited. The selected
design therefore establishes a narrower safe Windows capability: shared runtime
files are accepted only beneath the canonical per-user `LOCALAPPDATA` boundary.

### P06-S04.4. Leader cancellation

`LeaderRuntime::drop` requests shutdown and immediately `Box::leak`s the runtime,
lease, and task owner. It never waits for the already-requested shutdown and has
no reaper. Even when all peers subsequently close, the lease remains held for the
embedding process lifetime. The normal `shutdown` path already proves the working
release condition by awaiting the owned task set.

### P06-S04.5. Search page accounting

Search sorts all candidates, determines whether more results exist, retains
`limit + 1`, charges the payload byte budget for that set, materializes that set,
and only then removes the sentinel candidate. The extra candidate is evidence of
truncation, not part of the returned page. Charging it can reject a valid page.

### P06-S04.6. Dashboard hierarchy ordering

Dashboard SQL orders canonical paths as text. Canonical domain codes have a
two-digit minimum but no fixed maximum width, so `I100` sorts before `I99`
lexically even though `HierarchyPath` orders 99 before 100. Current numeric-order
fixtures insert fixed-width values such as `P0001` and `T00001` directly into the
database; the production parser rejects those values as noncanonical. The tests
therefore bypass the invariant they claim to verify.

### P06-S04.7. Completion-inventory testing

`validate_normal_cutover_coverage` compares scenario outcomes with a manually
authored enum inventory and reports drift using project, cycle, and task
identifiers. The scenario assertions are behavioral; the inventory comparison is
suite bookkeeping. Its presence makes test completion, not product behavior, an
oracle.

## P06-S05. Process-execution ownership model

### P06-S05.1. Required model

`coordination::process` owns a private execution supervisor. The supervisor task,
not the awaiting caller, owns the child, process-group identity, direct-child
reap, terminator process, stdout/stderr drains, and final `ProcessOutcome` from
successful spawn through terminal cleanup.

The public crate-private `execute` boundary starts the supervisor and awaits its
result through a cancellation-neutral completion channel. Dropping the awaiting
future drops only that receiver. It does not abort the supervisor and does not
gain an abort handle. The test-only failed-terminator path uses the same ownership
boundary with a different typed execution policy.

If the supervisor itself cannot return an outcome because its task terminates
unexpectedly, the receiver maps that state to a distinct private executor-owner
loss with unproven cleanup. Verification records incomplete cleanup and stops
dependent checks. Every mutating Git caller maps owner loss to the same
fail-closed ambiguity disposition as any other incomplete cleanup; it is never an
ordinary command error.

### P06-S05.2. Drain ownership

Normal cleanup waits for both drain tasks within the cleanup deadline. If they do
not finish, cleanup aborts and joins both tasks before it reports the drain state.
`DrainTasks::drop` aborts any still-owned join handles as a backstop; it does not
serve as the normal success path. A dropped join handle is never the mechanism by
which a reader task is left running.

### P06-S05.3. Observable rules

- A normally completed command preserves existing status and bounded output
  semantics.
- A timed-out command still terminates the owned process group, reaps the direct
  child and terminator, and closes drains within the configured cleanup budget
  when the platform operations succeed.
- Cancelling the awaiting task after the child and descendant exist leaves the
  supervisor active until the same cleanup path reaches a terminal disposition.
- Shared-runtime peer abortion cannot bypass process cleanup merely by dropping
  the request future.
- No production-visible process API is added for testing.

## P06-S06. Git mutation ambiguity model

### P06-S06.1. Typed execution disposition

Generated Git and publication command adapters preserve these private semantic
states through recovery:

| State | Meaning | Recovery authority |
| --- | --- | --- |
| `spawn_failed` | no Git child was created | ordinary failure; no mutation inferred from the command |
| `completed_cleanup` | the command failed or timed out and process cleanup is proven complete | stable external observation may classify the result |
| `incomplete_cleanup` | group termination, reap, or drains are not proven complete | external mutation remains possible; no destructive recovery |
| `owner_lost` | the execution supervisor disappeared without a terminal cleanup report | treated identically to incomplete cleanup for every mutating caller |
| `success` / `non_zero` | command reached an ordinary terminal status | existing success or non-zero handling |

Names are implementation-private; the representation must be a closed enum or
private struct with a closed disposition enum, not a string parser.

### P06-S06.2. Generated commits

When cleanup is incomplete after the canonical commit command:

1. preserve the candidate tree and any prior-tree backup;
2. optionally record the observed `HEAD` only as diagnostic evidence;
3. return an ambiguity error that retains the expected parent, optional observed
   head, candidate path, backup path, and incomplete-cleanup reason;
4. do not call `PreparedTreeSwap::restore` or `finish`;
5. leave the durable generated operation in `prepared`; and
6. retain the repository mutation guard in a named fail-closed owner for the
   unresolved mutation lifetime rather than dropping it on the error path.

Retry observes the preserved evidence first and returns ambiguity. It does not
create another commit and does not remove candidate or backup evidence.
Injected executor-owner loss follows these same rules.

For a complete cleanup, the existing exact-candidate recovery remains valid:
`HEAD` at the expected parent permits restoration, while an advanced `HEAD` must
match the exact candidate commit before the operation advances.

### P06-S06.3. Publication

An incomplete cleanup always yields unknown external outcome. A single matching
or unchanged observation cannot downgrade it to known-no-mutation. Publication
does not consume or retry the attestation as though the command were safely
terminal. The repository mutation exclusion remains retained fail-closed for the
unresolved mutation lifetime. Executor-owner loss has the same result.

Complete cleanup, spawn failure, ordinary non-zero exit, and exact expected-remote
observation retain their existing state-machine rules.

### P06-S06.4. Fail-closed repository admission

Each `CoordinationRuntime` owns one explicit
`Arc<RepositoryMutationAdmissionRegistry>` keyed by canonical repository
directory. Runtime construction passes that authority into its
`CoordinationStore`; every store and service clone in the runtime family shares
the same `Arc`. Git modules receive it through the store. No static, `OnceLock`,
thread-local, or other process-global registry exists. Private direct-store test
construction must supply an explicit registry family rather than silently
creating global coordination. Each repository slot has one private closed state:

| Admission state | Entry behavior |
| --- | --- |
| `available` | atomically transition to `active` and return an owned mutation guard |
| `active` | wait for guard release with the existing asynchronous exclusion semantics |
| `fail_closed` | promptly return the retained typed ambiguity diagnostic without waiting for the active mutex |

The custom mutation guard represents the `active` admission. Ordinary guard drop
returns the slot to `available` and wakes waiters. On `incomplete_cleanup` or
`owner_lost`, the Git boundary consumes the guard into `fail_closed` together
with the operation kind, expected identity, preserved evidence paths or
publication attestation identity, and diagnostic cleanup disposition. This
transition preserves mutation exclusion without leaving repeat callers blocked
on an owned mutex.

Every generated-operation, publication, and other repository-mutating entry on
that runtime family checks the slot before ordinary guard acquisition. A repeated
generated attempt returns the retained generated ambiguity; a repeated
publication or other mutation returns unknown external outcome with the retained
diagnostic. P06 adds no release transition because no safe quiescence proof
exists after an unproven cleanup. A named retained-admission owner keeps the
registry `Arc` alive if its runtime is otherwise dropped. In shared-runtime mode,
leader shutdown treats any fail-closed repository slot as unproven shutdown and
transfers the runtime, lease, task owner, and registry to the fail-closed runtime
owner, so a replacement leader cannot create a new admission family for that
database. Durable generated candidate/backup evidence and durable publication
state remain cross-process recovery evidence. An ordinary error value never owns
or releases this state.

The intended sharing boundary is one explicitly constructed runtime family, not
all independently authored stores in a process. Focused evidence constructs two
store/service handles from one explicit registry family, enters fail-closed state
through one, and proves the other promptly rejects generated, publication, and
other mutation admission. A separately constructed test family is independent
and makes no same-runtime authority claim.

## P06-S07. Runtime-record security model

### P06-S07.1. Descriptor-bound read

Runtime-record reading performs this sequence:

1. inspect the path without following a final symlink;
2. open one read-only descriptor;
3. validate descriptor metadata as a regular, bounded, single-link file;
4. compare descriptor identity with the path identity, using device/inode on
   Unix and volume/file-index plus disk-file information on Windows;
5. read at most `MAX_RECORD_BYTES + 1` from that descriptor;
6. reject the record when the extra byte exists;
7. revalidate descriptor-to-path identity before deserialization; and
8. deserialize only the bounded bytes read from the validated descriptor.

Not-found before a descriptor opens returns absence. After a descriptor opens,
`NotFound` from the final descriptor-to-path identity revalidation also returns
transient absence when the descriptor itself remained a regular, bounded,
single-link file and the bounded bytes are discarded without deserialization;
this is the publication window in which the validated predecessor disappeared
before its replacement was installed. Replacement, identity mismatch,
reparse/symlink, hard-link, special-file, size, malformed-record, permission,
and every other I/O violation remain strict errors and never deserialize
attacker-selected replacement bytes.

### P06-S07.2. Descriptor-bound publication

The temporary record is created with `create_new`, validated through its open
descriptor, written and synced through that descriptor, renamed atomically, and
validated against the final path before publication succeeds. Unix mode remains
owner-only. Existing record replacement does not authorize following a link or
writing through an unvalidated object.

A private `cfg(test)` publication checkpoint can replace the temporary or final
record path after descriptor validation. It exists only to prove that
descriptor/path revalidation rejects the publication without writing through the
replacement or publishing a bearer token at an unvalidated path.

### P06-S07.3. Windows per-user boundary

On Windows, immediately after database normalization and before `RuntimePaths`
is constructed or any sidecar path is inspected, the normalized database path
must be a descendant of a normalized, existing `LOCALAPPDATA` directory. This
precondition therefore precedes follower discovery, record reads, lease I/O, and
record publication. Equality with the directory itself is not a valid database
file path. A missing, non-absolute, nonexistent, or non-ancestor `LOCALAPPDATA`
boundary is an invalid shared-runtime configuration.

This is a capability restriction, not an ACL claim. It prevents a configured
database in a shared directory from becoming the location of bearer-token or
lease authority without introducing unsafe or an unapproved external helper.
Windows tests compile on every platform only where normal conditional compilation
permits; their runtime evidence is obtained on Windows.

## P06-S08. Leader shutdown ownership

Dropping `LeaderRuntime` transfers the runtime, lease, and `SharedTaskSetOwner`
into a private shutdown-reaper future after requesting shutdown. The reaper owns
all three values until `SharedTaskSetOwner::shutdown` finishes.

| Reaper result | Required ownership result |
| --- | --- |
| peer shutdown completes | drop task owner, runtime, then lease; a new leader can acquire |
| peer shutdown is incomplete | transfer runtime, lease, and unresolved tasks to the existing named fail-closed owner |
| repository mutation admission is fail-closed | retain runtime, lease, task owner, registry, and ambiguity evidence |
| reaper task is cancelled or no Tokio runtime is available | retain all resources fail-closed; never release a lease without shutdown evidence |

The reaper's own owner has a `Drop` backstop so cancellation of the reaper cannot
silently release the lease. Successful cancellation of the public leader future
therefore does not imply a permanent leak, while unresolved shutdown still does
not permit overlapping leaders.

Private `cfg(test)` reaper control exposes only observable checkpoints and a
retention sink. Tests can abort the spawned reaper after ownership transfer or
drop a leader on a thread without a Tokio runtime, capture the retained owner,
prove lease reacquisition is excluded, and then release the captured owner for
fixture cleanup. Production always uses the fail-closed retention owner directly.

## P06-S09. Search page budget

Search retains the full candidate collection only long enough to validate stage
one and establish whether `candidate_count > limit`. After canonical sorting it
truncates to exactly `limit` before summing payload bytes and loading headings and
bodies.

The omitted sentinel candidate contributes only to `truncated = true`. It does
not contribute heading bytes, body bytes, materialization work, or returned
matches. An included result that exceeds the aggregate page budget still fails
with `SearchPayloadByteLimitExceeded`.

## P06-S10. Dashboard numeric ordering

### P06-S10.1. Domain authority

`HierarchyPath::parse` and its `Ord` implementation define dashboard hierarchy
order. SQL text collation is not a substitute. Project selection keeps its
existing numeric project ordinal. Within a project:

- entities sort by parsed `HierarchyPath`;
- assignments sort by parsed target `HierarchyPath`, then generation descending;
- dependencies sort by parsed dependency `HierarchyPath`.

Every path loaded into those collections is parsed before it can influence output
order. A stored noncanonical path is corrupt projection data, not a sortable
fixture value. A noncanonical entity, assignment target, or dependency path
returns
`DashboardSnapshotError::Store(CoordinationStoreError::CorruptPlanningData)`
with a diagnostic naming the affected dashboard collection and path role. No
partial `DashboardSnapshot` is returned.

### P06-S10.2. Bounded loading

Existing per-collection and aggregate limits remain unchanged. SQL may retain a
bounded `maximum + 1` set to detect overflow. When overflow is absent, every row
in the successful collection is materialized into a private candidate value,
sorted by the domain key in Rust, and only then inserted into the dashboard
payload and location maps. When overflow is present, the existing first
collection-limit error is returned before any partial snapshot is exposed.

Dependency loading occurs only after the numerically sorted assignment locations
are finalized. Revision ordering remains revision-number descending and is not
changed by this initiative.

The independent lexical `preflight_field_bytes` candidate query is removed.
`snapshot_with_budget_and_control` creates one private `FieldByteBudget` and passes
it into `loading::load_snapshot`. Selection and payload loading charge that budget
exactly when a row has passed its collection limits and parser-backed canonical
selection and is admitted to the snapshot. Workspace, project, entity, revision,
assignment, dependency, finding, verification, Git, generation, and lifecycle
fields are each charged once by their owning loader. The first byte beyond the
budget returns `SnapshotByteBudgetExceeded` inside the same stable read
transaction. No second SQL path chooses a competing field set.

### P06-S10.3. Canonical fixtures

Dashboard fixture helpers generate hierarchy and revision components with the
canonical two-digit minimum and no redundant leading zero. Database identity
strings may remain fixed-width because they are not hierarchy paths.

Focused ordering fixtures cross the width boundary with parser-accepted paths,
including 99 and 100. Each fixture path is passed through the production parser
before insertion or constructed from a parsed domain value. Assertions cover
entities, assignments, and dependencies independently. Field-budget fixtures at
the same width boundary prove that every charged entity, assignment, and
dependency is the one emitted by the canonical loader, including the exact-limit
and first-excess-byte outcomes.

## P06-S11. Behavioral conformance evidence

Remove `NormalCutoverCase`, `NormalCutoverOutcome`,
`REQUIRED_NORMAL_CUTOVER_CASES`, `validate_normal_cutover_coverage`, and their
reexports. Scenario helpers execute their existing product assertions directly
and return only values needed by subsequent behavioral assertions.

The fast boundary invokes the same scenarios in the same logical grouping. It
does not collect case tokens, compare a test inventory, count represented cases,
or mention a project/cycle/task/review/publication identifier. Existing behavioral
assertions must not be weakened to simplify the removal.

## P06-S12. Maintainable module boundaries

No changed production file may accumulate another mixed responsibility to land
these fixes.

- `coordination::process` becomes a directory-backed private module.
  `process/mod.rs` owns the crate-private request, outcome, cleanup-disposition,
  and `execute` front door; `process/execution.rs` owns the cancellation-neutral
  supervisor and child/terminator cleanup state machine;
  `process/stream_capture.rs` owns bounded capture and drain-task lifecycle; and
  `process/platform.rs` owns conditional process-group configuration and
  terminator command construction. Focused tests reside in `process/tests.rs`.
- Private `store/repository_mutation.rs` owns the admission registry, slot state,
  custom guard, retained diagnostic, and notification behavior. `store.rs` holds
  the runtime-supplied registry `Arc` and delegates admission; `runtime.rs`
  constructs one registry for each runtime family.
- `coordination::shared_runtime` becomes a directory-backed private module.
  `shared_runtime/mod.rs` owns role election, top-level serving, and follower
  connection orchestration; `shared_runtime/authority.rs` owns normalized runtime
  paths, identity/generation/secret, lease and record publication, descriptor
  validation, and Windows user-local capability checks; and
  `shared_runtime/leader.rs` owns `LeaderRuntime`, the accept/peer task set,
  shutdown deadlines, reaper, and fail-closed owner. Focused tests reside in
  `shared_runtime/tests.rs`.
- Generated-commit command execution, candidate swap, and exact recovery move to
  private `git_operation/generated_commit.rs`; `git_operation.rs` retains durable
  operation orchestration and journal transitions.
- Publication command execution and its typed external-mutation disposition move
  to private `git_publication/execution.rs`; `git_publication.rs` retains the
  publication and attestation state machine.
- Dashboard candidate decoding and numeric ordering remain in
  `dashboard_projection::loading`; the parent `dashboard_projection::mod` retains
  transaction, deadline, and output-cap orchestration but no longer owns a second
  field-selection query. Fixture generation remains in
  `dashboard_projection::test_support`.
- Test-only failure injection stays behind `cfg(test)` and does not alter the
  production front door.

Each child module exports only the minimum `pub(super)` values needed by its
parent. No new public module or production-visible test hook is allowed. The
decomposition is required even if the behavioral fix could be placed in the
current monolithic file.

## P06-S13. Error and state rules

| Trigger | State/evidence | Observable result |
| --- | --- | --- |
| Awaiting process caller cancelled | supervisor still owns execution | cleanup continues; no detached readers |
| Process supervisor unexpectedly disappears | owner completion channel closes | unproven cleanup; mutating Git enters fail-closed ambiguity |
| Generated Git cleanup incomplete | operation remains prepared; swap evidence retained | ambiguous generated commit error; no restoration |
| Publication cleanup incomplete | attestation remains unresolved | external outcome unknown; no known-no-mutation mark |
| Record path replaced during read | descriptor/path identity differs | invalid record; no deserialization |
| Record exceeds 4 KiB through opened descriptor | bounded read sees extra byte | invalid record |
| Windows database outside user-local boundary | configuration rejected before authority publication | invalid configuration |
| Leader future cancelled and peers close | reaper proves shutdown | record and lease released |
| Leader reaper cannot prove shutdown | fail-closed owner retains state | replacement leader remains excluded |
| Search has one omitted large result | omitted candidate excluded from payload sum | requested page succeeds with `truncated = true` |
| Included search page exceeds budget | included byte sum exceeds bound | payload-limit error |
| Dashboard contains `I99` and `I100` | both parse canonically | `I99` precedes `I100` |
| Dashboard storage contains a noncanonical hierarchy path | entity, assignment, or dependency parse fails | corrupt-planning-data error; no snapshot |
| Conformance suite composition changes | no inventory oracle exists | behavioral tests alone decide pass/fail |

## P06-S14. Test contract

All changed behavior follows RED-GREEN-REFACTOR. A RED test fails because the
current behavior violates the named product invariant, not because a source file,
plan, workflow inventory, or task count differs.

Required focused evidence:

1. a cancellation test waits until a direct child and descendant are observably
   created, cancels the awaiting caller, and then waits with a bounded diagnostic
   deadline until neither remains live in the owned group;
2. drain-task cancellation evidence shows no reader task survives the supervisor's
   terminal cleanup;
3. generated Git incomplete-cleanup and executor-owner-loss injections preserve
   candidate and backup bytes, leave the durable operation prepared, refuse retry,
   and never create another commit;
4. publication incomplete-cleanup and executor-owner-loss injections record
   unknown external outcome and do not consume an attestation as known safe;
5. a runtime-record read checkpoint removes the path only after the descriptor
   and its bytes were validated, then proves final-revalidation `NotFound`
   returns transient absence without deserializing those predecessor bytes; a
   neighboring injected non-`NotFound` final-revalidation I/O error remains
   strict, and replacement or oversized bytes are never accepted;
6. runtime-record publication rejects temporary-path and final-path replacement
   or link races without changing the replacement target or publishing an
   unvalidated bearer token;
7. a Windows-focused test places a candidate record beside a normalized database
   outside `LOCALAPPDATA` and proves rejection before follower connection or any
   runtime sidecar I/O; the Windows machine supplies the runtime result;
8. cancelling a public leader-serving owner permits reacquisition after the
   bounded reaper completes, while an injected unresolved shutdown remains
   fail-closed;
9. reaper cancellation after ownership transfer and leader drop without a Tokio
   runtime each retain runtime authority; bounded lease probes prove
   reacquisition is excluded until the private test retention sink releases the
   captured owner;
10. two store/service handles in one explicit runtime registry family observe the
    same fail-closed repository admission and reject repeat mutations within a
    bounded deadline;
11. a small requested search page succeeds when only its first omitted candidate
   would exceed the payload budget, and still fails when an included candidate
   exceeds the budget;
12. canonical 99/100 entity, assignment, and dependency paths appear in numeric
   order, every inserted hierarchy path is parser accepted, and exact/overflow
   field-byte accounting applies to those same emitted candidates; and
13. direct-storage injections of a noncanonical entity path, assignment target,
    and dependency path each return the specified corrupt-planning-data error
    without a partial snapshot; and
14. the conformance scenarios pass after inventory-token removal with their
    existing behavior assertions intact.

Generated and publication repeat-attempt tests use a bounded diagnostic deadline
to prove the fail-closed admission returns deterministically rather than hanging
behind the retained exclusion. On Windows, a focused process test observes a
direct child and descendant, cancels the awaiting caller, and proves the
supervisor completes tree and drain cleanup through the platform `taskkill` path.

Asynchronous tests wait on a channel, file/state observation, task completion, or
fresh process query with a bounded diagnostic deadline. Arbitrary sleeps are not
evidence unless elapsed time is itself the tested contract.

Tests must not parse Rust source, plan Markdown, planning TSVs, or test manifests;
count test names or workflow steps; or assert planning-project, cycle, task,
review, merge, publication, or plan completion as suite bookkeeping. This
restriction does not remove behavioral assertions of the coordination product's
own lifecycle, including candidate-planning eligibility, task-review gates, Git
publication operations, and their failure states.

## P06-S15. Verification and platform matrix

Local evidence includes the repository-configured formatting, all-target test,
required and advisory lint, comprehensive and stress conformance, release MCP
build, Node behavior, plugin validation, generated-planning verification, and Git
integrity checks wherever their committed applicability requires them. Focused
module tests prove each P06-S14 behavior, and the committed MCP help and path
commands remain smoke evidence. Exact invocations and stage selection belong to
the implementation sequence and current cycle plan rather than this design
contract.

Owned Rust remains free of executable unsafe constructs. Verification and review
exclude the user-owned `tmp/` directory from inspection and mutation.

Windows-specific runtime behavior is a required handoff command set comprising
the focused runtime-authority tests, focused process caller-cancellation and
process-tree cleanup tests, focused leader-cancellation tests, all-target tests,
required Clippy command, and release MCP build on a Windows machine. Local
non-Windows evidence may prove conditional compilation structure and all
platform-independent behavior, but it is not a Windows pass claim. The
implementation must compile under normal conditional compilation without unsafe
Rust. No dependency or tool may be downloaded to simulate Windows.

## P06-S16. Dependencies, artifacts, documentation, and migration

- Dependencies and features: unchanged.
- MSRV: unchanged at Rust 1.97.
- Public API and semver: internal-only; no root API artifact update.
- Database schema and migrations: unchanged.
- Generated artifacts and snapshots: unchanged unless an existing behavior-owned
  JSON assertion changes solely because canonical numeric order is corrected; any
  such delta must be explained and generated through its owning path.
- Public Rust documentation: update `default_database_path` documentation to
  distinguish its environment-path resolution from the shared runtime's Windows
  requirement that the normalized database remain beneath canonical
  `LOCALAPPDATA`.
- Storage documentation: update `docs/storage.md` to state the Windows user-local
  path restriction and to describe `.runtime.json` accurately as ephemeral
  bearer-token authentication/discovery authority that contains no planning data
  and does not replace database or ledger authority.
- README and examples: update any matching path-override or runtime-record
  authority statement found during the owned documentation edit; otherwise
  unchanged.
- Root follow-up: none.
- Unsafe: prohibited in every owned target.

## P06-S17. Initiative acceptance criteria

P06 is complete only when:

1. every state in P06-S13 is represented by typed control flow and focused
   behavior evidence;
2. process cancellation cannot bypass owned process-group and drain cleanup;
3. incomplete Git cleanup preserves ambiguity, candidate/backup evidence, durable
   prepared state, and repository mutation exclusion;
4. runtime records are bounded and descriptor-bound, and Windows shared-runtime
   authority is restricted to the canonical user-local boundary;
5. cancelled leader ownership is reaped after proven shutdown and retained only
   on unproven shutdown;
6. search payload accounting excludes omitted results;
7. dashboard hierarchy output uses parser-backed numeric ordering with canonical
   fixtures;
8. the completion-inventory test gate and planning identifiers are absent from
   conformance behavior tests;
9. all focused and configured local product checks pass on the final implementation.
