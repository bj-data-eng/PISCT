# P05/C04 Intentional Documented Rust Front Door

## 1. Header

- Cycle ID: `P05/C04`
- Owning repository: `surgeist-agent`
- Status: `draft`
- Cycle base: `d87107f21cce1b843ece38b7f2cc67003a182597`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `713801100d40a47167e1e0b1e76f2f25dc6e0e50b538a73ab9e427621714589b`
- Specification sections: QR-2, QR-4, QR-9, QR-11, QR-13.1, QR-13.7,
  QR-13.9, and QR-13.10
- Reviewed sequence: `plans/sequences/p05-quality-remediation.md`
- Sequence revision:
  `1fd0f09ee3f94bd6e4bdbd8339a0a5c733bc8f7e62e3fd9c01deffed94cbb84d`
- Sequence entry: `P05/C04 Intentional Documented Rust Front Door`
- Bounded outcome: the public Rust surface contains only the enumerated runtime,
  service, and operation-discovery items; its opaque message-oriented open errors
  preserve their underlying sources; and every retained public item has complete
  behavior-oriented rustdoc.

## 2. Boundary

### 2.1 Included current evidence

- `src/lib.rs` currently reexports wire request and response models, commit
  validation models, workspace identity models, service construction
  configuration, dashboard metadata, and other implementation types beyond the
  QR-9 front door.
- `CoordinationService::open_memory`, `CoordinationServiceConfig`,
  `ToolHelpRequest`, `ToolHelpView::new`, and service router inspection are public
  even though they are construction, wire, or test-facing implementation
  facilities rather than the retained external contract.
- `CoordinationRuntimeOpenError` and `CoordinationServiceOpenError` already render
  concise messages for agents, but they store only strings. Runtime and service
  conversions call `to_string()`, so `std::error::Error::source` cannot expose the
  address parser, store, dashboard, service, or shared-runtime cause.
- `RUSTDOCFLAGS='-D missing-docs' cargo doc --offline --locked --no-deps` fails at
  the cycle base beginning with missing crate documentation and then the broad
  exported model surface.
- The C03 candidate is published at the cycle base, so the corrected runtime and
  dashboard behavior are stable inputs to this public contract.

### 2.2 Constraints and resolved decisions

- `src/lib.rs` is the sole external front door. It exports exactly
  `CoordinationRuntime`, `CoordinationRuntimeConfig`,
  `CoordinationRuntimeOpenError`, `DEFAULT_DASHBOARD_ADDRESS`,
  `default_database_path`, `CoordinationService`,
  `CoordinationServiceOpenError`, `ToolName`, `ToolNameParseError`, and
  `ToolHelpView`.
- Retained public behavior is exactly
  `CoordinationRuntimeConfig::from_environment`,
  `CoordinationRuntime::serve_stdio`, `CoordinationRuntime::service`,
  `CoordinationRuntime::dashboard_url`,
  `CoordinationService::declared_tool_names`,
  `CoordinationService::describe_tool`, `ToolName::ALL`, `ToolName` display and
  parsing, and the `ToolHelpView` read accessors. Runtime configuration fields and
  all public enum variants required to construct or parse these retained types
  remain documented parts of that contract.
- Service construction, in-memory construction, dashboard metadata, router
  inspection, tool-help request wire input, `ToolHelpView` construction, commit
  validation, workspace identity, and every other current reexport become
  crate-private or private. No alias, compatibility module, or replacement public
  constructor is added.
- Public removal is an intentionally breaking exact source contract, not runtime
  behavior. Its evidence is the final `lib.rs` export inventory, external-crate
  compilation of retained behavior, and strict rustdoc. No test parses Rust source
  or treats symbol inventory as product runtime behavior.
- Both open errors remain opaque public structs with private fields and
  message-oriented `Display`. Each privately stores a final display message and
  an optional boxed `dyn std::error::Error + Send + Sync + 'static` source.
  `Error::source` returns that cause; no public kind, variant, constructor, field,
  compatibility alias, or downcast policy is introduced.
- Address parsing, store opening, dashboard binding/validation, service
  construction, and shared-runtime conversions attach the original error object
  once while preserving the existing readable message. Locally authored
  validation and internal-consistency messages have no source.
- Error evidence observes `Display` and `Error::source`, not private field layout.
  Agent-facing display is exercised at the CLI or owning runtime/service boundary.
- Rustdoc states behavior, invariants, ownership, and error conditions. It does
  not promise private representation, removed paths, or source compatibility.
- No production-visible test seam is added. Existing crate-private construction
  remains available only where production internals or focused tests require it.
- Existing user-owned untracked `tmp/` remains untouched.

### 2.3 Non-goals

