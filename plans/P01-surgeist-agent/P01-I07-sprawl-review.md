# P01/I07 Sprawl Review

## Scope

- initiative: `P01/I07`
- repository: `/Users/codex/Development/surgeist-agent`
- reviewed SHA: `8efbdd2cb86ca37f8ba323321726cc1698dccf08`
- reviewer ID: `019f9778-100a-72f3-92fd-3f03a7f0cb35`
- result: `COMPLETE`
- prior report: `plans/P01-surgeist-agent/P01-I06-sprawl-review.md`

## Inventory

- Rust production and in-module tests (`src/`): 16 files, 26,735 lines
- Node integration tests and fixture (`tests/`): 6 files, 1,889 lines
- Local UI assets (`assets/`): 3 files, 3,294 lines
- Bundled plugin skills and references (`skills/`): 33 files, 4,289 lines
- Agent profiles (`.codex/agents/`): 7 files, 88 lines
- Plugin manifest (`.codex-plugin/`): 1 file, 39 lines
- Manifest and transport lock/config: 3 files, 2,827 lines
- Initiative and historical planning evidence (`plans/`): 14 files, 4,057
  lines
- Repository policy, documentation, and ignore config: 3 files, 518 lines
- Total owned tracked surface: 86 files, 43,736 lines

## Commands

- `git status --porcelain=v1 && git diff --quiet && git diff --cached --quiet && git rev-parse HEAD main origin/main`: passed; clean and all local refs equal `8efbdd2cb86ca37f8ba323321726cc1698dccf08`
- `git ls-files -z | xargs -0 wc -l`: completed full inventory
- `git diff --stat 400e410367332504688c3c76e8c567280d7569e4..8efbdd2cb86ca37f8ba323321726cc1698dccf08`: inspected all 28 initiative-touched files and their direct callers and providers
- `python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/initiatives/P01-I07-checkout-semantics-and-dashboard-navigation.md plans/P01-surgeist-agent/cycles/P01-I07-S01-C01-checkout-semantics-and-dashboard-navigation.md`: passed
- `rg` scan for `clippy::too_many_lines` allowances or expectations in owned
  Rust: no matches; no tracked Clippy configuration changes the default
  100-line threshold
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`: passed

## Prior Reconciliation

- `plans/P01-surgeist-agent/P01-I05-sprawl-review.md`, opportunity 1:
  `superseded`; I06 expanded the same storage boundary with the current purge
  responsibility cluster
- `plans/P01-surgeist-agent/P01-I06-sprawl-review.md`, opportunity 1: `carried`;
  `src/store.rs` remains a 9,774-line module containing facade and retry logic,
  purge, command preparation, projection and rebuild, reads, lookup and error
  rendering, and storage tests

## Opportunities

### 1. Split TelemetryStore Storage Orchestration Into Private Responsibility Modules

- category: `module boundary`
- maintenance impact: `high`
- confidence: `high`
- locations: `src/store.rs:33-300` (schema and shared SQL constants);
  `src/store.rs:308-768` (facade, retries, public writes and reads);
  `src/store.rs:774-996` (workspace purge); `src/store.rs:997-2317` (command
  preparation); `src/store.rs:2323-3404` (projection, replay, and dependency
  audit); `src/store.rs:3405-4215` (read-model assembly);
  `src/store.rs:4216-6157` (queries, domain lookup, and error rendering);
  `src/store.rs:6158-9774` (storage tests)
- evidence: One private module owns independently changing storage concerns.
  The I07 checkout terminology update traverses command execution, payload
  preparation, projection application, queue reads, and tests; the schema 8
  conversion is separately bounded in `src/schema_upgrade.rs`. The existing
  purge transaction and test support remain separate from ordinary command and
  read paths.
- maintenance risk: Storage changes require navigation and review through one
  broad namespace with shared imports and helpers, increasing coupling and
  merge-conflict risk across command semantics, purge, projection replay, and
  query shaping.
- mechanical boundary: Retain `store.rs` as the `TelemetryStore` facade,
  schema and shared constants, retry shells, and `StoreError` owner. Move purge,
  command preparation and domain lookup, projection and rebuild, and read and
  query assembly into private child modules with narrow `pub(super)`
  interfaces; colocate their existing tests without changing SQL, transaction
  ordering, data structures, or calls.
- preserved behavior: Public Rust exports; MCP routes and schemas; ledger and
  idempotency semantics; SQL predicates; transaction and replay behavior; purge
  confirmations, counts, and postconditions; hierarchy eligibility;
  compact-read shapes; and `StoreError` contracts and messages.
- characterization evidence: Preserve existing `src/store.rs`,
  `src/history_import_tests.rs`, MCP, dashboard fixture, UI, routing, and
  schema-upgrade tests; run `cargo test --offline --locked --all-targets`,
  relevant Node tests, and the strict Clippy command before and after a
  move-only split.
- estimated scope: `large`
- suggested grouping: `none`
- prior relation: `carried`;
  `plans/P01-surgeist-agent/P01-I06-sprawl-review.md`, opportunity 1
- disposition: `future initiative candidate`

## Escalations

None.
