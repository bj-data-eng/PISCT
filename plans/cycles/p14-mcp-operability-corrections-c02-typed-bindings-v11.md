# P14-C02 Typed Specification Bindings And Fresh V11 Family

## Header

- Cycle ID: `P14-C02`
- Owning repository: `PISCT`
- Status: `in_progress`
- Cycle base: `8547631a3138c87caec0009fd700f4bf258eecdf`
- Reviewed specification: `plans/specs/p14-mcp-operability-corrections.md`
- Specification revision: normalized SHA-256
  `5c96c58522dea13f15cd2d31c0fd205f4d266cc600a9f55892ec44b79cfb12be`,
  committed at `3d3f0afa45b132e846de3dccdc74367a1bb7c528`
- Reviewed sequence: `plans/sequences/p14-mcp-operability-corrections.md`
- Sequence revision: normalized SHA-256
  `53de7f7194053a8c49fbef2ff9d699d301e332ebb891881747a66de8ba013e65`,
  committed at `694dbb78198a16f986a8b7fd817ed682d0f681b5`
- Sequence entry: `P14-C02 Typed declaration bindings and fresh v11 family`
- Specification sections: P14-S01 typed-reference/fresh-family boundary;
  P14-S02 evidence for D09; P14-S03.4; P14-S07.4; declaration cases in
  P14-S08; applicable P14-S09 binding/family/replay obligations; P14-S10
  clauses 3, 8, 13, and 16.
- Published prerequisite: C01 candidate and authority remote both equal
  `8547631a3138c87caec0009fd700f4bf258eecdf`.
- Bounded outcome: sequence declarations accept only current project-local
  `{path,section_id}` targets, publication freezes exact
  `{revision_path,section_id}` targets, public consumers expose no authored
  numeric/prose identity, and a fresh exact v11 family persists and replays only
  the typed model.

## Boundary

### Current evidence

- `SequenceEditInput`, `StoredSequenceDeclaration`, event payloads, and public
  readback currently carry `specification_sections: Vec<String>`; plausible labels
  therefore pass normalization without resolving a document section.
- `PromptSection` and generated-plan manifests still expose a display `number`,
  while sequence rendering prints prose references instead of frozen section
  identity.
- `schema.rs` declares exact `pisct:coordination:v10`; its event, receipt,
  projection, replay, rebuild, and family validation cannot represent the new
  draft binding and frozen revision target without a fresh family.
- C01 published the stable public UUIDv7 selector and guarded document mutation
  contract required by this cycle.
- Immutable commit `c9b11f9af084f840c779be3f42df0da8e4111867` is the pinned
  interrupted mixed patch. At plan time both
  `refs/pisct/provenance/p14-interrupted-coarse-t1` and `stash@{0}` resolve to that
  object; workers verify the object before inspection and never rely on the
  mutable handles as identity.
- Each worker inventories only its owned paths with
  `git diff --unified=0 c9b11f9^1 c9b11f9 -- <owned-paths>` after RED. Its return
  records one row per hunk as `{task,path,hunk_header,disposition,evidence}` where
  disposition is `independently_recreated`, `rejected`, or `superseded_by_C01`.
  The coordinator aggregates those rows in cycle completion evidence. The
  ref/stash may be deleted only after every hunk in all 32 pinned paths is
  classified, each recreated hunk is inside a clean-reviewed task range, and the
  published candidate is reachable from authority `main`.
- Before T1, the coordinator owns inspect-only reconciliation for the pinned
  `concise_output.rs`, `search.rs`, and `mcp_filter_tests.rs` hunks. For every hunk
  it records mandatory `superseded_by_C01` rows by comparing the pinned diff with
  published C01 range
  `3d3f0afa45b132e846de3dccdc74367a1bb7c528..8547631a3138c87caec0009fd700f4bf258eecdf`
  and the current blob. Missing or unexplained hunks block T1. These paths remain
  outside every worker scope and the C02 mutation allowlist.

### Constraints and non-goals

- Preserve all 28 MCP operation names, P/I/S/C/T grammar, declarative lifecycle,
  request-local authority, immutable candidates/history, one-MiB result ceiling,
  and the C01 document identity grammar.