- No MCP operation, CLI command, dashboard capability, protocol field, persisted
  state, runtime behavior, error kind, compatibility shim, feature, dependency,
  schema, generated artifact, API generator, task runner, CI workflow, or policy
  mechanism.
- No root facade adaptation, product API generation, artifact refresh, or pointer
  promotion; root owns those actions after the published leaf handoff.
- No C05 lifecycle or MCP responsibility decomposition beyond the narrow
  visibility edits required to establish the public front door.
- No Windows execution claim. The previously recorded Windows process-cleanup
  evidence remains provisional and is handed off unchanged.

## 3. Impacts

- Public API: intentionally breaking; broad model and construction reexports are
  removed, while the ten QR-9.1 items and their named behavior remain public.
- Dependencies/features: unchanged.
- Persisted state/protocol: unchanged.
- Generated artifacts: none in this leaf repository.
- Docs/examples: crate-level and retained-item rustdoc are added or corrected;
  no new example artifact is created.
- MSRV: unchanged at Rust 1.97.
- Root follow-up: the final removed/retained symbol inventory and leaf SHA are
  handed to root for separately owned facade, API-artifact, and gitlink work.
- Unsafe: all repository-owned Rust remains free of `unsafe`.

## 4. Tasks

### P05/C04/T01 Limit The External Crate Surface

- Files/area: `src/lib.rs`, visibility/reexports in `src/coordination/mod.rs`,
  `src/coordination/mcp.rs`, `src/coordination/tool_registry.rs`, and
  `tests/coordination_runtime_contract.rs`.
- Intended behavior: an external crate can use the retained runtime, service, and
  operation-discovery contract, while construction, wire, dashboard metadata,
  commit-validation, workspace-identity, and internal result models are no longer
  externally nameable.
- RED evidence: this is a breaking exact-artifact change rather than new runtime
  behavior. Inspect the cycle-base `lib.rs` inventory to establish that it exceeds
  QR-9.1, and first characterize retained operation discovery and CLI behavior
  through the external integration target. Do not add a source-parsing or
  compile-failure inventory test.
- Acceptance criteria:
  - `src/lib.rs` exports exactly the ten items listed in section 2.2 and no public
    module or compatibility path;
  - the retained methods, enum variants, display/parser contract, and
    `ToolHelpView` accessors remain externally usable;
  - service/runtime internals use crate-private paths without widening a sibling
    or root boundary;
  - in-memory construction and router inspection remain crate-private test or
    implementation facilities, not production-visible test seams;
  - real CLI operation help and the exact compiled operation inventory retain
    their observable meaning; and
  - no test parses source or asserts planning, task, test, or publication state.
- Commands:
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo test --offline --locked coordination::runtime::tests::runtime_exposes_exact_production_inventory_and_one_dashboard_url -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
  - `cargo check --offline --locked --all-targets`
- Dependencies: none.
- Intended commit: `refactor(api): narrow public coordination front door`

### P05/C04/T02 Preserve Causes In Opaque Open Errors

- Files/area: error storage and conversions in `src/coordination/runtime.rs` and
  `src/coordination/mcp.rs`, plus focused owning-module tests.
- Intended behavior: runtime and service open failures retain concise
  agent-readable display text and expose the original typed cause through
  `std::error::Error::source`; locally authored validation failures remain
  readable and source-free.
- RED evidence: trigger an invalid dashboard binding and a non-loopback runtime
  address through the current owning boundaries and show that their error source
  is absent even though display identifies the failure. Separately characterize
  the current display wording before changing storage or conversions.
- Acceptance criteria:
  - both public wrappers have private message and optional boxed-source storage,
    and `Error::source` returns the stored cause;
  - address-parser, store, dashboard-server, service-construction, and
    shared-runtime conversions move the original error object into exactly one
    wrapper rather than flattening it with `to_string()`;
  - local missing-data, canonical-binding, registry-consistency, and similar
    authored validation errors have no fabricated source;
  - wrapper `Display` remains concise and includes the same actionable context
    presented at the CLI, MCP, or runtime boundary;
  - no public kind, variant, constructor, field, alias, or test seam is added; and
  - focused tests assert source type/message availability and rendered behavior,
    never private layout.
