# P07-C02 Attributable Bounded Review Readback

## Header

- Cycle ID: P07-C02
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `28279fe7870aa1155c6fe7c49d81a5ae20a3b563`
- Reviewed specification:
  `plans/specs/p07-structured-planning-review-evidence.md`
- Specification revision: commit
  `44c5d40bb97cc345278951c29dee67a1b5932fc1`, normalized SHA-256
  `3ea522041632a43b49719f6cf491536fcf68d9937bca85fe36161d7f39188096`
- Specification sections: P07-S01 read outcome; P07-S02; P07-S03 read-model
  and dashboard rows; P07-S04 status gap; P07-S09.3 current-state semantics;
  P07-S10 through P07-S13 read boundaries; P07-S14.4; P07-S15; applicable
  P07-S16 documentation and schema facts; P07-S17; P07-S18.
- Reviewed sequence:
  `plans/sequences/p07-structured-planning-review-evidence.md`
- Sequence revision: commit
  `1fb074dbd09c0ac28d6f67120294029eeb7d4b6d`, normalized SHA-256
  `5734060e8379ec9b8dce1e6964bffbe488089ec12d2d401ba214b106ce45da56`
- Sequence entry: P07-C02, Attributable bounded review readback.
- Bounded outcome: scoped JSON status exposes independently cursor-addressed
  finding and evidence pages pinned to the current role cursor; parsed child
  scopes retain exact report attribution without sibling leakage; legacy rows
  remain explicitly unlinked; the existing current summary becomes a counted,
  truncated prefix; compact status and the dashboard remain bounded consumers.

## Boundary

### Current evidence

- P07-C01 is published and remotely verified at this cycle base. Local `main`,
  `origin/main`, and observed remote `main` equal the base SHA.
- The current compiled schema identity is
  `surgeist-agent:coordination:v6` with catalog digest
  `sha256:ecd732b7f72f120dd1ca11204f87a90635ff11211be9e93cc7098516c46ca490`.
  Exact private v5 remains the sole migration basis; C02 does not change schema,
  migration, or database-family admission.
- v6 provides immutable planning evidence, complete finding rows, and
  `coordination_planning_review_report_findings`, whose ordinal-preserving
  workspace/evidence/finding indexes permit exact report attribution. Migrated
  v5 rows intentionally have no association.
- `StatusRequest` currently carries only `path` and `format`, and scoped JSON
  exposes only a current `findings` vector. `lifecycle_status` owns the status
  assembly and calls a private `scoped_findings` SQL path that probes 129 rows,
  fails the projection when more than 128 exist, drops authored evidence/detail,
  and uses textual path selection.
- The current role cursor is the role-projection metadata sequence, not the
  hierarchy allocation cursor exposed on workspace status. Role event append
  advances that metadata with its projection transaction.
- A classified deferred-read transaction already exists. Scoped lifecycle status
  does not use it for the current finding summary, count, evidence, and page rows,
  so those values are not yet one captured read.
- Dashboard projection independently reads bounded current findings and owns no
  review-report model. That separation remains authoritative.

### Resolved decisions, constraints, and non-goals

- Add the exact optional closed `review_page` request and closed `review_records`
  JSON response shapes from P07-S10. Public Rust reexports and the tool inventory
  remain unchanged; `coordinator_status` is the only MCP surface affected.
- Introduce one private focused review-status reader. It owns normalized page
  input, canonical UUID and limit validation, the role-cursor pin, parsed
  hierarchy scope, current summary/counts, independent evidence/finding pages,
  persistence-row validation, and compact/JSON parity inputs. `lifecycle.rs`
  delegates these concerns instead of retaining `scoped_findings` or adding more
  report SQL.
- The reader captures its role cursor, complete current counts, first-128 summary,
  and both requested pages in one deferred read transaction. A supplied non-null
  review cursor must still be current; non-null item cursors additionally require
  that cursor and must identify a record in the selected scope.
