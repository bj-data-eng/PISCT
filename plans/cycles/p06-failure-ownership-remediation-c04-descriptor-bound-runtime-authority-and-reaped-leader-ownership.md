# P06-C04 Descriptor-Bound Runtime Authority And Reaped Leader Ownership

## Header

- Cycle ID: P06-C04
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `87594ca557f9d47cb508f964fab3767eea80eda2`
- Reviewed specification:
  `plans/specs/p06-failure-ownership-remediation.md`
- Specification revision: commit
  `c34cf91e425f830802f249759856dfb926e2df9f`, normalized SHA-256
  `57885690cf8d7729d63df6f2f3a7d49cae0786f1c75ba54aa9625e2b1d147ce4`
- Specification sections: P06-S01, P06-S02, runtime rows in P06-S03,
  P06-S04.3, P06-S04.4, P06-S06.4, P06-S07, P06-S08, shared-runtime
  decomposition in P06-S12, runtime rows in P06-S13, items 5 through 9 plus
  asynchronous rules in P06-S14, P06-S15 through P06-S17.
- Reviewed sequence:
  `plans/sequences/p06-failure-ownership-remediation.md`
- Sequence revision: commit
  `382502c51257475f6c2a157f7a3e768c319929c2`, normalized SHA-256
  `69879e3695f2a5a0be3d96c14eaffefe11078ba8977f3c1ef08a1a5ac92ee99f`
- Sequence entry: P06-C04, Descriptor-bound runtime authority and reaped leader ownership.
- Bounded outcome: runtime records are read and published only through the
  descriptor whose identity and bound were validated; Windows rejects a shared
  runtime database outside canonical `LOCALAPPDATA` before discovery or sidecar
  I/O; cancelling a leader transfers ownership to a bounded reaper that releases
  the runtime and lease only after peer shutdown is proven and repository
  admission remains available.

## Boundary

### Current evidence

- `read_record` validates path metadata and its current length, then reopens the
  pathname through `fs::read`; a replacement between those operations can supply
  bytes from a different or oversized file.
- `RuntimeRecord::publish` creates and writes one temporary descriptor but does
  not bind descriptor identity to the temporary or final pathname before or
  after rename. The shared runtime removes the old record separately before
  publication.
- Database-family classification currently precedes normalization and can inspect
  database sidecars before `RuntimePaths` exists. Windows never validates the
  eventual normalized database against `LOCALAPPDATA`, so an explicit override
  can place database-family, bearer-token, and lease I/O in a shared directory.
- `LeaderRuntime::drop` requests task shutdown and immediately leaks the runtime,
  lease, and task owner. It never reaps successful shutdown, so cancellation
  permanently prevents reacquisition even after peers close.
- C03 published one exact
  `Arc<RepositoryMutationAdmissionRegistry>` per runtime family. The runtime,
  store, service, and dashboard share it, and `CoordinationRuntime` exposes a
  crate-private reference for this cycle; no new registry family is needed.
- `shared_runtime.rs` mixes election, path and record authority, lease identity,
  leader/task ownership, follower transport, and more than thirty focused tests
  in one production file.

### Resolved decisions, constraints, and non-goals

- Convert `coordination::shared_runtime` to a private directory module.
  `mod.rs` owns role election, top-level serving, follower connection and
  transport orchestration, and the shared error front door. `authority.rs` owns
  normalized paths, runtime identity/generation/secret/endpoint, lease and record
  authority, descriptor/path validation, and Windows user-local capability.
  `leader.rs` owns `LeaderRuntime`, peer task ownership, shutdown deadlines,
  shutdown reaping, and the fail-closed owner. Focused tests move to `tests.rs`.
- Runtime record read opens exactly one read descriptor after a no-follow final
  path inspection. Descriptor metadata must prove a regular single-link bounded
  disk file; descriptor and path identity must match before and after a bounded
  `MAX_RECORD_BYTES + 1` read. Deserialization uses only those descriptor bytes.
