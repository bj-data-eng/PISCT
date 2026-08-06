# P06-C01 Canonical Selection and Behavioral Evidence

## Header

- Cycle ID: P06-C01
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `29e571959f81caa162d2f70035efea031174ef88`
- Reviewed specification:
  `plans/specs/p06-failure-ownership-remediation.md`
- Specification revision: commit
  `a826336f6d7b85ab06eb50cfca51128c0e8aab69`, normalized SHA-256
  `059494abdf5b3202aa9cc3fe70f09e223c37fef8fd53831f153b479b088023f8`
- Specification sections: P06-S01, P06-S02, applicable P06-S03 rows,
  P06-S04.5 through P06-S04.7, P06-S09 through P06-S11, applicable dashboard
  boundaries in P06-S12, applicable rows in P06-S13, selection/dashboard/
  conformance evidence in P06-S14, and P06-S15 through P06-S17.
- Reviewed sequence:
  `plans/sequences/p06-failure-ownership-remediation.md`
- Sequence revision: commit
  `a204d84f4dc8e97106cad4ddafbc16241d44868f`, normalized SHA-256
  `b6d3f2880f287c251e5a547972e05e512246cde8d58655c606624eeb6195473c`
- Sequence entry: P06-C01, Canonical bounded selection and behavioral evidence.
- Bounded outcome: returned search results alone consume the page payload budget;
  dashboard loading and field-byte accounting use one parser-backed numeric
  selection with canonical and corrupt-path evidence; conformance retains its
  product assertions without completion-inventory tokens or planning identifiers.

## Boundary

### Current evidence

- `search_documents` sorts the complete candidate union, retains `limit + 1`,
  charges and loads that entire set, then truncates the returned matches.
- `dashboard_projection::preflight_field_bytes` independently selects entity,
  assignment, and dependency rows with lexical SQL ordering before
  `loading::load_snapshot` performs its own lexical selection.
- `dashboard_projection::loading` emits stored hierarchy strings without parsing
  entity, assignment target, and dependency paths at the ordering boundary.
- Dashboard fixture helpers use fixed-width hierarchy components such as
  `P0001`, `I00001`, and `T00001`, which `HierarchyPath::parse` rejects.
- Conformance wraps behavioral scenario results in `NormalCutoverOutcome` and
  compares them with an authored `NormalCutoverCase` inventory whose failure text
  contains planning identifiers.

### Resolved decisions and constraints

- Search establishes `truncated` from the full canonical candidate count, then
  truncates to exactly the requested limit before payload-byte summation or text
  materialization.
- Dashboard removes the independent field-selection preflight. One
  `FieldByteBudget` is charged only as parser-accepted, collection-bounded rows are
  admitted to the snapshot by the canonical loader.
- Entity, assignment target, and dependency ordering uses parsed
  `HierarchyPath`; invalid stored paths return the specified wrapped
  `CorruptPlanningData` error and no snapshot.
- Collection overflow remains a collection-limit error before field charging of
  an invalid partial collection.
- Fixture identity strings may remain fixed-width; hierarchy and revision paths
  may not.
- Existing direct product assertions remain. Only suite-completion tokens,
  inventory comparison, planning identifiers, and now-unused wrappers are
  removed.
- Tests do not parse source or planning artifacts, count test/workflow inventory,
  or assert planning completion. Query-count assertions remain only where bounded
  database interaction is the behavior under test.
- Preserve user-owned `tmp/`; do not inspect, edit, stage, or publish it.
- Use only already-present locked/offline tooling. Owned Rust remains free of
  `unsafe`.

## Impacts

- Public API: internal-only; no `src/lib.rs` or semver change.
- Dependencies/features: unchanged.
- Generated artifacts/snapshots: none expected. A behavior-owned JSON assertion
  may change only to reflect canonical numeric order and must be explained.
- Documentation/examples: unchanged in this cycle.
- MSRV: unchanged at Rust 1.97.
- Root follow-up/API artifacts: none.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks

### P06-C01-T01. Charge only returned search results

- Files/area: `src/coordination/search.rs`,
  `src/coordination/document_tests.rs`.
- Intended behavior/outcome: preserve full-union canonical ordering and
  truncation evidence, but select exactly `limit` candidates before page payload
  accounting and materialization. An oversized omitted candidate cannot reject a
  valid page; any included byte beyond the page cap still rejects it.
- RED evidence: add
  `coordination::document_tests::search_payload_budget_excludes_first_omitted_candidate`;
  with the current `limit + 1` accounting it returns
  `SearchPayloadByteLimitExceeded` instead of one match with `truncated = true`.
  Retain or rename the included-payload boundary test so it fails if the cap is
  disabled.
- Acceptance criteria:
  - the omitted-candidate regression returns only the requested canonical match
    and reports truncation;
  - the omitted candidate is not materialized;
  - the first included byte beyond the aggregate page cap returns
    `SearchPayloadByteLimitExceeded`;
  - existing literal, identity, count, complete-union ordering, and three-digit
    pagination behavior remains green.
