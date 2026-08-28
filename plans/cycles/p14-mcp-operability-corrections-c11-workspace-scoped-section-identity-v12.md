# P14-C11 Workspace-Scoped Section Identity And Fresh V12 Family

## Header

- Cycle ID: `P14-C11`
- Owning repository: `PISCT`
- Status: `in_progress`
- Cycle base: `f76534e90c1d9766d0ac27442d7c2834065b3e88`
- Reviewed specification: `plans/specs/p14-mcp-operability-corrections.md`
- Specification revision: normalized SHA-256
  `2c057fa7d2c68148eb3f6c2ff8bac8dc5170c0cfb0fca57b4a504fd83e268957`,
  committed at `d5ca4b03a7a2610e53b476ecff099a0a5b4d55de`
- Reviewed sequence: `plans/sequences/p14-mcp-operability-corrections.md`
- Sequence revision: normalized SHA-256
  `1df239d3e129490e14475ac50abe85a282e905634dad2702dfc5637a4120bd82`,
  committed at `2ff1cbfcd95112ead6f448d5e662860ef8751f6b`
- Sequence entry: `P14-C11 Workspace-scoped section identity and fresh v12
  family`
- Specification sections: P14-S01 D16 boundary; P14-S02 D16 evidence;
  P14-S03.1 lineage identity; P14-S03.4 frozen targets; P14-S07.4 final-family
  compatibility; D16 cases in P14-S08; applicable P14-S09 v12 obligations;
  P14-S10 clauses 2, 8, 15, and 16.
- Bounded outcome: fresh family v12 removes the process-global mutable-section
  key while preserving one logical section identity across its document lineage,
  scoping every occurrence and lookup to its authorized workspace and expected
  source. No planning behavior, public operation, or unrelated persistence model
  changes.

## Boundary

### Current evidence

- Exact C04 task verification on the reviewed v11 base passed 862 tests and
  failed three existing tests with
  `UNIQUE constraint failed: coordination_document_sections.section_id`:
  `equal_project_paths_route_to_exact_workspace`,
  `same_project_path_in_distinct_workspaces_has_only_its_own_revision_labels`,
  and `purge_invalidates_old_import_receipt_and_preserves_other_workspace`.
- Each failure reproduces alone before C04 behavior. The fixture imports the
  same canonical packet into distinct authorized workspaces, so the packet
  correctly supplies the same immutable UUIDv7 section IDs.
- In v11, `coordination_document_sections.section_id` is the only process-global
  boundary. Document/revision selectors already carry workspace, document, or
  revision authority, and immutable revision sections intentionally reuse their
  mutable lineage's section IDs.
- C04's attempted T1 commit `abc6c0acc5e9ae4161b69881817e21845e9f70f1`
  was reverted byte-for-byte by `c91af76`; neither commit is accepted C04
  evidence. C03's draft remains parked until this cycle closes.
- C12 is published and remotely read back at
  `f76534e90c1d9766d0ac27442d7c2834065b3e88`. Its accepted-tree check-policy
  digest is `c0c2e42882298cdf6fc5711a24ce8d025be7213b6179a7941756b176b4b3f430`:
  task and cycle selection omit `rust-test-all-targets`, initiative selection
  retains it, and post-publication cleanup removed 20,788 files (26.4 GiB).

### Identity and source contract

- A section UUID identifies one logical section within one document lineage.
- The same UUID may occur independently in distinct workspaces and is preserved
  between one lineage's mutable document and every derived immutable revision.
- A different document lineage in the same workspace cannot claim the UUID.
- Mutable access binds `{workspace_id,document_id,section_id}`. Immutable access
  binds `{workspace_id,revision_id,section_id}` and proves that revision's
  document lineage. Parent lookup is guarded by the same source tuple.
- No selector, continuation, binding, mutation, replay, rebuild, purge, status,
  prompt, or renderer path may rely on process-global section uniqueness.

### Fresh-family contract

- The exact final family is `pisct:coordination:v12`.
- v12 retains v11 typed draft bindings, frozen `{revision_path,section_id}`
  targets, event bytes, immutable candidates, retry semantics, and all unrelated
  tables and projections.
- There is no migration, decoder, alias, reset, or best-effort import. v10, v11,
  partial-v12, extra-object, and digest-mismatched stores reject byte-preserved
  before MCP publication.

### Constraints and non-goals

- Preserve all 28 MCP operation names and schemas, P/I/S/C/T grammar,
  request-local authority, one-MiB limits, dependencies, features, MSRV, public
  Rust front door, plugin/package versions, and executable-code `unsafe` policy.
- Do not implement C03 cancellation, C04 restart/replay, C05-C10 behavior, a
  migration path, global UUID replacement, second section model, or process
  supervisor.
