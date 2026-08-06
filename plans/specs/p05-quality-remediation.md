# P05 Quality Remediation Specification

## QR-1. Outcome

This project brings `surgeist-agent` to a maintainable, resource-bounded, and
behaviorally tested baseline before further product work proceeds. Completion
means that production paths have explicit resource and failure bounds, dashboard
reads are consistent and bounded, public Rust surfaces preserve actionable
diagnostics and are documented, runtime and Git ownership transitions are
non-destructive and recoverable, repository-relative execution cannot escape its
root, document search is literal and canonically ordered, dashboard projection
evidence is deterministic under ordinary parallel load, and every retained test
supplies behavioral evidence or exercises an exact declared artifact contract.

The owning repository is `surgeist-agent`. The implementation may change Rust
source, Rust and Node tests, existing check configuration and check executables,
and crate-owned documentation needed to describe the corrected behavior. It may
split existing modules and test modules along responsibility boundaries.

## QR-2. Non-goals

- No new product feature, coordination operation, dashboard capability,
  persistence concept, or workflow policy is introduced. The closed verification
  cleanup field required by QR-17 is a corrective evidence field, not a new
  operation or capability; no other protocol field is added.
- Compatibility with any earlier plan or execution sequence is not required.
- Source compatibility for the current public Rust API is not required. The
  resulting public API must be intentional and documented.
- Existing repository layout and naming conventions are not compatibility
  constraints when they conflict with clear ownership or behavioral tests.
- MCP wire compatibility and stored-data migration are not initiative goals.
  Existing MCP operation meaning, CLI behavior, and persisted-state semantics
  remain unchanged unless a requirement below gives an operation a new bounded
  failure result. The public Rust symbol removals enumerated by QR-9 are
  intentionally breaking and are excluded from this preservation rule.
- Root-facade changes, generated product API artifacts, dependency acquisition,
  CI creation, and unrelated cleanup are excluded.

## QR-3. Evidence baseline and current findings

QR-3.1 through QR-3.5 record the source baseline at P05 creation. Their owning
requirements have since been implemented in the current P05 candidate and they
are retained only to explain those requirements; they do not describe remaining
work. QR-3.6 and QR-3.7 record the later findings that reopened P05 before final
completion.

### QR-3.1 External processes

`src/coordination/git_operation.rs` and
`src/coordination/git_publication.rs` invoke Git with unbounded
`std::process::Command::output`. Some invocations occur while a coordination
writer guard or database mutation transaction remains live. A hung child can
therefore retain global write capacity indefinitely, and captured output can
grow without a repository-owned limit. `src/coordination/verification.rs`
already demonstrates bounded child execution, but its implementation is local
to verification checks.

### QR-3.2 Dashboard transport

`src/coordination/dashboard.rs` spawns one task per accepted connection without
an admission bound. Request reading applies a fresh timeout to each read rather
than one request deadline, response writes have no deadline, and the header-size
check can accept bytes beyond the declared 16 KiB limit when the delimiter is
found in the read that crosses the limit.

### QR-3.3 Dashboard projection

`src/coordination/command_boundary.rs` constructs a dashboard snapshot through
multiple independent queries on a plain connection. The result can combine
different database moments. It loads unbounded workspace, project, entity, and
revision collections and performs a dependency query for each assignment. The
HTTP response-size check occurs only after the complete snapshot has been loaded
and serialized.

### QR-3.4 Test evidence and gates

The ordinary locked all-target Cargo test command leaves comprehensive and
stress conformance tests ignored. Node tests bind implicitly to
`target/release/surgeist-agent-mcp`, so a missing or stale build artifact changes
their evidence. Several integration tests assert Rust source strings, function
placement, test inventory, or generated-test source shape instead of behavior.
Many test names begin with historical planning identifiers rather than the
triggering condition and observable outcome. A Windows process-cleanup path has
no platform-executing counterpart to the Unix lifecycle test.

### QR-3.5 Public surface and module ownership

Strict documentation compilation reports hundreds of undocumented public items.
Runtime and service open failures intentionally use private message-oriented
wrappers, but their current `to_string()` conversions discard underlying source
chains. Large modules mix unrelated responsibilities: lifecycle event reduction is concentrated in one
multi-thousand-line file, dashboard projection lives beside command mutation
boundaries, and most of `src/coordination/mcp.rs` is an embedded test corpus.

### QR-3.6 Post-C05 integrity findings

Seven additional current-code defects were confirmed before initiative
completion:

- runtime lease acquisition follows a pre-existing symbolic or hard-link alias
  and truncates the opened file after locking it;
- shared-runtime shutdown aborts only admission while detached authenticated
  sessions can survive lease release;
- a Git commit that updates `HEAD` and then reports an error causes the candidate
  tree to be restored away, making the prepared operation unrecoverable;
- Windows drive-relative paths carry a prefix without being absolute and pass the
  repository-relative path constructor before replacing the join base;
- verification discards process cleanup completeness and continues later checks
  even when descendants may still be alive;
- document-search queries treat `%` and `_` as SQL wildcards instead of literal
  user text; and
- search applies its result limit under lexical SQL path order before reordering
  the truncated rows by typed numeric path order.

### QR-3.7 Dashboard projection timing evidence

Dashboard collection-limit tests call the production snapshot entry point and
therefore couple semantic boundary assertions to its five-second wall-clock
deadline. The maximum-project path executes about nine payload queries for each
selected project, so 512 projects require more than 4,600 payload queries in
addition to preflight and identity selection. Under ordinary parallel suite
contention, exact-limit fixtures intermittently return
`SnapshotDeadlineExceeded` instead of their semantic result.