- Exact commands:
  - `cargo test --offline --locked coordination::document_tests::search_payload_budget_excludes_first_omitted_candidate -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests::search_payload_bytes_fail_before_text_materialization -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests:: -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: none inside C01.
- Intended commit: `fix(search): budget returned document matches`

### P06-C01-T02. Unify canonical dashboard selection and field budgeting

- Files/area: `src/coordination/dashboard_projection/mod.rs`,
  `src/coordination/dashboard_projection/loading.rs`,
  `src/coordination/dashboard_projection/test_support.rs`,
  `src/coordination/dashboard_projection/tests.rs`; minimum parent wiring only.
- Intended behavior/outcome: remove the competing lexical field preflight; make
  one loader-owned field budget cover exactly the parser-accepted rows selected
  for output; numerically order entities, assignments, and dependencies; reject
  stored noncanonical hierarchy paths; replace all affected noncanonical fixtures
  and assertions.
- RED evidence:
  - canonical 99/100 entity, assignment, and dependency fixtures show lexical
    output order before the fix;
  - a width-boundary field fixture shows the independent preflight and emitted
    candidate basis disagree;
  - direct-storage noncanonical entity, assignment target, and dependency paths
    are emitted instead of returning wrapped corrupt-planning-data errors.
- Acceptance criteria:
  - one `FieldByteBudget` accounts for every selected snapshot field exactly once
    inside the stable read transaction;
  - collection limits are validated before field charging for an invalid partial
    collection;
  - exact, first-excess, multibyte, transaction-release, and output-cap behaviors
    remain covered without an independent preflight-order oracle;
  - `I99` precedes `I100`, `T99` precedes `T100`, and dependency 99 precedes 100;
  - every hierarchy/revision fixture path is canonical and parser accepted;
  - each corrupt-path role returns
    `DashboardSnapshotError::Store(CoordinationStoreError::CorruptPlanningData)`
    with no partial snapshot;
  - obsolete tests that require field failure to precede all payload loading are
    deleted or rewritten around the product byte/error contract;
  - fixed query-growth and stable-snapshot behavior remain green.
- Exact commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::canonical_width_boundary_orders_entities_assignments_and_dependencies -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::field_budget_charges_canonical_emitted_width_boundary_candidates -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::dashboard_rejects_noncanonical_entity_assignment_and_dependency_paths -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::field_budget_accepts_exact_limit_and_rejects_first_excess_byte -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::multibyte_utf8_field_budget_counts_encoded_bytes -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::four_concurrent_projection_boundaries_are_deterministic -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests:: -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C01-T01 may land first but has no code dependency.
- Intended commit: `fix(dashboard): select canonical bounded payloads`

### P06-C01-T03. Remove conformance completion inventory

- Files/area: `tests/conformance/contract.rs`,
  `tests/conformance/scenarios.rs`, `tests/conformance/mod.rs`; only directly
  affected imports, signatures, returns, and assertions.
- Intended behavior/outcome: invoke the same fast behavioral scenarios and retain
  their actual coordination-lifecycle assertions without case enums, outcome
  tokens, inventory comparison, or planning-identifier diagnostics.
- RED evidence: before removal, keep every product scenario invocation but stop
  collecting one returned outcome token; the exact fast test fails only in
  `validate_normal_cutover_coverage`, demonstrating that suite bookkeeping—not
  product behavior—controls the result. Do not commit the temporary RED edit.
- Acceptance criteria:
  - `NormalCutoverCase`, `NormalCutoverOutcome`,
    `REQUIRED_NORMAL_CUTOVER_CASES`, `validate_normal_cutover_coverage`, and their
    reexports/imports are absent;
  - scenario helpers return only values consumed by later behavioral assertions;
  - candidate-planning, task-review, workspace, hierarchy, revision, dashboard,
    and publication product assertions remain intact;
  - no replacement inventory/count/completion oracle or planning identifier is
    introduced;
  - fast, comprehensive, and stress conformance gates pass.
- Exact commands:
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `checks/conformance-comprehensive`
  - `checks/conformance-stress`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C01-T01 and P06-C01-T02 are behaviorally independent; land
  this task last so the cycle-wide conformance commands exercise their final code.
- Intended commit: `test(conformance): keep behavioral fast evidence`

## Completion

### Observable cycle acceptance

- Search payload accounting includes only returned candidates while preserving
  canonical union ordering and truncation.
- Dashboard output and field-byte accounting share one parser-backed selection,
  canonical fixtures cross 99/100 correctly, and corrupt stored paths fail closed.
- Conformance fast scenarios directly decide pass/fail through product assertions
  without completion-inventory tokens or planning identifiers.
- No public API, dependency, schema, feature, root artifact, or unsafe code change
  exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked coordination::document_tests:: -- --nocapture
cargo test --offline --locked coordination::dashboard_projection::tests:: -- --nocapture
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo clippy --offline --locked --all-targets -- -A warnings -W clippy::pedantic -W clippy::nursery
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/plugin-validation
git fsck --full --strict
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

The configured `generated-plans` verification provider also applies at its
declared publication stage; it supplies repository-check evidence only and has no
planning authority for P06.

Final evidence also includes an owned-Rust unsafe scan, exact cycle-range diff and
tracked-file inspection excluding `tmp/`, and clean task and holistic reviews
under the installed Surgeist profiles.

### Handoff

Publish the reviewed C01 candidate from `main`, read back the authority remote,
and provide the verified candidate SHA as P06-C02's cycle base. No root follow-up
or Windows claim belongs to C01.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- Unowned repository state overlaps an owned C01 path and cannot be isolated
  safely.