- Installed skills, `no-mcp/`, raw-file parsers, and unrelated plans/tooling are
  unchanged.

## Impacts

| Concern | Classification |
| --- | --- |
| Mutable section key | workspace-scoped rather than process-global |
| Document lineage | same-workspace cross-lineage reuse rejected |
| Immutable revisions | existing section UUID preserved and source-guarded |
| Database family | exact fresh v12; v10/v11 rejected byte-preserved |
| Typed targets/event model | retained from v11 |
| MCP operation names/schemas | unchanged |
| Dependencies/features/MSRV/version | unchanged |
| Unsafe | repository-owned Rust remains free of executable `unsafe` |

## Tasks

### T1 Establish the workspace-scoped mutable key and v12 identity

- Files/area: `src/coordination/schema.rs`,
  `src/coordination/database_family.rs`, exact schema/family assertions in
  `src/coordination/tests.rs`, and `tests/coordination_runtime_contract.rs`.
- RED evidence: run each of the three named D16 tests alone and capture the exact
  global-primary-key failure; inspect the v11 schema identity and key declaration.
- Acceptance:
  - the mutable-section key admits equal UUID bytes in distinct workspaces but
    rejects the same UUID for two mutable document lineages in one workspace;
  - insert/update parent triggers bind workspace, document, and parent section;
  - absent storage initializes exact v12, and v10/v11/partial/extra/digest-wrong
    families reject before publication without changing database or sidecars;
  - v11 typed binding, frozen target, and event layouts remain exact;
  - the three named failures and existing schema/family suites pass without
    changing public MCP schemas.
- Exact commands:
  - `cargo test --offline --locked coordination::dashboard::tests::equal_project_paths_route_to_exact_workspace -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard::tests::same_project_path_in_distinct_workspaces_has_only_its_own_revision_labels -- --exact --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::workspace_admission::purge_invalidates_old_import_receipt_and_preserves_other_workspace -- --exact --nocapture`
  - `cargo test --offline --locked database_family`
  - `cargo test --offline --locked schema`
  - `cargo fmt --all -- --check`
- Dependencies: reviewed C11 plan and published C12 check-policy handoff on the
  C02/v11 product basis.
- Intended commit: `fix(storage): scope mutable section identity by workspace`.

### T2 Guard every mutable-section access by workspace and document

- Files/area: `src/coordination/planning_store.rs`,
  `src/coordination/search.rs`, mutable-section operations in
  `src/coordination/lifecycle.rs`, `src/coordination/lifecycle/sequence.rs`, and
  focused document/search/sequence tests.
- RED evidence: add adversarial fixtures with equal section UUIDs in two
  workspaces and with a wrong workspace or document paired to an otherwise valid
  UUID; identify every query that selects or mutates by UUID/document alone.
- Acceptance:
  - load, replace, move, archive, restore, parent lookup, continuation, binding,
    and deletion use exact `{workspace_id,document_id,section_id}` authority;
  - equal IDs in separate workspaces return and mutate only the requested source;
  - wrong-workspace, wrong-document, cross-lineage, stale, and archived selectors
    fail closed with no partial write;
  - same-workspace cross-lineage import/edit collision is atomic; T4 owns its
    replay and rebuild proof;
  - query ordering and result framing remain deterministic.
- Exact commands:
  - `cargo test --offline --locked document`
  - `cargo test --offline --locked search`
  - `cargo test --offline --locked sequence_edit`
  - `cargo test --offline --locked transaction_boundary`
  - `cargo fmt --all -- --check`
- Dependency: T1 clean-reviewed.
- Intended commit: `fix(storage): bind mutable section access to its source`.

### T3 Preserve lineage identity through immutable revision access

- Files/area: immutable revision publication and reads in
  `src/coordination/planning_store.rs`, `src/coordination/review_status.rs`,
  `src/coordination/prompt.rs`, `src/coordination/search.rs`,
  `src/coordination/lifecycle.rs`,
  `src/coordination/lifecycle/reducer/planning_review.rs`, and focused planning,
  prompt, search, renderer, and assignment-review tests.
- RED evidence: freeze one mutable section into multiple revisions, mirror its
  UUID in another workspace, and attempt wrong-workspace, wrong-revision, and
  different-lineage lookups using that valid UUID.
- Acceptance:
  - publication preserves the mutable UUID in every derived immutable revision
    of the same document lineage;
  - immutable reads and frozen targets bind
    `{workspace_id,revision_id,section_id}` and validate the revision's document
    lineage before returning content;
  - equal UUIDs across revisions or workspaces never cross-select; a different
    same-workspace lineage cannot acquire the identity;
  - typed bindings, candidate digests, review prompts, generated plans, status,
    dashboard, and renderer output stay stable except for v12 family metadata;
  - immutable update/delete and stale-publication guards remain exact.