- A declaration target path is exactly the project document or the declaring
  sequence's owning initiative document. Sequence, cycle, task, sibling
  initiative, and external-project documents are never specification owners.
- The server captures generation, basis, content, placement, and ownership guards
  in the sequence-edit transaction. Clients author only `{path,section_id}`.
- No prose/numeric alias, migration, compatibility decoder, reset, best-effort
  resolution, dependency, feature, MSRV, version, cachebuster, public Rust
  front-door change, process supervisor, external installation, or `unsafe`.
- C03 owns cancellation/lock/deadline changes; C04 owns restart prefix recovery.
  C05-C09 own issue, verification, error, dashboard refresh/opening, and profile
  corrections. Do not pull those behaviors into C02.
- Each task is a separate serial worker assignment, logical commit, focused gate,
  and fresh task review. Later tasks may refine earlier cycle-owned files but may
  not erase their independently reviewable contract.

## Impacts

| Concern | Classification |
| --- | --- |
| MCP names and hierarchy grammar | unchanged |
| Sequence declaration input/readback | breaking: prose list becomes typed draft input and frozen revision output |
| Document edit receipts | corrective/additive binding-ready identities; clients still cannot choose inserted IDs |
| Prompt and generated planning output | breaking: numeric/prose identity removed |
| Persistence | breaking fresh exact v11; v10 is rejected byte-preserved |
| Replay, rebuild, purge, status, dashboard | same typed targets as live state |
| Dependencies/features/MSRV/versions | unchanged; project finalization owns version/cachebuster |
| Unsafe | repository-owned Rust remains free of executable `unsafe` |

## Tasks

### T1 Return binding-ready document mutation receipts

- Files/area: document edit result models and mapping in `role.rs`,
  `command_boundary.rs`, `document.rs`, `mcp.rs`, `read_output.rs`, and exact
  document/MCP/schema tests. Sequence declaration, event, projection, and family
  types remain byte-for-byte v10.
- RED evidence: prove insert and replace/move/archive/restore receipts omit the
  binding-ready `{path,section_id,generation}` identity required for a later
  declaration, while the resulting draft itself already owns those values.
- Acceptance:
  - insert returns every server-created identity and generation; replace, move,
    archive, and restore return every affected identity in the same closed shape;
  - the client still cannot author an inserted section UUID, receipt order follows
    operation order, exact retries are byte-identical, and failed batches write no
    event, receipt, revision, or projection;
  - C01 selector/framing behavior and exact v10 sequence persistence remain intact;
  - provenance disposition covers only the pinned document/receipt hunks owned by
    this task.
- Exact commands:
  - `cargo test --offline --locked document_tests`
  - `cargo test --offline --locked mcp_tests::document_tools`
  - `cargo test --offline --locked section_insert_receipt_supplies_sequence_binding_identity`
  - `cargo test --offline --locked mcp_tests::router_schema`
  - `cargo fmt --check`
- Dependency: reviewed C02 plan only.
- Intended commit: `feat(coordination): return binding-ready section receipts`.

### T2 Atomically cut live declarations and durable storage to typed v11

- Atomicity rationale: the current durable JSON boundary spans live normalization,
  candidate construction in `planning_store.rs`, event/receipt/projection
  validation in `sequence_storage.rs`, and exact family admission. Changing any
  one while retaining v10 would make a committed intermediate accept a schema its
  family contract cannot represent. These inseparable changes therefore form one
  breaking task; presentation consumers remain T3 and raw fixture parity remains
  T4.
- Files/area: public declaration models in `role.rs` and `control_contracts.rs`;
  binding, digest, freeze, and event models in `sequence.rs` and
  `lifecycle/sequence.rs`; transaction-owned target resolution in
  `command_boundary.rs`; candidate/storage authority in `planning_store.rs` and
  `sequence_storage.rs`; `schema.rs`, `database_family.rs`, `store/mod.rs`,
  `sequence_replay.rs`, and their focused sequence/family/transaction tests.
