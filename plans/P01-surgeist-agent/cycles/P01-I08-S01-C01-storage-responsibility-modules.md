# P01-I08-S01-C01 Storage Responsibility Modules

## 1 Header

- Cycle ID: `P01/I08/S01/C01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Status: in_progress
- Cycle base: `c00ce7afe38bd43dbd6ad3b68ec47155195005fb`
- Rebase evidence: P01/I09 completed after the original I08 planning commits
  and before any I08 implementation began; no worker source change or
  unintegrated task commit existed.
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I08-storage-responsibility-modules.md`
- Specification revision: `P01/I08/V01`,
  `sha256:814f39f3d36e865b4cebae69e9b64c9b9cca7edf2c957e9564807ac39f3e7383`
- Specification clauses: `1` through `12`
- Implementation sequence: no sequence document; this is the initiative's
  single cycle in one repository. Telemetry sequence `P01/I08/S01` will bind
  to `P01/I08/V01`.
- Bounded outcome: replace the monolithic private store implementation and
  inline test module with responsibility-oriented child modules while
  preserving every observable storage contract.

## 2 Boundary

- Implement only the private module split, narrow internal reexports, imports,
  and test organization required by `P01/I08/V01`.
- Preserve the public `crate::store` boundary, schema-eight DDL, SQL text and
  parameter order, transaction and retry behavior, command/event payloads,
  projection/replay, hierarchy, dependency, checkout, Git attribution,
  coordination, purge, read, and error behavior.
- Keep `src/store.rs` as the facade, schema/shared-constant owner, retry-shell
  owner, store-wide runtime-helper owner, and error owner.
- Use private `purge`, `command`, `projection`, `read`, and `tests` modules
  exactly as bounded by specification clauses `5` and `6`.
- Preserve existing test function names and assertions. Split shared
  test-support only when it has more than one behavioral consumer.
- Do not open or migrate the installed coordination database. Tests use only
  their existing in-memory or disposable stores.
- Add no behavior, dependency, feature, public API, schema, migration,
  compatibility layer, abstraction framework, dashboard, README, skill,
  profile, root, sibling, CI, hook, or generator change.
- Keep every function below 100 lines without lint suppression and all
  Surgeist-owned Rust free of executable `unsafe`.
- Existing planning files and unrelated repository content are
  coordinator-owned and remain untouched by implementation workers.
- The authority remote is `origin`, its URL is
  `https://github.com/bj-data-eng/surgeist-agent.git`, and local `main`,
  `origin/main`, and the cycle base agree before implementation.

## 3 Impacts

| Concern | Cycle impact |
| --- | --- |
| Rust public API | Unchanged; existing public exports and crate-visible store paths remain exact |
| MCP, compact reads, dashboard, widget | Unchanged |
| Turso schema and persistence | Unchanged schema `8`; no installed-database access |
| Ledger, projection, and replay | Unchanged event, transaction, row, ordering, rebuild, and diagnostic semantics |
| Dependencies and features | Unchanged |
| Generated artifacts | None |
| Documentation and examples | Only canonical P01/I08 planning and review evidence |
| MSRV | Preserve Rust `1.97` |
| Root follow-up | None |
| Safety | No executable `unsafe`; strict Clippy including `too_many_lines` remains warning-free |
| SemVer | Anticipated patch; final classification follows the fresh initiative sprawl review |

## 4 Tasks

### 4.1 T01 Isolate Purge And Projection Responsibilities

- Telemetry path: `P01/I08/S01/C01/T01`
- Files and area:
  - `src/store.rs`
  - `src/store/purge.rs`
  - `src/store/projection.rs`
- Intended outcome:
  - Move guarded-purge implementation into `store::purge`.
  - Move event projection, replay, entity/task row application, and dependency
    audit/rebuild into `store::projection`.
  - Keep purge retry and transaction shells in `TelemetryStore`.
  - Preserve `apply_projection`, `audit_dependency_projection`, and
    `rebuild_dependency_closure` at their current `crate::store` paths.
  - Add only the narrow visibility required by the facade, sibling modules,
    existing internal consumers, and characterization tests.
  - Do not move command preparation, read/query assembly, error rendering, or
    inline tests in this task.
- RED and characterization evidence:
  - At the task base, run the existing store tests filtered by
    `workspace_purge_`, `projection_`, `dependency_`, and
    `seventeen_concurrent_workspace_writes_are_retained`; all must pass before
    movement.
  - Record the structural RED that purge and projection functions remain in
    `src/store.rs` and the target child modules do not exist.
  - After movement, rerun the identical focused tests before the full task
    command set.
- Acceptance:
  - Purge and projection functions have one owner matching specification
    clauses `5.2` and `5.4`.
  - The facade retains transaction ownership and existing crate-visible paths.
  - SQL, event dispatch, row write order, rebuild/audit behavior, corruption
    diagnostics, and rollback behavior are unchanged.
  - No duplicate implementation remains in `src/store.rs`.
  - Every changed function remains below 100 lines without suppression.
- Commands:
  - `cargo test --offline --locked --lib workspace_purge_`
  - `cargo test --offline --locked --lib projection_`
  - `cargo test --offline --locked --lib dependency_`
  - `cargo test --offline --locked --lib seventeen_concurrent_workspace_writes_are_retained`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: none.
- Intended commit: `refactor(store): isolate purge and projection logic`

### 4.2 T02 Separate Command And Read Responsibilities

- Telemetry path: `P01/I08/S01/C01/T02`
- Files and area:
  - `src/store.rs`
  - `src/store/command.rs`
  - `src/store/read.rs`
  - narrow import or reexport adjustments in existing
    `src/history_import_store.rs`, `src/schema_upgrade.rs`, `src/dashboard.rs`,
    or `src/mcp.rs` only if required to preserve an existing path
