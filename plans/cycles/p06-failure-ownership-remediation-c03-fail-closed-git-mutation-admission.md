# P06-C03 Fail-Closed Git Mutation Admission

## Header

- Cycle ID: P06-C03
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `3833acdbf1bb0287cf90cf00f1dac60e1aeb12b1`
- Reviewed specification:
  `plans/specs/p06-failure-ownership-remediation.md`
- Specification revision: commit
  `a826336f6d7b85ab06eb50cfca51128c0e8aab69`, normalized SHA-256
  `059494abdf5b3202aa9cc3fe70f09e223c37fef8fd53831f153b479b088023f8`
- Specification sections: P06-S01, P06-S02, repository/Git rows in P06-S03,
  P06-S04.2, P06-S06, store and Git decomposition in P06-S12, Git/admission
  rows in P06-S13, items 3, 4, and 10 plus asynchronous rules in P06-S14,
  P06-S15 through P06-S17.
- Reviewed sequence:
  `plans/sequences/p06-failure-ownership-remediation.md`
- Sequence revision: commit
  `a204d84f4dc8e97106cad4ddafbc16241d44868f`, normalized SHA-256
  `b6d3f2880f287c251e5a547972e05e512246cde8d58655c606624eeb6195473c`
- Sequence entry: P06-C03, Fail-closed Git mutation admission and ambiguity.
- Bounded outcome: one explicit runtime-family admission registry promptly
  excludes every repository mutation after incomplete cleanup or executor owner
  loss; generated commits preserve candidate/backup ambiguity and durable
  prepared state, publication preserves unknown external outcome and unresolved
  attestation, and Git command/recovery responsibilities use the reviewed private
  modules.

## Boundary

### Current evidence

- `CoordinationStore` constructs a separate
  `Arc<Mutex<BTreeMap<String, Arc<Mutex<()>>>>>` for each independently opened
  store. Its `OwnedMutexGuard<()>` can serialize active work but cannot retain a
  typed fail-closed diagnostic or promptly reject a sibling handle.
- `CoordinationRuntime` is the natural family construction boundary: its store is
  cloned into the dashboard and `CoordinationService`, but no explicit repository
  admission authority is currently supplied.
- Generated Git converts complete/incomplete timeout cleanup and executor owner
  loss to `GitFailed(String)`. `apply_and_commit` restores `PreparedTreeSwap` on
  every command error, then one `HEAD` observation can authorize more restoration.
- Publication converts incomplete cleanup and owner loss to a timeout-class error,
  then can observe unchanged external state and classify known-no-mutation. Its
  durable operation and attestation state do not retain the ambiguity.
- Generated prepare/advance/reconcile/cancel, generated assignment recording, and
  publication prepare/advance/reconcile all acquire the current repository mutex.

### Resolved decisions, constraints, and non-goals

- `CoordinationRuntime` constructs exactly one
  `Arc<RepositoryMutationAdmissionRegistry>` and supplies it to its store; every
  dashboard, service, and store clone in that runtime family shares the same Arc.
  Direct tests explicitly choose a family. No static, `OnceLock`, thread-local, or
  implicit process-global registry is allowed.
- A canonical repository-directory slot has closed states `available`, `active`,
  and `fail_closed`. Active callers retain existing async waiting. Fail-closed
  callers return the retained typed diagnostic promptly without waiting.
- `RepositoryMutationGuard::fail_closed` consumes the active guard. The slot's
  named `FailClosedAdmissionOwner` contains an Arc back to its own explicit
  registry, forming an intentional per-family retention cycle; no ordinary error
  owns or releases this state. The owner also holds the sole retained mutation
  evidence; returned errors are independent diagnostic copies. A private
  `cfg(test)` RAII release guard breaks fixture retention on every completed or
  unwinding test path and is absent from production compilation.
- Retained diagnostics are a closed private enum, not strings: generated evidence
  carries cleanup disposition, expected parent, optional observed HEAD, candidate
  and backup paths; publication evidence carries cleanup disposition, operation
  and attestation digests/identity, expected object, and bounded reason; other
  mutation rejection retains the originating typed evidence.
- Generated incomplete cleanup or owner loss never calls swap `restore` or
  `finish`; durable state remains `prepared`. Complete-cleanup exact-candidate
  recovery remains unchanged.