- Exact commands:
  - `cargo test --offline --locked planning_review`
  - `cargo test --offline --locked prompt`
  - `cargo test --offline --locked renderer`
  - `cargo test --offline --locked assignment_review`
  - `cargo fmt --all -- --check`
- Dependency: T2 clean-reviewed.
- Intended commit: `fix(storage): guard immutable section lineage access`.

### T4 Close v12 replay, purge, and multi-workspace parity

- Files/area: `src/coordination/sequence_replay.rs`,
  `src/coordination/store/mod.rs`, `src/coordination/database_family.rs`, focused
  bootstrap/import/purge/replay tests within the C11 allowlist, and
  `tests/coordination_runtime_contract.rs`. A mismatch owned by T1-T3 returns to
  that exact task boundary; T4 does not open another production-source surface.
- RED evidence: capture v11 rejection and build one v12 fixture containing the
  same packet in two workspaces, mutable-to-revision freezes, exact retries, one
  workspace purge, and rebuild.
- Acceptance:
  - startup and rebuild reproduce workspace-scoped mutable and immutable section
    occurrence exactly without cross-workspace visibility;
  - purging one workspace removes only its occurrences and receipts while the
    other workspace remains readable and retry-correct;
  - v10 and v11 stores reject byte-preserved, including files and sidecars, while
    valid v12 retry/replay/rebuild remains deterministic;
  - status/dashboard/prompt/renderer consumers and all 28 operation contracts
    agree with final-family metadata and source guards;
  - no C04 prefix-validation change enters this task.
- Exact commands:
  - `cargo test --offline --locked sequence_replay`
  - `cargo test --offline --locked database_family`
  - `cargo test --offline --locked purge`
  - `cargo test --offline --locked workspace_admission`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `cargo fmt --all -- --check`
- Dependency: T3 clean-reviewed.
- Intended commit: `test(storage): close v12 workspace replay parity`.

## Configured task verification

Before each task review, run the focused commands and the repository's current
required `task_focused` checks on that task head:

```sh
cargo fmt --all -- --check
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
git fsck --no-dangling
```

Every task's named focused tests remain mandatory. No task may waive, ignore, or
reclassify a failure in its focused commands or configured boundary checks.

## Completion

Cycle acceptance requires four clean task reviews over their exact ordered
ranges, status `complete`, a clean holistic review over the exact cycle range,
and these focused plus configured `cycle_unit` commands on the reviewed head:

```sh
cargo fmt --all -- --check
cargo test --offline --locked document
cargo test --offline --locked search
cargo test --offline --locked planning_review
cargo test --offline --locked sequence_replay
cargo test --offline --locked database_family
cargo test --offline --locked purge
cargo test --offline --locked workspace_admission
cargo test --offline --locked --test coordination_runtime_contract
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
git fsck --no-dangling
if git ls-files -z --cached --others --exclude-standard -- '*.rs' | xargs -0 rg -n --pcre2 '#!?\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b|link_section\b|naked\b)|(?:allow|expect)\s*\([^)]*\b(?:unsafe_code|unsafe_op_in_unsafe_fn)\b|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'; then exit 1; else pisct_c11_unsafe_status=$?; test "$pisct_c11_unsafe_status" -eq 1; fi
git diff --check f76534e90c1d9766d0ac27442d7c2834065b3e88..HEAD
pisct_c11_paths=$(git diff --name-only f76534e90c1d9766d0ac27442d7c2834065b3e88..HEAD) || exit 1
pisct_c11_disallowed=$(printf '%s\n' "$pisct_c11_paths" | rg -v '^(plans/cycles/p14-mcp-operability-corrections-c11-workspace-scoped-section-identity-v12\.md|src/coordination/(database_family|document_tests|lifecycle|planning_review_replay_tests|planning_store|prompt|renderer_tests|review_status|schema|search|sequence_replay|tests|transaction_boundary_tests)\.rs|src/coordination/(lifecycle/sequence|lifecycle/reducer/planning_review|mcp_tests/(assignment_review|sequence_edit|status_readback|workspace_admission)|store/mod)\.rs|tests/coordination_runtime_contract\.rs)$')
pisct_c11_inventory_status=$?
test "$pisct_c11_inventory_status" -eq 0 -o "$pisct_c11_inventory_status" -eq 1
test -z "$pisct_c11_disallowed"
```

After clean holistic review, publish the exact reviewed range to `origin/main`,
fetch and compare local/tracking/remote SHAs, close all role-owned processes, run
`cargo clean` at the PISCT workspace authority root, and record the cleanup result
before C03 or C04 resumes.