- Intended outcome:
  - Move event-subject resolution, command-payload preparation, hierarchy/task
    assembly, and dependency validation into `store::command`.
  - Move queue, coordination, review, timeline, row loading, hierarchy path
    resolution, state validation, ready-task selection, and scalar/query
    helpers into `store::read`.
  - Keep schema, `TelemetryStore` facade methods, retry shells, store-wide
    runtime helpers, and `StoreError` in `src/store.rs`.
  - Resolve sibling dependencies through narrow `pub(super)` items or
    genuinely store-wide facade primitives.
  - Do not add a trait, query builder, repository abstraction, cache,
    intermediate command model, or duplicate validation path.
  - Do not reorganize inline store tests in this task.
- RED and characterization evidence:
  - At the task base, run existing tests filtered by
    `same_command_id_`, `stale_same_workspace_writer_is_rejected`,
    `cyclic_task_dependencies_are_rejected`, `entity_path_`,
    `archived_`, `review_commits_`, `git_commit_`, `coordination_`,
    `checkout_semantics_`, `workspace_cursor_`, and `workspace_reads_`; all
    must pass before movement.
  - Record the structural RED that command preparation and read/query
    functions remain in `src/store.rs` and the target child modules do not
    exist.
  - After movement, rerun the identical focused tests before the full task
    command set.
- Acceptance:
  - Command and read/query functions have one owner matching specification
    clauses `5.3` and `5.5`.
  - `src/store.rs` contains no residual command-specific or read-model
    implementation beyond facade methods and store-wide primitives.
  - Public and crate-internal consumers compile without a new public module or
    changed path.
  - Every invariant in specification clause `7` remains covered and passing.
  - Imports and visibility are narrow; no duplicate or circular responsibility
    is introduced.
- Commands:
  - `cargo test --offline --locked --lib store::tests`
  - `cargo test --offline --locked --all-targets`
  - `node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs tests/widget_bridge.test.mjs tests/dashboard-fixture-lifecycle.test.mjs`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: `T01`.
- Intended commit: `refactor(store): separate command and read responsibilities`

### 4.3 T03 Organize Store Characterization By Responsibility

- Telemetry path: `P01/I08/S01/C01/T03`
- Files and area:
  - `src/store.rs`
  - `src/store/tests/mod.rs`
  - `src/store/tests/support.rs`
  - responsibility-oriented files under `src/store/tests/` for hierarchy and
    revisions, Git attribution, coordination and handoffs, checkout and
    dependencies, projection and replay, workspace reads, and purge
- Intended outcome:
  - Replace the inline `store::tests` body with private test module
    registration.
  - Move shared fixture construction and assertions to `support.rs` only when
    more than one behavioral module consumes them.
  - Group each existing test with the responsibility whose observable contract
    it characterizes.
  - Preserve all existing test function names, scenarios, assertions, async
    behavior, and front-door execution.
  - Keep test-only helpers out of production visibility and avoid broad
    `super::*` imports where focused imports are practical.
  - Do not change production behavior or redesign fixture semantics.
- RED and characterization evidence:
  - At the task base, `cargo test --offline --locked --lib store::tests` must
    pass and the exact leaf test-name inventory is recorded.
  - Record the structural RED that the 3,600-line inline test module remains in
    `src/store.rs` and `src/store/tests/` does not exist.
  - After movement, compare the leaf test-name inventory and rerun the same
    filtered store suite; no test may disappear.
- Acceptance:
  - Store tests are organized exactly by specification clause `5.6`.
  - The pre/post leaf test-name sets are identical and all assertions remain.
  - Shared support has multiple real consumers; single-use helpers remain
    local.
  - No production item gains visibility solely for test movement when a
    test-only child placement can preserve access.
  - `src/store.rs` no longer contains the inline test implementation.
- Commands:
  - `cargo test --offline --locked --lib store::tests -- --list`
  - `cargo test --offline --locked --lib store::tests`
  - `cargo test --offline --locked --all-targets`
  - `node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs tests/widget_bridge.test.mjs tests/dashboard-fixture-lifecycle.test.mjs`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: `T02`.
- Intended commit: `test(store): organize storage characterization`

## 5 Completion

Cycle acceptance:

1. Every initiative acceptance criterion in `P01/I08/V01` applicable before
   version closure is proven against source, tests, and exact Git ranges.
2. Each task has one logical commit, exact coordination-plane attribution, and
   an independent clean task review.
3. The exact cycle range contains only P01/I08 planning, private store
   organization, tests, and review-driven corrections.
4. The complete cycle receives a clean independent holistic review.
5. Local `main`, `origin/main`, and observed remote `main` agree after
   publication.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs tests/widget_bridge.test.mjs tests/dashboard-fixture-lifecycle.test.mjs
node tests/dashboard-fixture.mjs verify
cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/initiatives/P01-I08-storage-responsibility-modules.md plans/P01-surgeist-agent/cycles/P01-I08-S01-C01-storage-responsibility-modules.md
git diff --check
```

Final structural evidence:

- `src/store.rs` contains only the responsibility set in specification clause
  `5.1`;
- private production child modules match clauses `5.2` through `5.5`;
- store characterization files match clause `5.6`;
- no owned source contains a `clippy::too_many_lines` allowance or expectation;
  and
- no installed coordination database was opened by implementation or review.

Required handoff:

- Publish the reviewed cycle candidate on the authority remote's `main`.
- Retain a fresh whole-crate P01/I08 sprawl review against that published SHA.
- Apply and publish the version-only patch closure after the sprawl review.

Unresolved blockers: none.