- Publication incomplete cleanup or owner loss bypasses external re-observation,
  leaves the operation `prepared` and attestation unresolved/`consuming`, and
  returns unknown external outcome. Complete cleanup and ordinary terminal states
  retain existing reconciliation rules.
- P06-C04 owns shared-runtime lease/runtime retention and must receive this exact
  registry family; C03 does not modify runtime records, leader reaping, or
  shared-runtime module boundaries.
- Tests inject typed Git execution dispositions behind `cfg(test)` and traverse
  the production command/recovery boundary. They use channels, durable-state
  reads, bounded process/retry deadlines, and byte comparisons—not sleeps, source
  parsing, or planning/test inventory assertions.
- Preserve user-owned `tmp/`; do not inspect, edit, stage, or publish it. Use only
  locked/offline tooling. Owned Rust remains free of `unsafe`.

## Impacts

- Public API: internal-only; no `src/lib.rs` reexport or semver change.
- Dependencies/features: unchanged.
- Generated artifacts/snapshots: unchanged.
- Documentation/examples: unchanged in this cycle.
- MSRV: unchanged at Rust 1.97.
- Schema/migrations/serialization: unchanged; existing durable states remain.
- Root follow-up/API artifacts: none.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks

### P06-C03-T01. Introduce explicit runtime-family repository admission

- Files/area: replace `src/coordination/store.rs` with
  `src/coordination/store/mod.rs` and
  `src/coordination/store/repository_mutation.rs`; `src/coordination/runtime.rs`;
  direct store/runtime fixtures and minimum constructor callers.
- Intended behavior/outcome: replace the per-store mutex map with one explicit
  runtime-family registry whose custom guard provides available/active/fail-closed
  admission, typed retained evidence, waiter notification, and per-family retained
  ownership.
- RED evidence:
  - `coordination::store::repository_mutation::tests::registry_transitions_and_retains_fail_closed_evidence`
    cannot be expressed by the current mutex map and a sibling acquisition waits
    instead of promptly returning retained evidence;
  - `coordination::store::repository_mutation::tests::explicit_registry_families_are_independent`
    demonstrates the required sharing boundary without a global fallback.
- Acceptance criteria:
  - runtime construction creates one registry before opening the store and every
    family clone receives the same Arc;
  - ordinary guard drop returns `active` to `available` and wakes waiters;
  - consuming a guard into `fail_closed` stores a closed typed diagnostic and
    subsequent acquisition returns it within a bounded deadline;
  - `FailClosedAdmissionOwner` creates only a per-family self-retention cycle;
    production has no release path, while a `cfg(test)` fixture-release guard
    breaks it on drop;
  - every focused fixture that enters `fail_closed` installs that release guard
    before transition, proves retained state first, and leaves no retained family
    after the test returns or unwinds;
  - explicit independently constructed families do not share slots or state;
  - store responsibility is separated without duplicate monolith, compatibility
    shim, public API, dependency, schema, serialization, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::store::repository_mutation::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::runtime::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: none inside C03.
- Intended commit: `refactor(store): introduce runtime mutation admission family`

### P06-C03-T02. Preserve generated command cleanup as a typed disposition

- Files/area: convert `src/coordination/git_operation.rs` to
  `src/coordination/git_operation/mod.rs`; add
  `src/coordination/git_operation/generated_commit.rs`; generated-command focused
  tests and minimum parent wiring.
- Intended behavior/outcome: separate generated commit command/swap/exact recovery
  from durable orchestration and preserve spawn, terminal, complete-cleanup,
  incomplete-cleanup, and owner-loss states in a closed private disposition.
- RED evidence:
  `coordination::git_operation::generated_commit::tests::incomplete_cleanup_and_owner_loss_remain_typed`
  fails because both inputs currently become ordinary `GitFailed` diagnostics.