- Absence is returned before open or when final path revalidation reports
  `NotFound` after the descriptor remained valid; the latter discards its bytes.
  Replacement, link, identity, bound, malformed, permission, and other I/O
  failures remain strict and never supply follower discovery bytes.
- Record publication creates a new temporary descriptor, validates it, writes and
  syncs through it, atomically renames it, then proves the same descriptor is the
  final path. A private `cfg(test)` checkpoint may replace the temporary or final
  path only to prove rejection and target-byte preservation.
- Unix owner-only mode remains required. Windows security is a path capability,
  not an ACL claim: after database normalization and before `RuntimePaths` or any
  database-family/runtime sidecar inspection, the database must be a strict
  descendant of a normalized, existing, absolute `LOCALAPPDATA` directory.
- `default_database_path` still resolves an environment path and may return an
  exact override. Its documentation must state that shared-runtime startup applies
  the stricter Windows user-local precondition after normalization.
- Dropping a leader transfers its runtime, lease, exact C03 registry Arc, and task
  owner into a private reaper owner after shutdown is requested. The reaper owns
  them until task shutdown has a terminal disposition.
- Proven peer shutdown plus available repository admission releases tasks,
  runtime, then lease. Incomplete peer shutdown, repository fail-closed admission,
  reaper cancellation, or absence of a Tokio runtime transfers all resources to
  one named fail-closed owner. That owner has no production release path.
- The reaper owner has a `Drop` backstop. A private `cfg(test)` retention sink can
  capture and later release retained owners only after tests prove lease
  reacquisition is excluded; production retains fail-closed ownership directly.
- Repository admission supplies one read-only aggregate predicate over the exact
  registry Arc. It is true exactly when any canonical-repository slot in that
  runtime family is `fail_closed`; `available` and `active` slots are false. The
  query does not clone, duplicate, move, or release any retained owner/diagnostic
  from C03's `FailClosedAdmissionOwner`.
- Preserve user-owned `tmp/`; do not inspect, edit, stage, or publish it. Use only
  already-installed locked/offline tooling. Surgeist-owned Rust remains free of
  `unsafe`.
- No product feature, public API, dependency, feature, schema, migration,
  generated artifact, root integration, cloud synchronization, remote telemetry,
  new authentication scheme, ACL claim, or compatibility layer is in scope.

## Impacts

- Public API: internal-only. Public signatures and `src/lib.rs` reexports remain
  unchanged; only `default_database_path` documentation is clarified.
- Dependencies/features: unchanged; existing `winapi-util` remains the only
  Windows-target dependency used by runtime authority.
- Generated artifacts/snapshots: unchanged.
- Documentation/examples: update `docs/storage.md` and the public Rust docs for
  `default_database_path`; update README only if its existing shared-runtime path
  or record-authority wording requires the same correction.
- MSRV: unchanged at Rust 1.97.
- Schema/migrations/serialization: unchanged; runtime record schema remains v1.
- Root follow-up/API artifacts: none.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks

### P06-C04-T01. Separate shared-runtime authority, leader, and tests

- Files/area: replace `src/coordination/shared_runtime.rs` with
  `src/coordination/shared_runtime/mod.rs`, `authority.rs`, `leader.rs`, and
  `tests.rs`; minimum `src/coordination/runtime.rs` imports.
- Intended behavior/outcome: establish the reviewed private ownership boundaries
  without changing election, record, lease, transport, peer shutdown, errors, or
  public behavior.
- RED/characterization evidence: this is behavior-preserving decomposition rather
  than a behavior change. Before moving production code, the existing complete
  `coordination::shared_runtime::tests` suite and runtime tests characterize role
  election, lease/record validation, follower authentication, task shutdown, and
  database alias behavior.