The two deadline tests also start a 150-millisecond deadline before awaiting the
first controlled checkpoint. If preflight consumes that interval, the projection
exits and drops the checkpoint sender before the test can exercise the intended
post-checkpoint expiry. Four concurrent dashboard-projection module runs
reproduced both exact-limit failures and both pre-checkpoint races; isolated runs
passed. Each fixture uses an independent in-memory database, excluding shared
database locking as the cause.

## QR-4. Global constraints and invariants

1. All repository-authored Rust remains free of `unsafe`; the crate continues to
   forbid unsafe code.
2. No dependency package is added and no software is downloaded or installed.
   The existing Tokio dependency already enables its `process` feature for the
   bounded executor in QR-5. All Cargo commands use `--offline --locked`; a
   cache miss is a tooling blocker rather than permission to fetch.
3. Persistent state remains append-only through the existing ledger and
   rebuildable projection model. Remediation may not bypass event validation,
   idempotency, or transaction classification.
4. No production-visible API is added only to make testing easier.
5. External commands, sockets, tasks, buffers, collections, and waits introduced
   or retained in affected paths have named finite bounds and diagnostic failure
   behavior.
6. Refactoring preserves the real command, validation, transition, event,
   cancellation, recovery, and cleanup paths; a fake may not replace the owned
   behavior under test.
7. Tests name one triggering condition and one observable product outcome.
   Source shape, plan/cycle/test completion, planning state, task inventory,
   TSV contents, and incidental call order are not behavioral evidence.
8. The existing check inventory may add narrowly owned repository-check
   executables for already-owned test tiers and may update the existing Node
   check. No general-purpose task runner, CI workflow, generator, or new policy
   mechanism is created.
9. Rust 1.97 remains the minimum supported compiler. Dependency and feature
   declarations remain unchanged; no crate feature or dependency feature
   changes.

## QR-5. Bounded process execution

### QR-5.1 Shared internal executor

Create a private coordination process module that owns child-process execution
for verification and Git operations. Its input model contains:

- executable and arguments;
- working directory;
- total wall-clock deadline;
- independent stdout and stderr byte limits; and
- an operation label used in diagnostics.

Its outcome distinguishes successful exit, non-zero exit, spawn failure, wait
failure, timeout with complete cleanup, timeout with incomplete cleanup, and
output truncation. Output is drained by cancellable Tokio tasks so a child cannot
block on a full pipe. The tasks retain only the configured byte limit while
continuing to discard excess bytes until exit or cleanup.

On Unix, the executor starts the command in a new process group through the safe
standard-library `CommandExt::process_group` API. Timeout terminates the complete
group through the platform `kill` utility. On Windows, it starts a new process
group through the safe standard-library `CommandExt::creation_flags` API and
terminates the child tree with the platform `taskkill.exe /T /F` utility. These
platform utilities are fixed internal commands with null standard streams and
cannot be selected or parameterized by callers.

One five-second absolute cleanup deadline begins immediately when the execution
deadline expires. Launching and awaiting the fixed platform terminator consumes
at most the first one second of that same budget. If the terminator fails to
spawn, exits unsuccessfully, or does not finish within one second, its direct
child is killed and reaped within the outer cleanup deadline and the outcome is
marked incomplete. The remainder of the five-second budget covers target-child
reap and stdout/stderr drain completion.

At the outer deadline the executor aborts both drain tasks, which drops the local
read pipe handles, kills and reaps any still-running direct child it owns, and
returns timeout with incomplete-cleanup diagnostics; it never waits indefinitely
for a terminator or descendant-held pipe. Captured bytes never exceed the
configured limit plus fixed truncation metadata. Non-UTF-8 output is converted
lossily only at an error-display boundary; raw bounded bytes remain available
internally.

Verification checks retain their existing result classification by translating
the shared outcome. Git callers translate the same outcome into semantic Git
operation or publication errors that identify timeout and truncated diagnostic
output without exposing an unbounded child message.

### QR-5.2 Transaction and writer isolation

No Git subprocess may run while a database transaction is open. External work is
split into three phases:

1. under the repository mutation guard and coordination writer, validate durable
   state and record the operation's executable phase or attempt marker, then
   commit;
2. retain only the repository-specific mutation guard while executing the bounded
   Git command or command sequence; and
3. reacquire the coordination writer, re-read and validate the durable operation
   identity and observed Git state, then record the result in a new transaction.

The durable state machine must make interruption after phase 1 or phase 2
reconcilable by the existing operation identifier. A retry may observe and record
an already-applied Git result, but it may not repeat a non-idempotent effect when
the expected result is already present. Unrelated database writers are not held
for the duration of Git execution.

The repository mutation guard remains held across the external phase so two Git
mutations cannot race within one Git directory. Read-only inspection commands
use the same executor bounds but do not require a database writer.

### QR-5.3 Process defaults

Bounds are private typed constants or validated private value types, not magic
numbers at call sites. Read-only Git inspection has a 30-second deadline, local
Git mutation has a 120-second deadline, and remote publication has a 300-second
deadline. Every invocation captures at most 64 KiB of stdout and 64 KiB of
stderr. Cleanup after any of those execution deadlines has the separate fixed
five-second limit from QR-5.1. These budgets separate local inspection, hook-capable mutation, and
network-capable publication while remaining below the existing repository check
deadlines that invoke them. Tests use shorter injected bounds through
crate-private configuration; production does not expose deadline controls
through the MCP API.

### QR-5.4 Process tests

Focused tests must prove:

- a child exceeding its deadline is killed, reaped, and classified as timed out;
- a child that starts a descendant retaining both output pipes times out with the
  process group/tree terminated and both drain tasks completed within the cleanup
  deadline;
- forced platform-termination failure cannot extend cleanup beyond five seconds
  and returns the incomplete-cleanup classification after dropping pipe readers;