- Acceptance criteria:
  - `generated_commit.rs` owns command execution, `PreparedTreeSwap`, exact
    candidate verification, and recovery decisions; the parent owns durable
    orchestration and journal transitions;
  - no string parsing reconstructs cleanup state;
  - test-only incomplete and owner-loss injections traverse the same generated
    command boundary as production;
  - spawn failure, nonzero, success, complete cleanup, exact-candidate recovery,
    output bounds, and diagnostics retain current behavior;
  - no durable-state, admission, public API, dependency, or unsafe change lands in
    this task.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::git_operation::generated_commit::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::git_generated_operation_tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C03-T01 supplies the guard type but T02 does not retain it yet.
- Intended commit: `refactor(git): separate generated commit execution`

### P06-C03-T03. Preserve generated ambiguity and fail-close its repository

- Files/area: `src/coordination/git_operation/mod.rs`, `generated_commit.rs`,
  `src/coordination/store/repository_mutation.rs`, and
  `src/coordination/git_generated_operation_tests.rs`.
- Intended behavior/outcome: incomplete cleanup and owner loss preserve the
  generated tree/backup, durable prepared operation, typed ambiguity, and
  repository exclusion without restoration, finish, retry, or another commit.
- RED evidence:
  - `incomplete_cleanup_preserves_generated_candidate_and_fail_closes_retry`;
  - `owner_loss_preserves_generated_candidate_and_fail_closes_retry`;
  current code restores the old tree, drops its guard, returns ordinary failure,
  and permits another attempt.
- Acceptance criteria:
  - each injection optionally observes HEAD only for diagnostic evidence, never
    as restoration authority;
  - candidate and backup bytes remain exact; consuming the swap and mutation
    guard transfers the sole retained evidence into the registry's
    `FailClosedAdmissionOwner`, while the returned `GeneratedCommitAmbiguity` is
    an independent closed diagnostic copy and durable state stays `prepared`;
  - the consumed guard installs generated fail-closed evidence containing expected
    parent, optional observed HEAD, both paths, disposition, and bounded reason;
  - a bounded repeat returns the retained ambiguity promptly, writes no journal
    transition, creates no commit, and changes no evidence bytes;
  - dropping the first returned ambiguity error does not release admission or
    alter candidate/backup bytes; the repeat still returns the retained copy;
  - each fail-closed fixture uses T01's private RAII release guard after all
    retained-state assertions;
  - complete-cleanup unchanged-HEAD restoration and exact advanced-HEAD recovery
    remain green.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::git_generated_operation_tests::incomplete_cleanup_preserves_generated_candidate_and_fail_closes_retry -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::git_generated_operation_tests::owner_loss_preserves_generated_candidate_and_fail_closes_retry -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::git_generated_operation_tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C03-T01 and P06-C03-T02.
- Intended commit: `fix(git): retain ambiguous generated mutation`

### P06-C03-T04. Preserve publication ambiguity and fail-close its repository

- Files/area: convert `src/coordination/git_publication.rs` to
  `src/coordination/git_publication/mod.rs`; add
  `src/coordination/git_publication/execution.rs`; admission integration and
  `src/coordination/git_publication_tests.rs`.
- Intended behavior/outcome: preserve typed publication execution disposition;
  incomplete cleanup and owner loss return unknown external outcome, retain
  unresolved attestation/durable state, and fail-close admission without a
  post-failure external observation.
- RED evidence:
  - `incomplete_cleanup_leaves_publication_unknown_and_attestation_unresolved`;
  - `owner_loss_leaves_publication_unknown_and_attestation_unresolved`;
  current code can downgrade an unchanged observation to known-no-mutation and
  release repository exclusion.
- Acceptance criteria:
  - `execution.rs` owns command execution and typed external-mutation disposition;
    the parent retains operation/attestation state transitions;
  - incomplete cleanup and owner loss bypass external observation, leave the
    operation `prepared` and attestation unresolved/`consuming`, return
    `ExternalOutcomeUnknown`, and consume the guard into publication fail-closed
    evidence with operation/attestation identity and expected object;
  - bounded repeat publication returns retained unknown outcome promptly without
    consuming/retrying attestation or writing another transition;
  - dropping the first returned error does not release admission, and each
    fail-closed fixture uses T01's private RAII release guard after assertions;
  - spawn failure, ordinary nonzero, complete cleanup, exact expected-remote
    observation, interruption recovery, and one-use attestation behavior remain
    green;
  - no public API, dependency, schema, serialization, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::git_publication_tests::incomplete_cleanup_leaves_publication_unknown_and_attestation_unresolved -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::git_publication_tests::owner_loss_leaves_publication_unknown_and_attestation_unresolved -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::git_publication::execution::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::git_publication_tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C03-T01 through P06-C03-T03.