- Acceptance criteria:
  - `mod.rs`, `authority.rs`, `leader.rs`, and `tests.rs` own exactly the concerns
    named in the Boundary, with no duplicate monolith or compatibility shim;
  - every child exports only the minimum `pub(super)` items its parent consumes;
  - test helpers and hooks remain private and `cfg(test)` where applicable;
  - existing shared-runtime and runtime behavior passes byte-for-byte/error-for-
    error characterization;
  - no record-security, Windows-boundary, reaper, registry-query, public API,
    dependency, schema, documentation, or unsafe change lands in this task.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::runtime::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: C03's published runtime registry seam is the immutable entry
  state; no task inside C04 precedes this decomposition.
- Intended commit: `refactor(runtime): separate shared authority and leader ownership`

### P06-C04-T02. Bind runtime record reads and publication to descriptors

- Files/area: `src/coordination/shared_runtime/authority.rs`, removal of the
  separate record deletion from `leader.rs`, and focused
  `src/coordination/shared_runtime/tests.rs`.
- Intended behavior/outcome: record acceptance and publication are proven against
  one validated descriptor and its stable path identity, with the 4 KiB bound
  enforced by the descriptor read itself.
- RED evidence:
  - `runtime_record_read_rejects_replacement_after_descriptor_validation` fails
    because current reading reopens the pathname and accepts replacement bytes;
  - `runtime_record_read_rejects_descriptor_bytes_beyond_limit` fails because a
    post-metadata growth can bypass the path-size precheck;
  - `runtime_record_publication_rejects_temporary_and_final_replacement` fails
    because current publication does not revalidate temporary/final identity.
  - `runtime_record_disappearance_during_descriptor_read_is_transient` exposes
    fatal `NotFound`; the neighboring non-`NotFound` strict test lacks its seam.
- Acceptance criteria:
  - no accepted read calls `fs::read(path)` or performs a second byte-source open;
  - Unix descriptor identity uses device/inode and exact single-link metadata;
    Windows identity uses volume/file index plus the existing safe disk-file and
    link information; unsupported platforms fail closed;
  - the descriptor read consumes at most `MAX_RECORD_BYTES + 1`, rejects the extra
    byte, revalidates path identity, and only then deserializes;
  - temporary creation, descriptor validation, serialization, sync, rename, and
    final descriptor/path validation form one publication boundary; that
    primitive also owns safe replacement/removal of an existing final record, and
    `LeaderRuntime` performs no independent record-path mutation;
  - temporary and final replacement fixtures preserve replacement target bytes
    and never publish an unvalidated token; an existing predecessor replaced at
    the removal/rename boundary is also byte-preserved on rejection;
  - final-revalidation `NotFound` after a validated read returns transient absence
    without deserializing predecessor bytes; injected non-`NotFound` I/O remains
    strict, and ordinary absent, valid, malformed, stale, cleanup, and discovery
    behavior remains green;
  - no public API, dependency, schema, Windows-path policy, unrelated leader
    behavior, or unsafe change; the only leader edit removes its independent
    record-path mutation in favor of the authority-owned publication primitive.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_read_rejects_replacement_after_descriptor_validation -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_read_rejects_descriptor_bytes_beyond_limit -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_disappearance_during_descriptor_read_is_transient -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_non_not_found_final_revalidation_error_is_strict -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_publication_rejects_temporary_and_final_replacement -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C04-T01.
- Intended commit: `fix(runtime): bind records to validated descriptors`

### P06-C04-T03. Restrict Windows shared authority to user-local storage

- Files/area: `src/coordination/shared_runtime/authority.rs`, role-election wiring
  in `mod.rs`, `src/coordination/runtime.rs`,
  `src/coordination/shared_runtime/tests.rs`, `docs/storage.md`, and README only if
  matching existing authority wording requires correction.
- Intended behavior/outcome: Windows rejects an out-of-bound database before
  follower discovery or runtime sidecar I/O, while documentation distinguishes
  environment path resolution from shared-runtime authority.
- RED evidence:
  - platform-independent
    `user_local_database_boundary_requires_strict_normalized_descendant` fails
    because no strict-descendant capability exists;
  - Windows-only
    `windows_database_outside_localappdata_is_rejected_before_runtime_sidecar_io`
    fails because election currently inspects adjacent discovery authority first.