- Page identities use canonical lowercase UUIDs and bytewise UUID order. Each
  page has its own `after`, `total`, and `next_after`; totals ignore `after`, and
  `next_after` is present only when a later matching row exists.
- Scope is confirmed with parsed `HierarchyPath` ancestry, not textual-prefix
  truth. SQL may narrow candidates only when the reader still parses and confirms
  every returned scope relation. Numeric hierarchy ordering is not used for UUID
  pages.
- C02 can prove report provenance only from the v6 association. A linked
  changes-requested row follows its in-scope findings in report ordinal order;
  every evidence row with no report link, including migrated clean evidence, is
  exact-scope-only. The reader must not guess that an unlinked clean row was
  authored by a future P07 event or scan role-event JSON to infer provenance.
  C03 must add the durable new-event discriminator before enabling P07-S10's
  clean-snapshot ancestor coverage. Finding rows preserve nullable legacy
  assignment/evidence links and never infer an association.
- Existing `scope.findings` item shape and deterministic order remain unchanged.
  It becomes an at-most-128 current prefix with exact `finding_count` and
  `findings_truncated`; compact output adds only current finding and clean/
  changes-requested evidence counts and never emits authored detail.
- `stale_review_cursor` is a retryable structured tool failure. Malformed,
  forbidden, out-of-scope, or missing-cursor page requests are non-retryable
  `invalid_input`; corrupt stored enum/path/identity/sequence/nullability
  relations remain fail-closed store errors.
- Place C02 MCP behavior in a focused `mcp_tests/status_readback.rs` module and
  focused test support rather than expanding `mcp_tests/assignment_review.rs`.
  Test-only row builders remain private to tests and cannot become production
  fixture APIs.
- C02 may seed exact v6 rows to prove the C01 read projection because the public
  structured report writer belongs to C03. It must not claim public-submission
  coverage, add event variants, write report rows, alter correction/promotion,
  or implement C03 retry/replay behavior. Seeded unlinked clean rows exercise the
  legacy exact-scope contract, not future authored-clean provenance.
- Preserve the dashboard route and view shape; add only compatibility evidence
  for its existing bounded current-finding summary. Do not add report detail,
  editing, submission, or historical paging to the dashboard.
- Update only current read-contract documentation in `README.md` and
  `docs/mcp-reference.md`. Bundled agent guidance and raw stdio contract closure
  remain C04 work; root API artifacts remain root-owned and out of scope.
- Preserve user-owned `tmp/`; do not inspect, edit, stage, or publish it. Use only
  already-installed locked/offline tooling. Surgeist-owned Rust remains free of
  `unsafe`.

## Impacts

- Public API: additive MCP-only `coordinator_status` request/JSON/compact fields
  and retryable `stale_review_cursor`; crate `src/lib.rs` remains unchanged.
- Dependencies/features: unchanged.
- Generated artifacts/snapshots: unchanged; RMCP schemas derive from source and
  root-owned API audit artifacts are not touched.
- Documentation/examples: `README.md` and `docs/mcp-reference.md` gain the bounded
  page, cursor-restart, count/truncation, and compact-detail limits.
- MSRV: unchanged at Rust 1.97.
- Schema/migrations/serialization: exact v6 and its v5 migration remain unchanged;
  no role-event variant or persisted write format changes.
- Root follow-up/API artifacts: none in this leaf cycle; the reviewed sequence
  retains the later root gitlink/API-artifact handoff.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks

### P07-C02-T01. Build the cursor-pinned review-status reader

- Files/area: new private `src/coordination/review_status.rs`, minimal module and
  lifecycle delegation wiring, scoped read-model types in
  `src/coordination/role.rs`, focused reader tests/support, and removal of the
  superseded `lifecycle.rs::scoped_findings` responsibility.