- an injected non-completing terminator is killed at its one-second subdeadline,
  cannot extend the outer cleanup deadline, and returns incomplete cleanup;
- stdout and stderr capture are independently bounded and truncation is reported;
- a non-zero Git exit preserves bounded diagnostic context;
- another coordination writer can complete while a deliberately blocked Git
  subprocess owns only its repository mutation guard;
- interruption after the durable attempt marker and after the external effect is
  reconciled without duplicate mutation; and
- verification result classification remains behaviorally unchanged after the
  executor extraction.

## QR-6. Dashboard transport limits

### QR-6.1 Connection admission

The dashboard service admits at most 32 concurrent connections, matching the
existing shared-runtime connection budget. Admission uses a Tokio semaphore
acquired before spawning request work. When capacity is exhausted, the listener
returns a bounded `503 Service Unavailable` response when possible and closes the
connection; it does not spawn unbounded waiting tasks. A permit is released on
every completion, parse error, timeout, write failure, shutdown, or panic unwind
boundary represented by task drop.

### QR-6.2 Request and response deadlines

One two-second absolute deadline covers the complete request read from accept
through the terminating header delimiter and, for POST, the final declared body
byte. Header completion does not reset or extend it, and progress does not reset
it. One separate two-second absolute deadline covers writing the complete
response. These values preserve the transport's existing per-operation read
budget while correcting its reset semantics and applying the same bound to
writes. Timeout paths close the socket and release the permit. Error responses
use bounded fixed bodies.

The accepted header section, including its delimiter, must be no larger than
16 KiB. The parser checks the discovered delimiter position before accepting a
request and limits each next read to the remaining allowance. A request whose
delimiter ends one byte beyond the bound receives `431 Request Header Fields Too
Large`; exactly-at-limit input proceeds to normal parsing. Request bodies retain
the existing 64 KiB limit and serialized responses retain the existing 1 MiB
limit.

### QR-6.3 Dashboard transport tests

Tests use real loopback sockets and observable responses or connection closure to
prove:

- an exactly-at-limit header is accepted by the size gate and an over-limit
  header is rejected;
- trickled input cannot extend the total request deadline;
- a POST client that completes headers but trickles its declared body cannot
  extend the same request deadline, and its permit is reusable after timeout;
- stalled response consumption reaches the write deadline and releases capacity;
- no more than the configured number of requests enter the handler concurrently;
- saturation produces the bounded overload behavior; and
- capacity is reusable after success, parse failure, timeout, and shutdown.

## QR-7. Consistent and bounded dashboard snapshots

### QR-7.1 Projection module

Move dashboard projection models and queries out of the command-mutation boundary
into a private `dashboard_projection` module owned by the coordination store.
The command boundary calls one projection entry point and contains no dashboard
SQL. This extraction is complete in the current P05 candidate; QR-21 owns only
the remaining decomposition and query-fan-out remediation inside that private
boundary.

### QR-7.2 Read snapshot

The projection entry point opens one deferred read transaction before its first
query and performs every query needed for one response through that transaction.
It commits or rolls back only after the complete in-memory snapshot has been
constructed. Concurrent mutations therefore appear entirely before or entirely
after a response, never partially in it.

One five-second absolute deadline covers transaction start, byte-budget
preflight, all projection queries, row decoding, and snapshot construction.
Progress does not reset it. Expiry returns a typed `SnapshotDeadlineExceeded`
error, drops the read transaction, and becomes a fixed bounded `503 Service
Unavailable` response.

### QR-7.3 Bounds and query shape

The current dashboard remains a status summary rather than gaining pagination.
One response is limited to 32 workspaces, 128 projects per workspace and 512
projects total, 4,096 entities total, 64 document revisions per entity and 8,192
revisions total, 2,048 assignments per project and 4,096 assignments total, 64
dependencies per assignment and 16,384 dependencies total, 100 findings per
project and 1,024 findings total, 20 verification records per project and 1,024
total, 20 Git bases plus 20 Git spans per project and 2,048 Git records total,
and 20 generation records per project and 1,024 total. The per-project history
limits preserve the existing SQL limits; aggregate limits bound multi-project
materialization, and the 32-workspace budget matches runtime admission capacity.

Each collection query requests at most `limit + 1`; observing the extra row
returns a typed `SnapshotLimitExceeded` error naming the collection and limit.
The server converts that error to a bounded `503` response. It must not silently
truncate state and imply completeness.

Before selecting variable-width payload columns, length-only aggregate queries in
the same deferred transaction sum the UTF-8 bytes that the selected snapshot rows
would materialize. The cumulative field-data budget is 768 KiB and includes
identifiers, paths, titles, messages, document revisions, and stored JSON. A sum
above that budget returns `SnapshotByteBudgetExceeded` before payload rows are
loaded. Count limits bound per-row and collection allocation overhead; the field
budget bounds repository-provided bytes.

Snapshot JSON is written through a private `std::io::Write` implementation that
accepts at most the existing 1 MiB output limit. Serialization stops on the first
byte beyond the limit, retains no bytes beyond the cap, and returns
`SnapshotOutputLimitExceeded`; it never calls `serde_json::to_vec` for the whole
snapshot. The dashboard maps byte-budget, output-limit, and deadline errors to
distinct internal diagnostics but the same fixed bounded `503` response.

Assignment dependencies are loaded in one bounded query for the selected
assignments and grouped in memory. Revision paths are bounded per entity rather
than loading the entire revision table. Query-count tests use a narrow
crate-private recorder around the projection query interface only when query
count is the owned bound; behavioral consistency tests use the real Turso store.

### QR-7.4 Snapshot tests

Tests must prove:

- a writer committing between projection reads cannot produce a mixed snapshot;
- each collection's first over-limit record returns the named limit error;
- a projection exceeding the absolute deadline returns the deadline error and
  releases its read transaction;
- one within-row-count record whose payload exceeds 768 KiB fails during the
  length preflight without loading the payload;
- JSON escaping or structural overhead that crosses 1 MiB stops the serializer at
  the cap and returns the output-limit error without a larger allocation;
- assignment dependency loading has a fixed query count independent of assignment
  count within the bound; and
- ordinary fixture data produces the same JSON meaning after module extraction.

## QR-8. Test evidence remediation

### QR-8.1 Inventory disposition

Every retained test is classified as one of:

- behavioral unit test through a crate-private owning boundary;
- behavioral integration test through the public Rust or MCP/HTTP/CLI front door;
- exact-artifact contract test whose authority is a manifest, JSON schema,
  generated artifact, or protocol descriptor consumed as data; or
- unsupported evidence to delete or replace.

No test may parse or inspect a plan, cycle artifact, TSV file, or raw Rust source,
even when that file was previously treated as an exact artifact. No test may
assert that a plan, cycle, task, scenario, test, review, or publication state is
complete, registered, counted, or represented. Exact-artifact tests remain
permitted only for non-plan product manifests, JSON schemas, generated product
artifacts, and protocol descriptors exercised through their consumer.

Tests that inspect Rust source text, require a function or module to exist at a
particular line or file, count scenarios/tests/registrations, parse plan or TSV
fixtures, or assert a planning identifier are unsupported without exception.
They are deleted when another behavioral test already covers the product contract
and replaced with a focused product-boundary behavior test when a gap would
otherwise remain. Production test-fixture loading may retain a non-TSV data format
only when the fixture drives product behavior and the test asserts the resulting
product value, error, state, event, protocol response, or externally visible
effect rather than fixture shape or coverage inventory.

Historical planning prefixes are removed from test function and helper names.
The remaining name states the triggering condition and observable outcome. A
mechanical rename must not alter the test body or its oracle.

### QR-8.2 Conformance tiers

The existing required-check configuration must execute three separately named
Rust test checks:

1. existing `rust-test-all-targets` runs
   `cargo test --offline --locked --all-targets` and therefore executes the fast
   conformance tier with the ordinary Rust suite;
2. new `rust-conformance-comprehensive` invokes the narrowly owned executable
   `checks/conformance-comprehensive`, whose complete command is
   `cargo test --offline --locked --test mcp_conformance comprehensive --
   --ignored --exact --nocapture`; and
3. new `rust-conformance-stress` invokes the narrowly owned executable
   `checks/conformance-stress`, whose complete command is
   `cargo test --offline --locked --test mcp_conformance stress -- --ignored
   --exact --nocapture`.

Both new repository-task checks apply to reviewer and coordinator roles at
`holistic_cycle_review` and `authorized_publication`. Comprehensive has a
600,000 ms timeout, stress has a 300,000 ms timeout, and each has a 1 MiB output
limit. Their distinct check IDs and process results make omission, timeout, and
failure separately observable. Each executable is a fixed two-line shell gate
(`set -eu` plus the exact Cargo command), accepts no caller arguments, and cannot
run an arbitrary command.

The comprehensive and stress cases may remain `#[ignore]` for ordinary developer
latency because the two dedicated check executables invoke them explicitly
during holistic and publication verification. No test is considered covered
merely because its binary compiled.

### QR-8.3 Hermetic Node tests

Node fixtures receive the exact MCP binary path through one explicit environment
variable owned by the test harness. The existing Node check executable first runs
an offline locked release build, resolves the resulting binary, verifies that it
is an executable file produced from the current workspace, exports its absolute
path, and then starts Node tests. Individual tests do not fall back to an implicit
`target/release` path.

A missing variable or missing binary fails with a direct harness diagnostic.
Tests prove the harness rejects a missing and a deliberately invalid binary path.

### QR-8.4 Cross-platform process cleanup

Process-tree cleanup behavior is factored behind the existing platform-specific
runtime implementation. Unix tests retain real process-group evidence. Windows
tests define a Windows-specific lifecycle fixture that observes the owned child
termination and handle cleanup behavior without relying on Unix signals.
Platform-specific tests use conditional compilation only for behavior that
genuinely differs; neither platform records a skipped success for its own path.

The user authorizes provisional closure on the current non-Windows host after the
Windows test contract and implementation receive task and holistic review. This
provisional state is not Windows behavioral evidence. The final leaf handoff must
name the exact Windows test command and final commit for later execution on a
Windows machine; a failure there reopens the finding for correction.

The Windows fixture covers both dashboard/shared-runtime child cleanup and the
QR-5 executor contract: creation of a child tree in a new process group,
`taskkill.exe /T /F` termination, bounded direct-child reap, bounded output-drain
completion, and the incomplete-cleanup result when the termination utility fails.

The exact later Windows command is:

`powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::process::tests::windows_tree_timeout_reaps_child_and_drains_pipes -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::process::tests::windows_failed_terminator_reaps_direct_child_and_reports_incomplete -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::dashboard_transport::tests:: -- --nocapture"`

A process-test failure reopens the executor finding; a dashboard-transport
failure reopens the dashboard finding.

### QR-8.5 Test determinism

All process, socket, file, and environment fixtures are isolated. Asynchronous
tests subscribe before triggering or poll fresh state with a bounded diagnostic
deadline. Arbitrary sleeps are removed unless elapsed time is itself the tested
contract, in which case the interval, tolerance, and reason are explicit.

## QR-9. Public Rust surface and diagnostic errors

### QR-9.1 Front door

The intentional public front door contains exactly these items:

- runtime ownership: `CoordinationRuntime`, `CoordinationRuntimeConfig`,
  `CoordinationRuntimeOpenError`, `DEFAULT_DASHBOARD_ADDRESS`, and
  `default_database_path`;
- MCP service access used by the runtime and development CLI:
  `CoordinationService` and `CoordinationServiceOpenError`; and
- compiled operation discovery used by the development CLI: `ToolName`,
  `ToolNameParseError`, and `ToolHelpView`.

`CoordinationRuntimeConfig::from_environment`,
`CoordinationRuntime::serve_stdio`, `CoordinationRuntime::service`,
`CoordinationRuntime::dashboard_url`, `CoordinationService::declared_tool_names`,
`CoordinationService::describe_tool`, `ToolName::ALL`, its string conversion and
parse implementation, and `ToolHelpView` accessors remain public. Service
construction, dashboard metadata, MCP request/response wire models, commit
validation models, workspace identity models, and every other current reexport
become crate-private or private. In-memory service construction remains a
crate-private test facility.

Every retained item receives complete rustdoc, including error conditions and
invariants. No item is made public to preserve an old source path.

### QR-9.2 Open errors

Retain `CoordinationRuntimeOpenError` and `CoordinationServiceOpenError` as opaque
public structs with private fields. Their public contract is concise,
agent-readable `Display` output plus `std::error::Error`; callers do not branch on
internal construction categories. This preserves the usability of failures
shown directly through Codex, the MCP host, and the development CLI.

Each wrapper stores its final display message and an optional boxed
`dyn Error + Send + Sync + 'static` source. `Error::source` returns that cause
when present. Errors originating at the dashboard-address parser, storage,
dashboard server, service construction, or shared runtime retain their original
cause through one owned conversion instead of flattening it with `to_string()` at
each branch. Locally constructed validation failures retain a message and have no
source. Neither error type exposes a public kind enum, variant, constructor,
field, or compatibility alias.

### QR-9.3 Documentation evidence

`RUSTDOCFLAGS='-D missing-docs' cargo doc --offline --locked --no-deps` must pass.
Documentation describes behavior and invariants rather than repeating field
names. Error tests assert source-chain availability for wrapped failures and
agent-readable display text at the CLI or MCP boundary. They do not assert the
private field layout.

### QR-9.4 Root-owned follow-up

After the leaf source is published, the leaf handoff identifies the removed and
retained Rust symbols and the final leaf commit. Root `surgeist` separately owns
any product API generation, artifact refresh, facade adaptation, and pointer
promotion required by that delta. Those root changes are required follow-up but
remain outside this repository and project implementation range.

## QR-10. Responsibility decomposition

### QR-10.1 Lifecycle reduction

Keep one exhaustive dispatch over the closed event payload enum. Move each event
family's state transition logic into private sibling modules grouped by owned
projection responsibility: hierarchy/documents, assignments/dependencies,
findings/reviews, verification/Git/publication, and lifecycle/generation. Each
family exposes a narrow applicator accepting the transaction, decoded payload,
and required event metadata. Shared validation helpers remain in a small common
module only when used by multiple families.

No module may match only a subset and silently ignore another event family. The
central dispatch remains compiler-exhaustive, and replay/idempotency behavior is
covered through real ledger reconstruction tests.

### QR-10.2 MCP tests

Move the `#[cfg(test)]` corpus out of `src/coordination/mcp.rs` into private test
submodules organized by contract: router/schema, workspace admission, hierarchy
lifecycle, assignment/review, verification/Git, and dashboard/runtime. Production
MCP routing, request conversion, and result conversion remain in bounded source
modules. Test modules may use crate-private helpers but do not make production
items public.

### QR-10.3 Boundary rule

A source module owns one primary reason to change: protocol routing, command
mutation, projection read, event-family reduction, process execution, transport,
or test contract. Files are split when two of those responsibilities coexist.
Facade modules may reexport private siblings but may not accumulate their
implementations again.

## QR-11. Verification matrix

The completed initiative must pass, from a clean working tree based on local
`main`:

- `cargo fmt --check`
- `cargo test --offline --locked --all-targets`
- explicit comprehensive conformance execution
- explicit stress conformance execution
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- `RUSTDOCFLAGS='-D missing-docs' cargo doc --offline --locked --no-deps`
- `cargo build --offline --locked --release --bin surgeist-agent-mcp`
- the existing Node check with its explicit current-workspace binary binding
- the existing plugin-validation check
- `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`
- `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`
- `git fsck --no-progress`
- a repository scan proving no executable unsafe construct exists in owned Rust

Focused RED and GREEN commands are additionally required for every behavior
correction. Platform-specific tests execute on the coordinator host when that
platform is available. The Windows cleanup test follows the explicit provisional
exception in QR-8.4: its absence from the local run is reported in the handoff,
never represented as a local pass, and does not block P05 publication.

## QR-12. Resolved design decisions

1. **One shared bounded process executor.** Reusing a private executor preserves
   identical kill, reap, deadline, and output semantics. Separate Git wrappers
   were rejected because they would duplicate the highest-risk behavior.
2. **Durable external-attempt phases.** Committing intent before external work
   preserves recovery while releasing the database writer. Keeping a transaction
   open with only a timeout was rejected because it would still serialize all
   writers for the full external deadline.
3. **Fail on snapshot overflow.** Silent truncation was rejected because the
   dashboard presents authoritative current state; pagination was rejected as a
   new product capability.
4. **Replace structural tests with behavior.** Maintaining source-shape exceptions
   was rejected because Rust layout is not a declared product artifact.
5. **Narrow the Rust API while retaining agent-readable errors.** Compatibility
   shims were rejected because API compatibility is outside the project outcome;
   public semantic error enums were rejected because Codex agents consume the
   display diagnostic and do not benefit from internal construction categories.