- Acceptance criteria:
  - election resolves one normalized candidate database path without inspecting
    database-family or runtime sidecars, validates the Windows boundary, and only
    then performs `database_family::classify`, constructs `RuntimePaths`, or reads
    a record/lease;
  - `LOCALAPPDATA` must be present, absolute, existing, normalized, and an
    ancestor; equality and lexical-prefix-only matches are rejected;
  - an outside database produces `InvalidConfiguration`, creates or changes no
    `.runtime.lock`/`.runtime.json`, attempts no follower authentication, and does
    not open or initialize the database;
  - non-Windows behavior and exact override resolution remain unchanged;
  - public Rust docs state that `default_database_path` resolves a path but shared
    runtime startup enforces the Windows user-local boundary;
  - `docs/storage.md` calls `.runtime.json` ephemeral bearer-token
    authentication/discovery authority with no planning data and leaves the
    database/ledger as coordination authority;
  - the exact Windows verification commands in Completion are recorded but no
    local Windows pass is claimed.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::user_local_database_boundary_requires_strict_normalized_descendant -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::runtime::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  - `cargo doc --offline --locked --no-deps`
- Dependencies: P06-C04-T01 and P06-C04-T02.
- Intended commit: `fix(runtime): restrict Windows shared authority`

### P06-C04-T04. Reap cancelled leaders and retain unresolved authority

- Files/area: `src/coordination/shared_runtime/leader.rs`, role integration in
  `mod.rs`, `src/coordination/store/repository_mutation.rs`,
  `src/coordination/runtime.rs`, and focused `shared_runtime/tests.rs` and registry
  tests.
- Intended behavior/outcome: leader cancellation transfers all authority to a
  reaper; only proven peer shutdown with available repository admission releases
  the lease, and every ambiguous path remains fail-closed.
- RED evidence:
  - `cancelled_leader_future_reaps_and_allows_reacquisition` fails because drop
    permanently leaks ownership after peers close;
  - `incomplete_peer_shutdown_retains_runtime_authority` proves the existing
    fail-closed outcome remains excluded;
  - `cancelled_reaper_retains_runtime_authority` and
    `leader_drop_without_runtime_retains_runtime_authority` fail because no reaper
    owner/backstop or test retention sink exists;
  - `fail_closed_repository_admission_retains_runtime_authority` fails because
    leader shutdown does not inspect the exact C03 registry.
  - `aggregate_fail_closed_state_reports_any_retained_slot_without_moving_evidence`
    fails because the registry has no family-wide retained-state predicate.
