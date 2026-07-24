# P01/I05 Sprawl Review

## Scope

- initiative: `P01/I05`
- repository: `/Users/codex/Development/surgeist-agent`
- reviewed SHA: `6509c6f5faf5bdd6b42ceaaa433ef1d5bd0c7f75`
- reviewer ID: `019f931f-96c0-7680-bea7-465c517afba5`
- result: `COMPLETE`
- prior report: `none`

## Inventory

- Rust production and in-module tests (`src/`): 15 files, 23,639 lines
- Node integration tests (`tests/`): 2 files, 653 lines
- Local UI assets (`assets/`): 3 files, 3,310 lines
- Bundled plugin skills and references (`skills/`): 32 files, 3,831 lines
- Agent profiles (`.codex/`): 7 files, 88 lines
- Plugin manifest (`.codex-plugin/`): 1 file, 39 lines
- Manifest and transport lock/config: 3 files, 2,827 lines
- Initiative and historical planning evidence (`plans/`): 6 files, 1,929 lines
- Repository policy and documentation: 3 files, 455 lines
- Total owned tracked surface: 72 files, 36,771 lines

## Commands

- `git status --porcelain=v1; git rev-parse HEAD main origin/main; git ls-remote --exit-code origin refs/heads/main`: clean; all four SHA observations equal `6509c6f5faf5bdd6b42ceaaa433ef1d5bd0c7f75`
- `git diff --name-only eabd3913802326761e12eeb3acbeefb7a418130a..6509c6f5faf5bdd6b42ceaaa433ef1d5bd0c7f75`: inspected the initiative's 17 touched owned files
- `git ls-files` and `wc -l`: completed full tracked owned-surface inventory
- `! rg -n 'clippy::too_many_lines' src`: passed; no owned-source allowance or expectation exists
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`: passed

## Prior Reconciliation

None.

## Opportunities

### 1. Split Storage Orchestration Into Responsibility Modules

- category: `module boundary`
- maintenance impact: `high`
- confidence: `high`
- locations: `src/store.rs:294-684` (store facade and public operations); `src/store.rs:687-2008` (event-subject and command-payload preparation); `src/store.rs:2009-3071` (ledger projection, replay, and projection audit); `src/store.rs:3072-5378` (read-model assembly and query loading); `src/store.rs:5379-5808` (storage utilities and error rendering); `src/store.rs:5811-8849` (storage characterization tests)
- evidence: One 8,849-line module owns five independently changing concerns. `TelemetryStore::execute` at `src/store.rs:374-482` coordinates command preparation and projection application; the public reads call separately bounded queue, coordination, review, and timeline builders at `src/store.rs:488-595`; replay and projection repair begin at `src/store.rs:2907`; error rendering is isolated at `src/store.rs:5441-5808`. The I05 cycle modified this file heavily while adding compact-read behavior, demonstrating that unrelated MCP/read work must navigate the same storage implementation.
- maintenance risk: Future changes to command semantics, projection replay, or read shaping require editing and reviewing a single broad private namespace with shared imports and helpers, increasing accidental coupling and merge-conflict risk.
- mechanical boundary: Retain `store.rs` as the `TelemetryStore` facade and shared error/types owner. Move command preparation, projection/rebuild, and read-model/query assembly into private child modules with explicit narrow `pub(super)` interfaces; retain SQL, transaction order, event payloads, and data structures unchanged.
- preserved behavior: Public Rust exports, MCP routes and response shapes, event ordering, transaction boundaries, SQL semantics, projection rebuild behavior, hierarchy eligibility, and all `StoreError` messages and contracts.
- characterization evidence: Preserve the existing `src/store.rs` storage, replay, and read tests and `src/history_import_tests.rs`; run `cargo test --offline --locked --all-targets`, the two Node tests, and the strict Clippy command before and after a move-only split.
- estimated scope: `large`
- suggested grouping: `none`
- prior relation: `new`; reference `none`
- disposition: `future initiative candidate`

## Escalations

None.