6. **Extend the existing check inventory narrowly.** One fixed executable per
   ignored conformance tier was selected because the current Cargo-check schema
   cannot express integration-test filters or `--ignored`; a general test runner,
   schema expansion, and CI workflow were rejected as broader mechanisms.
7. **Validate the lease object before mutation.** Descriptor/path identity,
   single-link, content, and lock checks preserve the existing file-lock election
   model without following aliases. Blind recreation was rejected because
   unlinking a live locked lease can elect two leaders.
8. **Own peer tasks through shutdown.** One structured task set keeps session
   lifetime subordinate to lease lifetime. Detached peers and lease-generation
   checks on every MCP request were rejected because the former is the defect and
   the latter duplicates ownership policy throughout the service.
9. **Inspect `HEAD` before restoring a failed commit.** Exact effect recognition
   recovers a post-commit failure without repeating Git. Always restoring or
   always accepting a changed `HEAD` was rejected because each destroys evidence
   in one ambiguous branch.
10. **Preserve cleanup as structured verification state.** A closed field retains
    the executor result while existing result classes keep their meaning. A prose
    suffix alone was rejected because policy and replay could not branch on it;
    silently continuing was rejected because descendants may overlap later work.
11. **Sort a bounded complete candidate set.** Typed in-memory ordering under an
    explicit candidate cap preserves canonical path semantics without a schema
    migration. Lexical pre-limit ordering and unbounded materialization were
    rejected because they are respectively incorrect and resource-unsafe.

## QR-13. Initiative acceptance criteria

1. Every process, transport, snapshot, API/error, test-evidence, and module
   ownership requirement in QR-5 through QR-10 has focused observable evidence.
2. No retained test parses a plan, TSV file, or raw source; asserts
   plan/cycle/task/test/review/publication completion; or uses planning identity,
   test inventory, or incidental private layout as a proxy for product behavior.
3. Comprehensive and stress conformance tests execute in the repository's
   holistic and publication check matrix.
4. Git execution cannot hold the global coordination writer or a database
   transaction while a child process runs, and all affected children are bounded,
   killed, and reaped on timeout.
5. Dashboard connections, reads, writes, headers, queries, collections, and
   responses have enforced finite limits with tested failure behavior.
6. One dashboard response is derived from one deferred database snapshot and has
   no assignment-dependency N+1 query pattern.
7. The intentional public Rust API has agent-readable, source-preserving opaque
   open errors and passes strict missing-documentation compilation.
8. Lifecycle reduction, dashboard projection, process execution, MCP production
   routing, and MCP tests reside in modules with one primary reason to change.
9. The complete QR-11 matrix passes with no dependency acquisition and no unsafe
   code.
10. The leaf handoff enumerates the breaking Rust API delta and final source
    revision so the separately owned root API-artifact work can proceed.
11. The handoff identifies the provisionally closed Windows cleanup test, its
    exact owning-platform command, and the rule that a later Windows failure
    reopens the finding.

## QR-14. Shared-runtime ownership integrity

### QR-14.1 Non-destructive lease acquisition

Lease acquisition must never truncate an unvalidated filesystem object. A new
lease is opened only with exclusive creation. An existing lease is inspected
with `symlink_metadata` before opening and must be a regular file with exactly
one hard link. On Unix it must also have no group or other permission bits. After
opening without truncation, platform-owned metadata identifies the descriptor
and the pathname as the same file and again proves a single link before locking.
After the lock is acquired, the identity and link checks repeat immediately
before any write and once more before runtime record publication.

Existing non-empty lease bytes must parse as one canonical runtime generation.
Invalid or oversized content is rejected without mutation. An empty lease may be
claimed only after the same path, descriptor, permission, link, and lock checks;
it contains no user bytes to lose. The acquired descriptor is truncated and
rewritten only after all checks pass. A failed check leaves the lease path,
alias target, runtime record, and database unchanged.

Unix and Windows implementations use their existing standard-library metadata
extensions and the already-declared `winapi-util` target dependency; no new
dependency, `unsafe`, platform command, or public API is introduced. The safe
Windows surfaces expose reparse, file identity, and link metadata but not owner
SID or ACL inspection. On Windows, a runtime directory whose ACL confines writes
to the invoking user is therefore an environmental precondition rather than a
claim validated by this crate. Focused tests create symbolic-link, hard-link,
invalid-content, and path-replacement cases and assert byte preservation for both
ordinary and database-family recovery election paths; Unix additionally tests
the permission-bit rejection.

This local same-user coordination mechanism protects against pre-existing
aliases, accidental replacement, and stable namespace changes observable at its
validation boundaries. Hostile same-user code that races a pathname or creates a
hard link after the final descriptor/path check is outside the security boundary:
portable safe `std` plus the existing dependencies expose no atomic
lock-link-write-publish primitive, and the absolute no-`unsafe`/no-acquisition
constraints prohibit adding one. The runtime directory must therefore be
controlled by the invoking user—Unix through directory ownership/mode and Windows
through the stated ACL precondition—and not concurrently mutated except by
cooperating Surgeist processes. Tests inject replacement before each final
validation boundary; the specification does not claim resistance to an
unobservable mutation after that boundary or to a Windows ACL that violates the
precondition.

### QR-14.2 Session lifetime is bounded by the lease

The leader owns the admission loop and every authenticated peer task as one
structured task set. Ending the stdio owner first closes admission, then signals
every peer, and gives the task set four seconds to finish cooperatively. At four
seconds it aborts every remaining peer and awaits their cancelled joins under the
same absolute five-second shutdown deadline. No peer task is detached and no
service clone survives the owning task set.

