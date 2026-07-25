# P01/I09 Sprawl Review

## Scope

- initiative: `P01/I09`
- repository: `/Users/codex/Development/surgeist-agent`
- reviewed SHA: `87253a49367344d539a7dc161aed7f1bef66b7bf`
- reviewer ID: `019f993f-9f6c-7802-a082-c94f76572846`
- result: `COMPLETE`
- prior report:
  `plans/P01-surgeist-agent/P01-I07-sprawl-review.md`

## Inventory

- Rust production and inline tests (`src/`): 16 files, 26,735 lines
- Dashboard and UI assets (`assets/`): 3 files, 3,299 lines
- Node dashboard and widget tests and fixture (`tests/`): 6 files, 1,912
  lines
- Bundled plugin skills and references (`skills/`): 33 files, 4,289 lines
- Agent profiles (`.codex/agents/`): 7 files, 88 lines
- Plugin manifest (`.codex-plugin/`): 1 file, 39 lines
- Cargo manifest, lockfile, and MCP registration: 3 files, 2,827 lines
- Retained plans and reports (`plans/`): 17 files, 4,753 lines
- Repository policy, documentation, and ignore config: 3 files, 518 lines
- Total owned tracked surface: 89 files, 44,460 lines
- Excluded: `target/`, external Cargo dependencies, generated-output roots,
  and vendor roots

## Commands

- `git status --porcelain=v1 && git rev-parse HEAD main origin/main`: passed;
  clean and all refs equal `87253a49367344d539a7dc161aed7f1bef66b7bf`
- `git ls-remote origin refs/heads/main`: passed; published remote `main`
  equals `87253a49367344d539a7dc161aed7f1bef66b7bf`
- `git diff --check 9afd659bf8c1cc560d3a815d974f534bca4f5596..87253a49367344d539a7dc161aed7f1bef66b7bf`:
  passed
- `git diff --name-status 9afd659bf8c1cc560d3a815d974f534bca4f5596..87253a49367344d539a7dc161aed7f1bef66b7bf`:
  inspected both I09-touched files and their direct provider and caller
  surfaces
- `git ls-files | xargs wc -l` and structural `rg` surveys over every owned
  Rust, UI, Node test, plugin, profile, fixture, and tooling surface:
  completed
- `rg -n 'clippy::too_many_lines|#!\[allow\(|#\[allow\('` across owned Rust
  and Clippy configuration: no owned suppression or expectation; no tracked
  configuration changes the 100-line threshold
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F
  clippy::too_many_lines -D warnings`: passed

## Prior Reconciliation

- `plans/P01-surgeist-agent/P01-I07-sprawl-review.md`, opportunity 1:
  `carried`; `src/store.rs` remains the same 9,774-line multi-responsibility
  storage implementation
- `plans/P01-surgeist-agent/P01-I06-sprawl-review.md`, opportunity 1:
  `carried`; P01/I07 carried it forward and reviewed initiative `P01/I08`
  now accepts the exact responsibility split
- `plans/P01-surgeist-agent/P01-I05-sprawl-review.md`, opportunity 1:
  `superseded`; the expanded I06 and I07 storage boundary remains the single
  current opportunity

## Opportunities

### 1. Split TelemetryStore Storage Orchestration Into Private Responsibility Modules

- category: `module boundary`
- maintenance impact: `high`
- confidence: `high`
- locations: `src/store.rs:33-300` schema and shared constants;
  `src/store.rs:308-768` facade, retries, writes, and public reads;
  `src/store.rs:774-996` guarded purge; `src/store.rs:997-2317` command
  preparation and dependency validation; `src/store.rs:2323-3404` projection
  and rebuild; `src/store.rs:3405-5711` read-model and query assembly;
  `src/store.rs:5712-6155` runtime helpers and error rendering; and
  `src/store.rs:6158-9774` inline storage tests
- evidence: Independently changing responsibility clusters remain co-located.
  `src/schema_upgrade.rs` depends on projection exports,
  `src/history_import_store.rs` depends on dependency rebuild, and MCP and
  dashboard consumers use the stable `TelemetryStore` and `StoreError`
  facade. The I09 dashboard-only change does not alter this boundary.
- maintenance risk: Storage changes require navigation across unrelated
  command, purge, projection, read, and test concerns, increasing review cost
  and merge-conflict and drift risk.
- mechanical boundary: Retain `store.rs` as the facade, schema and shared
  constant, retry-shell, runtime-helper, and `StoreError` owner. Move purge,
  command preparation, projection and rebuild, read and query assembly, and
  organized tests into the private modules specified by P01/I08, with narrow
  `pub(super)` interfaces and existing crate-visible reexports.
- preserved behavior: Public Rust exports; MCP routes and schemas; ledger,
  SQL, transaction, retry, projection and replay, purge, hierarchy,
  dependency, compact-read, dashboard, and `StoreError` contracts
- characterization evidence: Preserve existing store, history-import, MCP,
  and dashboard tests; run `cargo test --offline --locked --all-targets`, the
  Node dashboard suite, `cargo fmt --check`, strict Clippy, and
  `git diff --check` before and after the move-only split
- estimated scope: `large`
- suggested grouping: `none`
- prior relation: `carried`;
  `plans/P01-surgeist-agent/P01-I07-sprawl-review.md`, opportunity 1
- disposition: `existing initiative P01/I08`

## Escalations

None.