- Intended commit: `fix(git): retain ambiguous publication mutation`

### P06-C03-T05. Enforce fail-closed admission across the runtime family

- Files/area: every repository-mutation entry in
  `src/coordination/git_operation/mod.rs`, `src/coordination/git_publication/mod.rs`,
  `src/coordination/git_store.rs`; `src/coordination/runtime.rs`,
  `src/coordination/mcp.rs`, and focused store/service/Git tests only as needed.
- Intended behavior/outcome: every generated, publication, assignment-recording,
  reconcile, cancel, and other guarded mutation checks the shared slot before
  ordinary acquisition; sibling handles promptly receive retained ambiguity.
- RED evidence:
  `coordination::git_tests::runtime_family_rejects_every_mutation_after_fail_closed_admission`
  constructs a direct store and service from one family, enters fail-closed state
  through one handle, and currently lets another handle wait or mutate.
- Acceptance criteria:
  - every existing `repository_mutation_guard` call site uses the custom admission
    result and has an explicit retained-diagnostic mapping;
  - generated repeats return `AmbiguousGeneratedCommit`; publication and other
    mutations return `ExternalOutcomeUnknown` without blocking;
  - two store/service handles in one family observe the same fail-closed slot
    within a bounded deadline and perform no Git, journal, attestation, or
    filesystem mutation;
  - ordinary active exclusion still waits and wakes on guard drop;
  - a separately constructed explicit family remains independent and available;
  - every fail-closed integration fixture uses T01's private RAII release guard so
    retained test families are broken after assertions or unwinding;
  - C04 can query and carry the exact registry Arc; no fresh family is silently
    constructed inside a clone, dashboard, service, or shared-runtime seam.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::git_tests::runtime_family_rejects_every_mutation_after_fail_closed_admission -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::store::repository_mutation::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::git_generated_operation_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::git_publication_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::git_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::runtime::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C03-T01 through P06-C03-T04.
- Intended commit: `fix(git): fail close unresolved repository mutations`

## Completion

### Observable cycle acceptance

- Generated incomplete cleanup and owner loss preserve candidate/backup evidence,
  durable prepared state, typed ambiguity, and repository exclusion without
  restoration or another commit.
- Publication incomplete cleanup and owner loss preserve unknown external outcome,
  unresolved attestation, durable prepared state, and repository exclusion without
  downgrade through external observation.
- Every repository-mutating entry in one explicit runtime family promptly rejects
  after fail-closed transition; an independent family remains independent.
- Store, generated-command, and publication-command responsibilities use the
  reviewed private modules with no duplicate monolith or global coordination.
- No public API, dependency, feature, schema, serialization, generated artifact,
  documentation, root artifact, or unsafe code change exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::store::repository_mutation::tests -- --nocapture
cargo test --offline --locked --lib coordination::git_operation::generated_commit::tests -- --nocapture
cargo test --offline --locked --lib coordination::git_generated_operation_tests -- --nocapture
cargo test --offline --locked --lib coordination::git_publication::execution::tests -- --nocapture
cargo test --offline --locked --lib coordination::git_publication_tests -- --nocapture
cargo test --offline --locked --lib coordination::git_tests -- --nocapture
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

The configured `generated-plans` verification provider applies at its declared
publication stage as repository-check evidence only; it has no planning authority
for P06 and is not invoked through the prohibited MCP planning surface.

Final evidence also includes an explicit owned-Rust manifest and unsafe scan,
exact cycle-range diff and tracked-file inspection excluding `tmp/`, and clean
task and holistic reviews under the installed Surgeist profiles.

### Handoff

Publish the reviewed C03 candidate from `main`, read back the authority remote,
and provide its verified SHA, exact shared registry Arc construction path, and
retained fail-closed state/diagnostic to P06-C04. C04 must transfer that existing
registry with shared-runtime ownership; it must not create a replacement family.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- Unowned repository state overlaps an owned C03 path and cannot be isolated
  safely.
