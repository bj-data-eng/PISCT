# P01/I06 Sprawl Review

## Scope

- initiative: `P01/I06`
- repository: `/Users/codex/Development/surgeist-agent`
- reviewed SHA: `cb25d60ef1287fe16506f2583f21f3aa305136e8`
- reviewer ID: `019f9674-9d69-7310-848a-b09b4a360056`
- result: `COMPLETE`
- prior report: `plans/P01-surgeist-agent/P01-I05-sprawl-review.md`

## Inventory

- Rust production and in-module tests (`src/`): 15 files, 25,216 lines
- Node integration tests (`tests/`): 2 files, 653 lines
- Local UI assets (`assets/`): 3 files, 3,310 lines
- Bundled plugin skills and references (`skills/`): 32 files, 3,860 lines
- Agent profiles (`.codex/agents/`): 7 files, 88 lines
- Plugin manifest (`.codex-plugin/`): 1 file, 39 lines
- Manifest and transport lock/config: 3 files, 2,827 lines
- Initiative and historical planning evidence (`plans/`): 10 files, 2,774
  lines
- Repository policy and documentation: 3 files, 490 lines
- Total owned tracked surface: 76 files, 39,257 lines

## Commands

- `git status --porcelain=v1; git rev-parse HEAD main origin/main; git ls-remote --exit-code origin refs/heads/main`: clean; HEAD, local main, fetched origin/main, and observed remote main all equal `cb25d60ef1287fe16506f2583f21f3aa305136e8`
- `git ls-files` with `wc -l`: completed full owned-surface inventory; no
  tracked vendor, generated-output, or build-cache root
- `git diff --name-status 5081828e21c8ec9a375bccf755d7539adcf8d732..cb25d60ef1287fe16506f2583f21f3aa305136e8`: inspected all 10 I06-touched files and their callers/providers
- `! rg -n 'clippy::too_many_lines|allow\s*\(.*too_many_lines|expect\s*\(.*too_many_lines' src`: passed; no owned-source allowance or expectation exists
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`: passed

## Prior Reconciliation

- `plans/P01-surgeist-agent/P01-I05-sprawl-review.md`, opportunity 1:
  `changed`; `src/store.rs` grew from 8,849 to 9,735 lines and I06 added a
  separately bounded purge transaction plus focused characterization tests,
  increasing the independently changing responsibility clusters in the same
  module

## Opportunities

### 1. Split TelemetryStore Storage Orchestration Into Private Responsibility Modules

- category: `module boundary`
- maintenance impact: `high`
- confidence: `high`
- locations: `src/store.rs:33-300` (schema and shared storage constants);
  `src/store.rs:320-767` (store facade and public operations);
  `src/store.rs:769-994` (guarded workspace purge);
  `src/store.rs:996-2317` (command preparation and event subjects);
  `src/store.rs:2318-3379` (projection application, replay, and audit);
  `src/store.rs:3380-4216` (read-model assembly); `src/store.rs:4217-6132`
  (query helpers, domain lookup, and error rendering); `src/store.rs:6133-9735`
  (storage characterization tests)
- evidence: One 9,735-line module owns schema initialization, ordinary command
  execution, the new destructive administrative purge path, projection replay,
  query/read assembly, domain lookups, error presentation, and all storage
  tests. I06 added 922 lines to this file, including the purge transaction at
  `src/store.rs:508-563`, purge helpers at `src/store.rs:769-994`, and seven
  purge tests at `src/store.rs:9464-9735`; these concerns have different change
  drivers from ordinary event commands and projection reads.
- maintenance risk: Changes to purge semantics, command validation, projection
  replay, or read shaping require navigation and review through one broad
  private namespace with shared imports and helpers, increasing accidental
  coupling and merge-conflict risk.
- mechanical boundary: Retain `store.rs` as the `TelemetryStore` facade, schema
  owner, retry shells, and `StoreError` owner. Move purge, command
  preparation/domain lookup, projection/rebuild, and read/query assembly into
  private child modules with narrow `pub(super)` interfaces; colocate each
  moved concern's existing tests. Preserve SQL text, transaction ordering, data
  structures, and call order.
- preserved behavior: Public Rust exports; MCP route and response schemas;
  ledger and transaction semantics; purge confirmation, counts, and
  postcondition; SQL predicates; projection rebuild behavior; hierarchy
  eligibility; and all `StoreError` contracts and messages.
- characterization evidence: Preserve the existing `src/store.rs` storage and
  purge tests, `src/history_import_tests.rs`, MCP purge tests, and Node tests;
  run `cargo test --offline --locked --all-targets`,
  `node --test tests/dashboard-routing.test.cjs tests/widget_bridge.test.mjs`,
  and the strict Clippy command before and after a move-only split.
- estimated scope: `large`
- suggested grouping: `none`
- prior relation: `changed`;
  `plans/P01-surgeist-agent/P01-I05-sprawl-review.md`, opportunity 1
- disposition: `future initiative candidate`

## Escalations

None.