- RED evidence:
  - prove public sequence input accepts prose such as `P03-S01` and rejects a
    project/initiative `{path,section_id}` object;
  - bind a current target in a test-only oracle, mutate its source through each
    specified operation/race, and prove baseline publication cannot enforce it;
  - prove exact v10 opens, v11 is unknown, and current replay cannot persist typed
    draft bindings or frozen revision targets; snapshot every rejected family byte.
- Acceptance:
  - declaration input is a closed nonempty ordered list of `{path,section_id}`;
    prose/numeric labels, extra fields, duplicates, unknown/archived UUIDs,
    wrong-owner paths, cross-project targets, and stale generations reject the
    complete edit batch with no allocation or write;
  - the edit transaction captures document identity, generation, basis, section,
    and content/placement digest without client-authored guards; the declaration
    digest covers ordered typed targets and captured bindings;
  - publication revalidates exact active generation, basis, content, placement,
    and source revision, then freezes only `{revision_path,section_id}`; every
    insert/replace/move/archive/restore/source-revision race fails without a
    candidate write and requires a fresh rebind;
  - absent storage initializes exact `pisct:coordination:v11`; v10,
    partial/extra-object, digest-mismatched, and legacy-string records reject
    before MCP publication with database and sidecar bytes unchanged;
  - events, immutable receipts, projections, exact retries, complete-ledger replay,
    rebuild, purge, and readback persist only the typed draft/frozen model;
    missing, extra, divergent, or impossible typed authority fails closed;
  - v11 typed-sequence replay equivalence is proved for the complete current
    ledger. Historical accepted-prefix validation and restart after materialized
    edits are explicitly excluded and remain C04-owned;
  - there is no migration, decoder/alias, reset, fabricated target, C03 lock change,
    or T3 presentation change; provenance disposition covers only T2-owned hunks.
- Exact commands:
  - `cargo test --offline --locked sequence_models_close_bounds_and_unknown_fields`
  - `cargo test --offline --locked sequence_digest_is_order_independent_but_semantic`
  - `cargo test --offline --locked mcp_tests::sequence_edit`
  - `cargo test --offline --locked mcp_tests::sequence_review`
  - `cargo test --offline --locked sequence_declaration_rejects_unresolved_specification_section_text`
  - `cargo test --offline --locked candidate_publication_freezes_revision_section_targets`
  - `cargo test --offline --locked sequence_binding_stales_after_any_bound_source_generation_change`
  - `cargo test --offline --locked candidate_publication_rejects_archive_replace_move_and_revision_races`
  - `cargo test --offline --locked database_family`
  - `cargo test --offline --locked sequence_replay`
  - `cargo test --offline --locked transaction_boundary`
  - `cargo test --offline --locked v11_rejects_v10_sequence_string_records_byte_preserved`
  - `cargo test --offline --locked v11_replay_and_rebuild_preserve_only_typed_section_targets`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `cargo fmt --check`
- Dependency: T1 clean-reviewed.
- Intended commit: `feat(coordination)!: cut typed declarations to v11` with a
  `BREAKING-CHANGE:` trailer naming both the input replacement and v10 rejection.

### T3 Remove numeric and prose identity from planning consumers

- Files/area: planning-review prompt/readback in `prompt.rs`, `planning_review.rs`,
  `role.rs`, `read_output.rs`, and `mcp.rs`; sequence availability and
  coordinator-next mapping; planning renderer/bootstrap/manifest code in
  `renderer.rs` and `bootstrap.rs`; typed status/dashboard model/loading mapping;
  exact focused tests and source-derived generated fixtures.
- RED evidence: on clean-reviewed T2 state, show planning-review prompts and
  generated manifests still serialize numeric fields, rendered Markdown prefixes
  numbered headings, and at least one availability/status/dashboard consumer does
  not expose the frozen revision target.
- Acceptance:
  - prompts, available cycles, generated plans, status, dashboard, and renderers
    carry frozen `{revision_path,section_id}` targets and no authored prose/numeric
    identity; `PromptSection` has no `number`;
  - generated headings remain human prose; any round-trip identity is UUID metadata;
    manifest/renderer schema versions and fixture digests change consistently with
    no compatibility field or second representation;
  - non-sequence review findings and C01 document output remain unchanged;
    provenance disposition covers only T3-owned consumer/fixture hunks.