- Commands:
  - `cargo test --offline --locked coordination::mcp::tests::invalid_dashboard_binding_preserves_parse_source_and_readable_display -- --exact --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::local_dashboard_validation_error_has_no_source_and_readable_display -- --exact --nocapture`
  - `cargo test --offline --locked coordination::runtime::tests::runtime_dependency_failures_preserve_sources_and_readable_display -- --exact --nocapture`
  - `cargo test --offline --locked coordination::runtime::tests::local_runtime_validation_error_has_no_source_and_readable_display -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C04/T01.
- Intended commit: `fix(api): preserve open error sources`

### P05/C04/T03 Document Every Retained Public Contract

- Files/area: crate documentation in `src/lib.rs`; rustdoc on retained items,
  variants, fields, methods, constants, and errors in
  `src/coordination/runtime.rs`, `src/coordination/mcp.rs`, and
  `src/coordination/tool_registry.rs`; existing external contract test only where
  a documented behavior needs executable evidence.
- Intended behavior: generated crate documentation completely describes the
  retained front door's behavior, invariants, construction, parsing, display,
  error conditions, and operation-discovery access without exposing private
  implementation promises.
- RED evidence: run strict rustdoc at the task base and record its missing-docs
  failure for the retained crate/items; this exact documentation artifact is the
  authority, so no artificial runtime RED is added.
- Acceptance criteria:
  - crate-level documentation names local runtime ownership, service access, and
    operation discovery without documenting excluded product APIs;
  - every retained type, constant, function, field, enum variant, trait behavior,
    and method passes strict missing-documentation compilation;
  - fallible public functions and parsing behavior document their failure
    contract, and opaque errors document display/source behavior without private
    categories;
  - documentation examples, if any, compile offline and use only the retained
    front door;
  - external operation-discovery and CLI tests remain behavioral and passing; and
  - no removed symbol, compatibility promise, later-cycle work, or root-owned API
    artifact is presented as part of the leaf contract.
- Commands:
  - `RUSTDOCFLAGS='-D missing-docs' cargo doc --offline --locked --no-deps`
  - `cargo test --offline --locked --doc`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C04/T02.
- Intended commit: `docs(api): document retained coordination front door`

## 5. Completion

### 5.1 Observable acceptance

- The external crate front door is exactly the ten QR-9.1 items, with only their
  named methods, variants, fields, trait implementations, and accessors public.
- Opaque runtime and service open errors keep their concise agent-readable display
  and expose original parser, storage, dashboard, service, and shared-runtime
  causes; locally authored validation errors have no source.
- Strict missing-documentation compilation and doctests pass for the retained
  front door, while all product behavior and conformance tiers remain green.
- The handoff records the exact retained and removed public symbol inventory,
  breaking classification, final published leaf SHA, and separately owned root
  follow-up without changing root.
- All retained tests obey the P05 testing contract; the user-owned `tmp/` is the
  only worktree residue; and no owned Rust contains `unsafe`.

### 5.2 Final commands

- `cargo fmt --check`
- `cargo test --offline --locked --all-targets`
- `checks/conformance-comprehensive`
- `checks/conformance-stress`
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- `RUSTFLAGS='-Funsafe-code' cargo check --offline --locked --all-targets`
- `RUSTDOCFLAGS='-D missing-docs' cargo doc --offline --locked --no-deps`
- `sh -c 'pattern='\''#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\''; export pattern; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | sort -zu | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'`
- `cargo build --offline --locked --release --bin surgeist-agent-mcp`
- `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`
- `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`
- `checks/node-tests`
- `checks/plugin-validation`
- `git fsck --no-progress`
- `sh -c 'rg -n "interruption_catalog|focused_test_id|InterruptionCatalogRow|every_catalog_row_invokes_its_real_owning_operation|catalog_classification_lookup_is_unique|each_point_owns_atomic_and_replay_predicates" src tests; test "$?" -eq 1'`
- `sh -c 'rg -n "[A-Za-z_][A-Za-z0-9_]*p[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*|\\bp[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*" src tests; test "$?" -eq 1'`
- `sh -c 'rg -n -U --pcre2 "(?:read_to_string|read|include_str!|include_bytes!)\\([\\s\\S]{0,240}?plans/|include_str!\\([^)]*\\.rs|include_bytes!\\([^)]*\\.rs|\\.tsv" src tests; test "$?" -eq 1'`
- `test "$(git branch --show-current)" = main`
- `test "$(git rev-parse HEAD)" = "$(git rev-parse refs/heads/main)"`
- `git rev-parse HEAD`
- `git diff --check`
- `test "$(git status --short)" = "?? tmp/"`

### 5.3 Handoff and blockers

- Publish the reviewed C04 candidate to leaf remote `main`, then hand root the
  retained/removed Rust symbol inventory, breaking classification, immutable leaf
  SHA, and strict-rustdoc evidence for separately owned facade, API-artifact, and
  gitlink follow-up.
- Carry forward the provisional Windows cleanup handoff at its recorded C02 SHA
  and exact owning-platform command; do not claim a local Windows pass. A later
  Windows failure reopens its corresponding executor or dashboard finding.
- No unresolved implementation blocker exists at planning time. Missing cached
  tooling, a required `unsafe` implementation, or an unowned worktree/remote
  conflict is a blocker rather than permission to acquire, bypass, or overwrite.