- Intended behavior/outcome: one focused reader returns a validated current
  summary/count partition plus independently paged complete findings and evidence
  from one role-cursor-pinned read transaction, with exact hierarchy and report
  attribution semantics over C01's v6 projection.
- RED evidence:
  - `review_status_pages_are_independent_complete_and_canonical` fails because no
    reader or review-page models exist and current status rejects 129 findings;
  - `review_status_scopes_report_links_without_sibling_leakage` fails because no
    association read exists and current scope selection treats SQL text as truth;
  - `review_status_preserves_repeated_and_legacy_attribution` fails because
    evidence is not read and nullable legacy links cannot be represented;
  - `review_status_rejects_invalid_and_stale_cursors` fails because item/review
    cursors and role-cursor pinning do not exist.
- Acceptance criteria:
  - normalized page input represents only canonical UUIDs, limit 1 through 128,
    valid null/non-null cursor combinations, and a checked role cursor;
  - 0, 1, 128, and 129 finding/evidence fixtures page without duplicate or
    omission; totals ignore cursors and each exact `next_after` is independent;
  - one transaction captures the current role cursor, complete current-state
    partition, deterministic first-128 finding summary, and both page results;
  - a changed role cursor is distinguished from invalid page input, while a
    current non-null cursor can restart with null item cursors;
  - parsed parent/child scope includes exact descendant findings and linked
    changes-requested evidence; sibling reports and sibling finding IDs never
    leak, and every unlinked evidence row is excluded from descendants;
  - repeated reports against one snapshot remain distinct by evidence identity
    and link set; association order is ordinal; migrated/unlinked clean and
    changes-requested evidence are exact-scope-only with an empty matching list,
    and legacy finding link fields remain null;
  - stored enum, hierarchy, UUID, sequence, and nullability drift fails closed;
    result construction is bounded before authored strings are materialized;
  - `lifecycle.rs` no longer owns scoped finding SQL, and no public adapter,
    compact renderer, dashboard behavior, event/write path, dependency, schema,
    documentation, root artifact, or unsafe change lands in this task.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::review_status::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::review_report_association_rejects_invalid_links_and_mutation -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::migrated_legacy_review_rows_remain_unlinked -- --exact --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: published P07-C01 candidate at the cycle base; no C02 task
  precedes T01.
- Intended commit: `feat(status): add bounded review record reader`

### P07-C02-T02. Expose attributable pages and bounded summaries through status

- Files/area: `src/coordination/role.rs`, `src/coordination/command_boundary.rs`,
  lifecycle delegation, `src/coordination/read_output.rs`, MCP error/schema
  adaptation in `src/coordination/mcp.rs`, new focused
  `src/coordination/mcp_tests/status_readback.rs` and test support, existing
  router-schema/dashboard regression tests, `README.md`, and
  `docs/mcp-reference.md`.
- Intended behavior/outcome: real `coordinator_status` validates the closed page
  request, exposes exact scoped JSON review records and retry semantics, renders
  count-only compact status, accepts more than 128 current findings as a bounded
  prefix, and leaves the existing dashboard consumer unchanged.
- RED evidence:
  - `coordinator_status_pages_review_records_from_current_cursor` fails because
    the real router has no page request or response contract;
  - `coordinator_status_rejects_stale_and_invalid_review_pages` fails because
    compact/pathless/cross-scope/malformed requests and stale cursors have no
    exact public classification;
  - `coordinator_status_summarizes_129_findings_without_corruption` fails because
    the current reader reports a corrupt projection after 128 rows;
  - `compact_status_counts_match_json_current_partition` fails because neither
    format exposes counts/truncation and compact parity has no shared capture;
  - `dashboard_keeps_existing_bounded_current_finding_summary` fails until the
    readback refactor proves the dashboard projection contract is unchanged.