- Exact commands:
  - `cargo test --offline --locked prompt`
  - `cargo test --offline --locked planning_review`
  - `cargo test --offline --locked renderer`
  - `cargo test --offline --locked bootstrap`
  - `cargo test --offline --locked mcp_tests::coordinator_next`
  - `cargo test --offline --locked mcp_tests::sequence_availability`
  - `cargo test --offline --locked mcp_tests::sequence_review`
  - `cargo test --offline --locked dashboard_projection`
  - `cargo test --offline --locked review_prompt_and_generated_plan_emit_no_numeric_section_labels`
  - `cargo fmt --check`
- Dependency: T2 clean-reviewed.
- Intended commit: `feat(planning)!: expose frozen specification targets` with a
  `BREAKING-CHANGE:` trailer naming prompt/renderer identity removal.

### T4 Close compiled transport and cross-surface parity

- Files/area: MCP schemas/help/catalog in `role.rs`, `mcp.rs`, `tool_registry.rs`,
  and focused router tests; raw conformance requests and generated-plan fixtures
  for sequence edit/review/direct reopen; descriptor/compact-help expectations;
  runtime-contract assertions for v11 and the unchanged 28-operation inventory.
- RED evidence: on the T3 source, run the focused unit/runtime commands and the
  exact scoped conformance runners listed below; capture every remaining prose
  declaration, numeric prompt/manifest, stale descriptor/help, or v10 expectation
  before editing fixtures. Run the C04 probes separately under their diagnostic
  classification in Completion.
- Acceptance:
  - direct, test-built, and raw release requests use typed declaration targets and
    frozen target readback; no positive fixture contains a prose/numeric selector;
  - all 28 operation names remain exact, schema/help exposes no compatibility
    input, descriptor and compact-help fingerprints are derived from current
    source, and result framing remains within the one-MiB ceiling;
  - generated lifecycle, reviewed-sequence, structured-planning-review, and the
    pre-restart direct-reopen transport complete on exact v11 and agree with
    prompt/renderer/status/dashboard/replay outputs;
  - focused integration failures are fixed only within C02; any C03-C09 defect is
    recorded and left to its reviewed owner rather than absorbed here; the exact
    C04 restart/rebuild failure is a diagnostic handoff, not a C02 green gate.
- Exact commands:
  - `cargo test --offline --locked mcp_tests::sequence_edit`
  - `cargo test --offline --locked mcp_tests::sequence_review`
  - `cargo test --offline --locked mcp_tests::router_schema`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `PISCT_CONFORMANCE_SCENARIO=reviewed-sequence-publication-availability cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `PISCT_CONFORMANCE_SCENARIO=structured-planning-review-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `PISCT_CONFORMANCE_SCENARIO=generated-lifecycle-model cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`
  - `cargo fmt --check`
- Dependency: T3 clean-reviewed.
- Intended commit: `test(conformance): close typed binding transport parity`.
- Review invalidation: this completion-boundary revision invalidates T4's prior
  task review. Before cycle completion, rerun the current T4 green commands and
  C04 diagnostic probes, then obtain a fresh task review over T4's complete
  ordered implementation range against this exact semantic plan revision. T1,
  T2, and T3 remain current because their contracts and gates are unchanged.

## Completion

Cycle acceptance requires four current clean task reviews over their exact ordered
ranges, including the repeated T4 review required above, status `complete`, a
clean holistic review over the exact cycle range, and this affected-system gate
on the reviewed head:

```sh
cargo fmt --check
cargo test --offline --locked sequence -- \
  --skip coordination::direct_reopen_tests::sequence::accepted_reopened_sequence_preserves_historical_reopen_authority \
  --skip coordination::direct_reopen_tests::reclosure::sequence_only_reclosure_accepts_i_p_then_generates_and_publishes \
  --skip coordination::direct_reopen_tests::sequence::sequence_reopen_copies_exact_reviewed_graph
cargo test --offline --locked document_tests
cargo test --offline --locked prompt
cargo test --offline --locked renderer
cargo test --offline --locked bootstrap
cargo test --offline --locked database_family
cargo test --offline --locked transaction_boundary
cargo test --offline --locked mcp_tests::sequence_edit
cargo test --offline --locked mcp_tests::sequence_review
cargo test --offline --locked mcp_tests::router_schema
cargo test --offline --locked --test coordination_runtime_contract
PISCT_CONFORMANCE_SCENARIO=reviewed-sequence-publication-availability cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
PISCT_CONFORMANCE_SCENARIO=structured-planning-review-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
PISCT_CONFORMANCE_SCENARIO=generated-lifecycle-model cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin pisct-mcp
git diff --check 8547631a3138c87caec0009fd700f4bf258eecdf..HEAD
pisct_c02_paths=$(git diff --name-only 8547631a3138c87caec0009fd700f4bf258eecdf..HEAD) || exit 1
pisct_c02_disallowed=$(printf '%s\n' "$pisct_c02_paths" | rg -v '^(plans/cycles/p14-mcp-operability-corrections-c02-typed-bindings-v11\.md|src/coordination/(bootstrap|bootstrap_tests|command_boundary|control_contracts|database_family|direct_reopen_tests|document|document_tests|lifecycle|mcp|planning_review|planning_store|prompt|read_output|renderer|renderer_tests|role|schema|sequence|sequence_replay|sequence_storage|tests|tool_registry|transaction_boundary_tests)\.rs|src/coordination/(dashboard_projection/(loading|mod|model|tests)|lifecycle/(planning_review_administration|planning_review_orchestration|sequence|sequence_availability)|mcp_tests/(assignment_review|coordinator_next|document_tools|router_schema|sequence_availability|sequence_edit|sequence_review)|store/mod)\.rs|tests/coordination_runtime_contract\.rs|tests/conformance/(contract|direct_reopen_transport|generated_lifecycle_runner|lifecycle|reviewed_sequence_transport|scenarios|structured_planning_review_transport)\.rs|tests/conformance/fixtures/repositories/executor/plans/P02-strict-import/(manifest\.json|P02-strict-import-directive\.md)|tests/conformance/fixtures/repositories/(canonical|publication)/plans/P01-(imported-fixture|strict-import)/(manifest\.json|P01-(imported-fixture|strict-import)-directive\.md|(sequences/P01-I01-S01-fixture-sequence|initiatives/P01-I01-fixture-initiative|tasks/P01-I01-S01-C01-T0[12]-fixture-task|cycles/P01-I01-S01-C01-fixture-cycle)\.md))$')
pisct_c02_inventory_status=$?
test "$pisct_c02_inventory_status" -eq 0 -o "$pisct_c02_inventory_status" -eq 1
test -z "$pisct_c02_disallowed"
test -n "$(git ls-files --cached --others --exclude-standard -- '*.rs' | sed -n '1p')"
if git ls-files -z --cached --others --exclude-standard -- '*.rs' | xargs -0 rg -n --pcre2 '#!?\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b|link_section\b|naked\b)|(?:allow|expect)\s*\([^)]*\b(?:unsafe_code|unsafe_op_in_unsafe_fn)\b|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'; then exit 1; else pisct_c02_unsafe_status=$?; test "$pisct_c02_unsafe_status" -eq 1; fi
```

C02 also runs these mandatory C04 handoff probes after the green gate:

```sh
cargo test --offline --locked sequence
PISCT_CONFORMANCE_SCENARIO=direct-pisct-reopen-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

Until C04, only the three named historical reopen tests may fail with
`sequence authority is newer than the document generation`, and the raw restart
may fail after its pre-restart calls with `sequence authority and projection
differ`. Both probes must reap every process. An earlier, additional, or changed
failure blocks C02; the exact expected C04 failure does not. The initiative gate
runs the unfiltered repository and conformance suites after C04 resolves them.

The complete repository gate remains initiative-level; this cycle runs the unit
and focused integration systems it changes. After publication/readback, confirm
zero role-owned processes, run `cargo clean`, record cleanup, and hand C03/C04 the
exact v11 event/projection and typed target contracts. The transferred provenance
stash/ref is deleted only after every retained C02 hunk has been independently
accepted or rejected and the published candidate makes it unnecessary.