The runtime record and lease drop only after the task set is empty. If cancelled
joins have not completed at the five-second boundary, shutdown returns a typed
incomplete-shutdown error while retaining the record and locked lease in a
process-lifetime fail-closed owner; a replacement cannot overlap the unresolved
peer. Normal process exit releases that retained operating-system lock.

Focused real-loopback tests authenticate a normal and a deliberately
non-responsive peer, end the leader owner, and prove the normal peer closes
cooperatively while the non-responsive peer is aborted within five seconds;
only then can a replacement leader acquire the lease and serve requests.
Saturation, invalid-handshake, and normal follower behavior keep their existing
bounds and diagnostics.

## QR-15. Ambiguity-safe generated Git commits

The generated-plan operation treats every commit-command error as potentially
ambiguous until it inspects `HEAD` while the prepared candidate tree and backup
are still intact.

- If `HEAD` remains the expected parent, the Git effect did not occur; restore
  the prior tree and return the bounded Git error.
- If `HEAD` is the exact generated candidate commit, with the expected parent,
  canonical message, candidate tree, and derived assignment span, retain the
  candidate tree and continue the durable `git_committed` checkpoint as a
  successful recovered effect.
- If `HEAD` moved to any other commit, retain both the observed worktree and
  backup evidence, return a typed ambiguous-state error, and perform no
  destructive restore. Retry remains fail-closed under the repository mutation
  guard and may not create a second commit.

The ordinary prepared-state retry continues to recover an exact candidate
already at `HEAD`. A focused Unix test installs a post-commit hook that terminates
its parent Git process after `HEAD` changes, then proves the operation records one
commit, preserves the generated tree, aligns the caller index, and reconciles
idempotently. The unchanged-`HEAD` failure test continues to prove restoration of
the prior tree and unrelated work.

## QR-16. Cross-platform repository-relative confinement

`RepositoryRelativePath` rejects every `Component::Prefix` in addition to root,
parent, and current-directory components. `WorkingDirectory::resolve` returns a
fallible confined path and independently verifies that the joined result remains
under the supplied canonical repository root before process construction.

On Windows, drive-relative (`C:child`), drive-only, UNC, device, and rooted forms
are rejected before any check executable or working directory is resolved. On
Unix, names that are ordinary components under Unix path semantics remain
confined by the resolved-root check. Serialization cannot bypass construction.

A Windows-owned focused test covers drive-relative replacement of the join base
and the other prefixed forms. The final handoff names its exact command and does
not claim a local Windows pass; failure on the owning Windows machine reopens
this finding.

The exact later Windows command is:

`powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::tests::windows_repository_relative_paths_reject_drive_prefixes_and_escape -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::shared_runtime::tests::windows_lease_aliases_preserve_target_bytes -- --exact --nocapture"`

The first test failing reopens repository-relative confinement; the second test
failing reopens lease-object safety.

## QR-17. Verification preserves incomplete cleanup

Private `VerificationCleanupState` owns one closed serialized value:
`not_applicable`, `complete`, or `incomplete`. `CheckResult` carries it in a
`cleanup` field that defaults to `not_applicable` and is omitted from serialized
legacy-compatible results only in that default state. Mapping from the executor
is exhaustive:

| Process outcome | Result class | Cleanup state |
| --- | --- | --- |
| `Success` | `passed` | `not_applicable` |
| `NonZeroExit` | `failed` | `not_applicable` |
| `SpawnFailure` | `spawn_failed` | `not_applicable` |
| `WaitFailure` | `failed` | `complete` only when termination, direct-child reap, and both drains completed; otherwise `incomplete` |
| `OutputFailure` | `failed` | `complete` only under the same four cleanup predicates; otherwise `incomplete` |
| `TimedOut(Complete)` | `timed_out` | `complete` |
| `TimedOut(Incomplete)` | `timed_out` | `incomplete` |

Generated-plan, invalid-working-directory, and rejected-executable results did
not start a process through this boundary and use `not_applicable`.

An incomplete cleanup result remains failed or timed out according to its
existing result class, includes bounded diagnostic detail, and stops execution of
the remaining selected checks regardless of disposition. `VerificationBundle`
adds `omitted_checks`, an ordered list of the remaining check IDs and their
required/advisory dispositions. It is empty and omitted in legacy serialization
when execution completes. `results` remains the completed prefix only; omitted
checks are never synthesized as executions.

Any incomplete cleanup makes `selected_passed=false` and
`required_gate=failed`, including an advisory check after otherwise-passing
required checks. Without incomplete cleanup, an executed required failure remains
`failed`, an omitted required check makes the gate `incomplete`, and the existing
complete-selection rules are unchanged. Compact and structured readback expose
cleanup and omitted checks without platform process internals.

Bundle digests use the legacy framing when every result omits the default cleanup
field and `omitted_checks` is empty. A domain-separated v2 framing includes every
cleanup value and ordered omitted-check pair otherwise. Ledger replay accepts and
recomputes both framings deterministically; it never silently rewrites a stored
legacy bundle.

Focused tests inject a failing terminator into required-then-required and
advisory-then-required verification runs, observe `cleanup=incomplete`, exact
ordered `omitted_checks`, and `required_gate=failed`, and prove the second check
has no process or file effect. Complete cleanup retains the existing timeout
classification and permits the existing sequential policy behavior. A legacy
bundle without either new field deserializes, preserves its original digest, and
rebuilds byte-identically; a v2 bundle persists and replays its cleanup and
omission evidence.

## QR-18. Literal document search