- Acceptance criteria:
  - RMCP schema closes `review_page` and every nested page/item shape, requires
    exactly the fields in P07-S10, preserves nullable legacy bindings, and keeps
    the existing tool inventory and public Rust front door unchanged;
  - `review_page` is accepted only for canonical scoped JSON; omitted/null uses
    null item/review cursors and limit 128; invalid limit/UUID/scope/cursor
    combinations return `invalid_input` without effect;
  - a lifecycle mutation between pages returns retryable
    `stale_review_cursor`; an unchanged cursor completes the walk and a current
    cursor with null item cursors restarts it;
  - JSON returns complete authored fields, exact current/invalidated state,
    independent totals and `next_after`, and no cross-workspace/project/sibling
    rows or association identities;
  - public child-scope readback excludes an ancestor unlinked clean evidence row
    while exact-scope readback retains it with an empty matching list;
  - ordinary JSON and compact status accept 129 current findings, retain exactly
    the prior deterministic first 128 summary items, and expose count 129 plus
    truncation true; compact current evidence counts equal the JSON partition
    from the same captured reader result and contain no authored detail;
  - existing status, correction, promotion, workspace isolation, and compact
    output tests remain green; the dashboard keeps its existing bounded
    current-finding route/view contract with no report model or mutation;
  - focused tests use real MCP routing for request/error/serialization behavior,
    observable role mutation for staleness without sleeps, and C01 row seeding
    only for read states that C03 cannot yet create publicly;
  - documentation states page defaults, cursor restart, scope/legacy attribution,
    bounded summary/counts, and compact/detail separation without claiming C03
    writes or dashboard authority;
  - no event/reducer/report write, schema/migration, dependency, feature,
    generated/root artifact, bundled guidance, or unsafe change lands.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::mcp::tests::status_readback -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo test --offline --locked --lib coordination::dashboard::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::review_status::tests -- --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  - `cargo doc --offline --locked --no-deps`
- Dependencies: P07-C02-T01.
- Intended commit: `feat(status): expose attributable review pages`

## Completion

### Observable cycle acceptance

- Scoped JSON walks complete finding and evidence sets independently at the exact
  captured current role cursor with stable totals, canonical UUID cursors, and
  explicit stale-restart behavior.
- Parsed scope and immutable report links preserve attributable child findings,
  exclude siblings/workspaces/projects, distinguish repeated reports, and keep
  every currently unlinked evidence row explicit and exact-scope-only.
- Existing status summaries succeed beyond 128 current findings as an exact
  first-128 prefix with count/truncation; compact counts and JSON current-state
  partitions agree without exposing authored detail.
- Real MCP request/schema/error behavior is exact, existing dashboard summary
  behavior remains bounded and read-only, and the status reader owns its concern
  outside the lifecycle and assignment-review monoliths.
- Exact v6 storage and migration behavior remain unchanged. No C03 write/replay/
  recovery behavior, root artifact, dependency, feature, public Rust reexport,
  dashboard report model, bundled guidance, or unsafe code change exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::review_status::tests -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::status_readback -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture
cargo test --offline --locked --lib coordination::dashboard::tests -- --nocapture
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

The configured `generated-plans` provider remains confined to its declared
publication stage and is not invoked through the product coordination plane.
Final evidence also includes the exact cycle-range diff, tracked-file inventory
excluding `tmp/`, an owned-Rust unsafe scan, task reviews, and one clean holistic
cycle review.

### Handoff

Publish and remotely verify the clean C02 candidate from `main`. Report the
candidate and observed remote-main SHA, additive review-page request/result
schema, role-cursor and stale-restart contract, report-association read
vocabulary, bounded summary/count behavior, unchanged v6/API/dependency/root
effects, and C03's obligation to add durable authored-clean provenance before
clean evidence may cover descendant scopes.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- User-owned repository state overlaps an owned C02 path and cannot be isolated
  safely.
- The current Turso transaction surface cannot capture cursor, summary/counts,
  and independently paged records as one stable current read without an
  unauthorized schema or dependency change.