- Acceptance criteria:
  - `LeaderRuntime::drop` requests shutdown once and transfers runtime, lease,
    exact registry Arc, and task owner into a reaper owner without blocking;
  - successful peer/task shutdown followed by available admission drops tasks,
    runtime, then lease and permits bounded reacquisition;
  - incomplete tasks, registry fail-closed state, reaper cancellation, and missing
    Tokio runtime each transfer every resource into the named fail-closed owner;
  - the reaper owner's `Drop` backstop prevents lease release when its future is
    aborted or panics;
  - the registry predicate examines every slot in the exact family and is true
    iff at least one is `fail_closed`; active/available-only families return
    false, and querying leaves every retained owner and diagnostic unchanged;
  - leader tests exercise that predicate through the Arc pointer-identical with
    store/service/dashboard ownership, with a fail-closed slot distinct from any
    other available or active slot still forcing reaper retention;
  - private `cfg(test)` controls expose observable transfer checkpoints and a
    retention sink; every retained fixture proves exclusion, then releases its
    captured owner on normal and unwinding paths;
  - authenticated peer cooperative/absolute shutdown, follower behavior, explicit
    shutdown errors, and the C03 fail-closed mutation tests remain green;
  - no public API, dependency, schema, serialization, platform claim, or unsafe
    change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::cancelled_leader_future_reaps_and_allows_reacquisition -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::incomplete_peer_shutdown_retains_runtime_authority -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::cancelled_reaper_retains_runtime_authority -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::leader_drop_without_runtime_retains_runtime_authority -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests::fail_closed_repository_admission_retains_runtime_authority -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::store::repository_mutation::tests::aggregate_fail_closed_state_reports_any_retained_slot_without_moving_evidence -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::shared_runtime::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::store::repository_mutation::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::runtime::tests -- --nocapture`
  - `checks/node-tests`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C04-T01 through P06-C04-T03.
- Intended commit: `fix(runtime): reap cancelled leader ownership`

## Completion

### Observable cycle acceptance

- Runtime record bytes come only from a bounded, identity-stable descriptor and
  publication proves temporary and final descriptor/path identity.
- Windows rejects shared authority outside normalized `LOCALAPPDATA` before any
  discovery, lease, record, or database mutation; only a Windows machine can
  supply the platform runtime verdict.
- Cancelling a leader permits reacquisition after proven shutdown; incomplete
  peers, fail-closed repository admission, reaper cancellation, and missing Tokio
  ownership keep reacquisition excluded.
- Shared-runtime authority, leader ownership, and tests use the reviewed private
  modules with no duplicate monolith or production-visible test hook.
- Storage and public Rust documentation state the exact environment-path and
  runtime-authority boundaries.
- No public API, dependency, feature, schema, serialization, migration, generated
  artifact, root artifact, or unsafe code change exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::shared_runtime::tests -- --nocapture
cargo test --offline --locked --lib coordination::store::repository_mutation::tests -- --nocapture
cargo test --offline --locked --lib coordination::runtime::tests -- --nocapture
cargo test --offline --locked --lib coordination::process::tests -- --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/plugin-validation
git fsck --no-dangling
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

The configured `generated-plans` verification provider applies only at its
declared repository-check publication stage. It is not invoked through the MCP
planning surface prohibited for P06.

Final local evidence also includes an explicit owned-Rust manifest and canonical
unsafe scan, exact cycle-range diff and tracked-file inspection excluding `tmp/`,
and clean task and holistic reviews under the installed Surgeist profiles.

### Windows verification handoff

Run these exact commands from the published C04 candidate on a Windows machine:

```text
cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_read_rejects_replacement_after_descriptor_validation -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_read_rejects_descriptor_bytes_beyond_limit -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::runtime_record_publication_rejects_temporary_and_final_replacement -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::windows_database_outside_localappdata_is_rejected_before_runtime_sidecar_io -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::cancelled_leader_future_reaps_and_allows_reacquisition -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::incomplete_peer_shutdown_retains_runtime_authority -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::cancelled_reaper_retains_runtime_authority -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::leader_drop_without_runtime_retains_runtime_authority -- --exact --nocapture
cargo test --offline --locked --lib coordination::shared_runtime::tests::fail_closed_repository_admission_retains_runtime_authority -- --exact --nocapture
cargo test --offline --locked --lib coordination::process::tests::caller_cancellation_keeps_supervisor_until_child_tree_and_drains_are_clean -- --exact --nocapture
cargo test --offline --locked --lib coordination::process::tests::descendant_held_pipes_finish_cleanup_within_deadline -- --exact --nocapture
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
```

The three focused record commands validate Windows volume/file-index, disk-file,
single-link, bound, and replacement behavior on that platform; local results do
not substitute for them. The local C04 completion report records this handoff and
explicitly leaves Windows runtime compatibility unclaimed until all commands
execute successfully there.

### Handoff

Publish and remotely verify the clean C04 candidate from `main`. Report the
candidate and observed remote-main SHA, descriptor-bound authority result, exact
leader reaper ownership outcomes, the unchanged internal/public/dependency/schema
effects, and the Windows command handoff. P06 is complete after this published
candidate; root integration is not required.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- Unowned repository state overlaps an owned C04 path and cannot be isolated
  safely.
- Safe Rust and the existing dependency surface cannot prove the required
  descriptor identity or fail-closed ownership transition on a supported platform.