The search query is user text, not a SQL pattern. Backslash (`\`) is the one SQL
escape character. Transformation first replaces each backslash with two
backslashes, then prefixes `%` and `_` with one backslash, and finally surrounds
the value with the two intended containment wildcards. Both draft and revision
predicates use `LIKE ? ESCAPE '\'`.

Search is ASCII-case-insensitive and non-ASCII-codepoint-exact. One private ASCII
lowercasing helper changes only `A` through `Z`; it produces the SQL-bound query
and performs heading/body literal containment for excerpt selection. SQLite
`lower(...)` therefore agrees for ASCII while non-ASCII bytes remain exact. A
result cannot select a heading or body that lacks the normalized literal under
that contract.

Focused real-store tests search separately for `%`, `_`, backslash, mixed ordinary
text, ASCII case variants, and distinct non-ASCII case variants. Each result
contains the requested literal and unrelated sections that match only wildcard
expansion or unsupported Unicode folding are absent.

## QR-19. Canonically ordered bounded document search

SQL no longer applies the caller's page limit under lexical path order. Search is
a two-stage bounded read. A length-only aggregate first computes candidate count
and identity-byte total without returning text. More than 4,096 matches returns
typed `SearchCandidateLimitExceeded`; more than 512 KiB of entity path, revision
path, and section-ID bytes returns typed `SearchCandidateByteLimitExceeded`.
Only after that preflight does stage one select matching identity rows,
match-source flags, and heading/body byte lengths for the selected workspace and
scope; it does not return heading or body text.

Within the candidate budgets, rows are decoded into typed hierarchy, revision,
and section identities, sorted by the existing canonical numeric comparator, and
only then evaluated for the caller's `limit + 1`. Stage two fetches heading/body
text only for that at-most-101-row canonical prefix. A length-only preflight caps
that selected payload at 1 MiB and returns typed
`SearchPayloadByteLimitExceeded` before loading text when exceeded.

The returned page is the canonical prefix and `truncated` means at least one
additional canonically ordered result exists. Database insertion order and
lexical spellings such as `I100` before `I99` have no effect.

Focused real-store tests create two- and three-digit sibling and revision paths
in opposing insertion orders, request a page boundary that distinguishes lexical
from numeric order, and assert the identical canonical prefix. A first-over-budget
fixture proves each candidate row/identity-byte/payload-byte failure without
asserting source shape or inventory. An oversized body proves stage-two preflight
fails before text materialization.

## QR-20. Extended initiative acceptance

1. Under QR-14.1's platform-specific directory preconditions, a pre-existing
   symbolic link, hard link, invalid existing lease, or stable path replacement
   observable at a validation boundary cannot modify its target or publish a
   runtime record; the same-user hostile-race and unverified Windows-ACL
   exclusions are explicit and unchanged.
2. No authenticated shared-runtime session survives leader shutdown or overlaps a
   replacement lease owner.
3. A commit whose command result is ambiguous after `HEAD` changes is recovered
   exactly once without removing its candidate tree; an unexpected `HEAD` move is
   non-destructive and fail-closed.
4. No repository-relative path can replace or escape its canonical root on any
   supported platform.
5. Incomplete process cleanup is structured verification evidence and prevents
   every later selected check from starting.
6. `%`, `_`, and the escape character are literal search text.
7. Bounded search returns the numeric canonical prefix or a typed candidate-budget
   error, never a lexically truncated subset.
8. The complete QR-11 matrix, all focused regression tests, strict documentation,
   the unsafe gates, and the testing-policy prohibition scans pass with only the
   user-owned `tmp/` untracked.
9. Dashboard collection-limit results are independent of scheduler speed, manual
   deadline evidence cannot expire before its intended checkpoint, and selected
   project payload query count is independent of project population.

## QR-21. Deterministic and scalable dashboard projection evidence

The dashboard projection limit tests are correctness tests, not performance or
elapsed-time tests. They do not call an entry point whose five-second production
deadline can replace the expected limit result under unrelated scheduler load.
One private deadline abstraction keeps the production entry point fixed at one
five-second absolute deadline while tests select either a manually advanced
deadline or a non-expiring correctness budget. A separate outer diagnostic bound
may stop a hung test, but it cannot become the returned projection result.

Deadline behavior uses the manual source. A test starts one absolute deadline,
waits for a deterministic projection checkpoint, advances the source beyond that
same deadline, resumes the projection, and observes
`SnapshotDeadlineExceeded`. Progress never creates a new deadline. Transaction
release is proved by a subsequent writer. No correctness or deadline test uses
an arbitrary sleep, a machine-speed assertion, or a subsecond wall-clock race.

The projection also removes selected-project query fan-out. After the bounded
workspace and project identity selection, entities and revisions, assignments,
findings, verification, Git bases and spans, generated operations, and lifecycle
stages are each selected in a fixed number of bounded queries independent of the
number of selected projects. Rows carry typed workspace/project identity, are
grouped in memory without cross-project leakage, and retain the existing numeric
selection order, per-parent and aggregate `limit + 1` checks, byte preflight,
single deferred transaction, JSON meaning, and five-second production deadline.
The private query recorder may assert only this owned fixed-count property; tests
do not inspect SQL text or source layout.

`dashboard_projection` is decomposed along its existing private responsibility:
bounded selection/loading, snapshot models/serialization, and behavioral test
support live in focused child modules. The front door remains private and the
dashboard wire shape, HTTP behavior, public Rust API, dependencies, features,
schema, and product capability remain unchanged.

Focused evidence proves:

- exact-limit and first-excess fixtures return their semantic result with a
  non-expiring correctness budget, including projects and all history families;
- the total payload-query count is identical for one and the maximum selected
  project population, with no per-project query growth;
- manually triggered expiry is absolute, returns the typed deadline error, and
  releases the deferred read transaction;
- four concurrent real-store boundary runs complete with the same exact-limit
  and first-excess results without changing a production deadline; and
- `cargo test --offline --locked --lib` and
  `cargo test --offline --locked --all-targets` each pass three consecutive
  ordinary parallel runs without a dashboard projection timing failure.
