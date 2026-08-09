# P07-C03 Atomic Structured Review Decisions and Recovery Separation

## Header
- Cycle ID: P07-C03
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `acc99d9b20a73de2911a186c431780d219713a1e`
- Reviewed specification:
  `plans/specs/p07-structured-planning-review-evidence.md`
- Specification revision: commit
  `44c5d40bb97cc345278951c29dee67a1b5932fc1`, normalized SHA-256
  `3ea522041632a43b49719f6cf491536fcf68d9937bca85fe36161d7f39188096`
- Specification sections: P07-S01 through P07-S09; P07-S11; P07-S12 decision,
  recovery, and replay states; P07-S13; P07-S14.1 through P07-S14.3; P07-S15;
  applicable P07-S16 contract impacts; P07-S17; P07-S18.
- Reviewed sequence:
  `plans/sequences/p07-structured-planning-review-evidence.md`
- Sequence revision: commit
  `1fb074dbd09c0ac28d6f67120294029eeb7d4b6d`, normalized SHA-256
  `5734060e8379ec9b8dce1e6964bffbe488089ec12d2d401ba214b106ce45da56`
- Sequence entry: P07-C03, Atomic structured review decisions and recovery
  separation.
- Bounded outcome: normalized reports drive distinct atomic role events with
  server-owned IDs, ordered association, exact retry receipts, strict replay,
  and selective reconciliation; planning-review recovery uses one report-free
  event while non-planning submissions retain existing behavior.

## Boundary
### Current evidence

- P07-C02 is published and remotely verified at this cycle base; local, tracking,
  and observed remote `main` agree. User-owned untracked `tmp/` is out of scope.
- Storage remains exact `surgeist-agent:coordination:v6`, digest
  `sha256:ecd732b7f72f120dd1ca11204f87a90635ff11211be9e93cc7098516c46ca490`,
  with immutable evidence, findings, and ordered report associations. C03 adds
  no schema, migration, dependency, feature, target, or public Rust reexport.
- C02 pages finding/evidence records at one role cursor. Links scope changes-
  requested evidence; every unlinked row remains exact-scope-only until C03 adds
  a durable authored-event discriminator.
- Submit has outcome/free-form summary but no report/receipt, validates current
  assignment before retry lookup, and cannot recover success after state moves.
- The existing planning-review transition atomically derives return/acceptance.
  Historical report-free events remain replayable but must not be newly emitted.
- Admin return/release currently synthesize a reviewer return and expose their
  reason as review content; C03 separates that recovery path.
- `lifecycle.rs`, `mcp.rs`, `findings_reviews.rs`, and `assignment_review.rs` are
  already broad; focused model, orchestration/reducer, and test modules are
  required instead of extending those mixed concerns.

### Resolved decisions, constraints, and non-goals

- A private planning-review model owns semantic disposition/IDs, normalized
  text/findings/reports, canonical JSON/digest input, and the closed outcome
  matrix; invalid normalized states are unconstructible.
- Summary is trimmed, 1..512 UTF-8 bytes, and control-free. Detail normalizes CRLF
  and CR to LF, is trim-nonempty, retains normalized surrounding whitespace,
  permits only LF controls, and is at most 16,384 bytes. Canonical report JSON is
  at most 1 MiB.
- Changes-requested has 1..64 findings and clean has zero. Duplicate
  `(RevisionPath, SectionId)` rejects. Sort by typed numeric revision, section,
  severity rank, summary bytes, and detail bytes; wire order controls nothing.
- Add the optional closed request report and omitted-when-absent receipt from
  P07-S05/S08. Accepted requires clean, returned requires changes-requested, and
  both require null summary; other outcomes/stages require no report.
- Focused lifecycle orchestration and reducer modules own retry, bindings,
  projection SQL, event validation, and reconciliation. Existing monoliths keep
  only delegation/shared infrastructure; extracted boundaries must be substantive.
- New authored decisions emit only `planning_snapshot_returned_with_review` or
  `planning_snapshot_accepted_with_review`, carrying normalized request/retry,
  bindings, generated IDs, reconciliation, and complete result. Legacy variants
  remain replay-only.
- Derive P07-S08's retry key before current-state validation. Typed lookup returns
  zero/one/corruption; equal digest returns the stored result and a changed digest
  is `coordination_rejected`, both without mutation.
- New requests bind every target to one frozen selected revision/section before
  in-transaction UUIDv7 allocation. The reducer validates all event/result/link/
  reconciliation relations before atomically applying every projection effect.
- Test-only checkpoints after evidence, one finding, assignment transition, and
  before metadata prove full rollback; they are diagnostics, not product config
  or coverage inventories.
- Authored clean `recorded_sequence` must match its immutable accepted-with-review
  event. Status joins typed sequence plus command kind, never payload JSON; only
  that clean row covers snapshot descendants. Legacy clean stays exact-scope and
  linked changes-requested scope remains link-derived.
- Clean evidence remains current after promotion; retained open findings block
  before insert. Existing membership invalidation remains exact and never implies
  resolution.
- Planning recovery uses `planning_snapshot_administratively_returned` with the
  validated reason and return reconciliation but no report data/receipt, reusing
  the existing planning-return classification and transaction.
- Return uses supplied context; release derives it as today. The recovery boundary
  revalidates inside the transaction; non-planning calls keep the generic path and
  administrative retry keeps existing no-effect semantics.
- Administrative success is `planning_review_administratively_returned`, detail
  `planning review administratively returned`, with current context/cursor and no
  receipt; reason remains audit-only.
- Focused public submit/recovery test modules use real MCP plus C02 status;
  reachable behavior gets no credit from row seeding or test inventories.
- Update only existing conformance expectations forced by administrative result
  vocabulary. C04 retains new raw stdio report coverage, compiled reconciliation,
  README/MCP/bundled guidance, and root handoff.
- Dashboard remains an unchanged bounded consumer; prove only public finding
  visibility and selective invalidation. Preserve and never inspect `tmp/`; use
  installed offline tooling; all Surgeist-owned Rust remains free of `unsafe`.

## Impacts
- Public API: additive MCP-only `CoordinatorSubmitRequest.review_report` and
  `OperationResult.review_report`; stricter planning-review accepted/returned
  input matrix; dedicated administrative planning-review success operation.
  Tool/resource inventory and `src/lib.rs` reexports remain unchanged.
- Dependencies/features: unchanged.
- Generated artifacts/snapshots: unchanged; source-derived RMCP schemas and help
  tests change, while root-owned API artifacts remain untouched.
- Documentation/examples: no final agent-facing reconciliation in C03. C04 owns
  README, MCP reference, bundled guidance, and raw stdio contract closure.
- MSRV: unchanged at Rust 1.97.
- Schema/migrations/serialization: exact v6 DDL, digest, and v5 migration remain
  unchanged. Three additive role-event variants are introduced; historical
  report-free variants remain replayable but are no longer constructed for new
  planning decisions/recovery.
- Root follow-up/API artifacts: none in this leaf cycle; the reviewed sequence
  retains the post-C04 root handoff.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks
### P07-C03-T01. Define the closed report model and protocol types

- Files/area: new private `src/coordination/planning_review.rs` with focused unit
  tests; minimal module wiring; request/result wire types in
  `src/coordination/role.rs`; operation-result construction defaults in the MCP
  and command boundaries; exact router schema/help tests.
- Intended behavior/outcome: wire reports normalize once into private semantic
  values with closed outcome compatibility, text/count/aggregate bounds,
  duplicate rejection, typed deterministic ordering, canonical request digest
  input, and exact additive request/receipt schemas. No lifecycle or persistence
  behavior lands in this task.
- RED evidence:
  - `planning_review_report_enforces_outcome_and_closed_shape` fails because the
    request has no report and no private normalized model;
  - `planning_review_report_normalizes_text_and_exact_byte_bounds` fails because
    summary/detail types and newline/control validation do not exist;
  - `planning_review_report_orders_typed_targets_and_rejects_duplicates` fails
    because wire order is currently unmodeled and target uniqueness is absent;
  - `planning_review_report_enforces_count_and_aggregate_bounds` fails because
    zero/64/65 and 1 MiB behavior do not exist;
  - the focused router-schema assertion fails because submit/report and
    operation-result/receipt shapes are absent.
- Acceptance criteria:
  - omitted/null reports normalize identically; unknown fields are denied at
    request, report, finding, and receipt levels; disposition, severity, and
    canonical path/section inputs are closed;
  - accepted-clean, returned-changes-requested, completed/blocked-absent, and
    every forbidden report/outcome/summary combination match P07-S05.2 exactly;
  - summary tests cover normalized 1/512/513 UTF-8 byte boundaries and control
    rejection; detail tests cover CRLF/CR normalization, normalized-empty,
    16,384/16,385 UTF-8 bytes, surrounding-whitespace retention, and control
    rejection using multibyte cases where material;
  - changes-requested counts 1 and 64 succeed while 0 and 65 reject; clean zero
    succeeds and clean nonempty rejects; canonical compact report size at and
    above 1 MiB is exact;
  - arbitrary wire order produces typed numeric revision order, severity rank,
    and bytewise text tie-breaking; duplicate targets reject despite other field
    differences;
  - result receipts require evidence/snapshot/disposition/finding IDs when
    present, clean represents an empty ID list, and all existing result builders
    explicitly omit the field;
  - source-derived submit and result schemas/help are exact and closed; no event,
    reducer, status, dashboard, schema/migration, dependency, documentation,
    root-artifact, or unsafe change lands.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::planning_review::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: published P07-C02 candidate at the cycle base; no C03 task
  precedes T01.
- Intended commit: `feat(review): define structured planning report model`

### P07-C03-T02. Persist atomic authored decisions and exact retry receipts

- Files/area: focused lifecycle planning-review orchestration and reducer modules;
  minimal role-event dispatch and transaction-boundary wiring; existing v6
  projection helpers; C02 review-status clean-provenance join; focused replay,
  rollback, and status tests with test-only reducer checkpoints.
- Intended behavior/outcome: new authored accepted/returned event variants bind
  normalized reports to the frozen candidate, allocate identities, persist one
  atomic report decision, recover exact successful receipts before current-state
  validation, replay strictly, and make only durable authored clean evidence
  cover its selected descendant scopes.
- RED evidence:
  - `structured_review_event_commits_report_and_reconciliation_atomically` fails
    because no authored report event or v6 projection writer exists;
  - `structured_review_retry_recovers_exact_receipt_before_state_validation`
    fails because a lost successful response currently reaches changed state;
  - `structured_review_rebuild_validates_receipt_links_and_bindings` fails
    because historical events contain no normalized report/result contract;
  - `structured_review_reducer_boundaries_roll_back_without_partial_state`
    fails because no report-specific interruption checkpoints exist;
  - `authored_clean_evidence_covers_selected_descendants_only` fails because C02
    deliberately treats every unlinked clean row as exact-scope-only.
- Acceptance criteria:
  - structured clean acceptance and changes-requested return use distinct closed
    event kinds; new production code cannot construct the historical report-free
    accepted/returned variants;
  - retry key and canonical request digest follow P07-S08 exactly; lookup returns
    zero/one/corruption, equal retry returns byte-equivalent cursor and IDs, and
    changed outcome/disposition/severity/text rejects without effect;
  - semantically equal findings in different wire order are one exact request;
    server identity order equals normalized finding order;
  - every target is bound to the exact frozen candidate revision and section;
    other snapshot/revision/section/workspace/project targets reject before ID
    allocation or mutation;
  - one transaction inserts clean or changes-requested evidence, planning
    findings, ordered links, assignment/reservation/action/lifecycle changes,
    selective invalidations, role cursor, and stored public result; no Git read or
    mutation occurs;
  - retained open findings block clean acceptance before clean evidence insert;
    accepted clean remains current while other review evidence and absent-
    revision findings invalidate under existing reconciliation; no implicit
    resolution occurs;
  - each test-only reducer checkpoint proves full rollback including no consumed
    durable ID, event, evidence, finding, link, assignment, reservation, action,
    lifecycle, or projection-cursor effect;
  - restart exact retry and projection rebuild reproduce byte-equivalent receipt
    and relevant C02 pages; malformed order, IDs, bindings, result, retry digest,
    links, or reconciliation fails closed before partial rebuild; historical
    report-free event fixtures still replay;
  - review status recognizes authored clean provenance only by exact immutable
    event sequence plus closed command kind, includes it for selected descendant
    scope, and continues to keep legacy/unmatched clean exact-scope-only without
    scanning payload JSON;
  - structured logic resides in focused modules; `lifecycle.rs` and
    `findings_reviews.rs` do not gain another mixed implementation; no MCP public
    adapter, administrative recovery, raw stdio, docs/guidance, schema/migration,
    dependency, root-artifact, or unsafe change lands.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::planning_review_replay_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::review_status::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::review_report_association_rejects_invalid_links_and_mutation -- --exact --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P07-C03-T01.
- Intended commit: `feat(review): persist atomic planning decisions`

### P07-C03-T03. Expose public decisions and separate administrative recovery

- Files/area: minimal submit/admin adaptation in `src/coordination/mcp.rs` and
  command boundary; dedicated administrative lifecycle event/reducer delegation;
  focused `src/coordination/mcp_tests/planning_review_submit.rs` and
  `planning_review_recovery.rs`; extracted test support; status/dashboard runtime
  integration tests; only existing conformance expectations directly changed by
  the administrative result vocabulary.
- Intended behavior/outcome: the real MCP submit boundary enforces and returns
  the structured authored decision contract through T02's atomic service, while
  both planning-review recovery operations use an explicit report-free event and
  all non-planning behavior remains compatible.
- RED evidence:
  - `coordinator_submit_records_clean_and_changes_requested_reports` fails
    because the public adapter ignores structured reports and returns no receipt;
  - `coordinator_submit_recovers_equal_retry_and_rejects_changed_retry` fails
    because the adapter validates changed assignment state before receipt lookup;
  - `planning_review_admin_recovery_is_explicit_and_report_free` fails because
    both correction operations synthesize a reviewer return with free-form
    summary;
  - `planning_review_admin_recovery_preserves_errors_and_non_planning_behavior`
    fails until the new branch proves stale/terminal/authority/candidate/
    reservation failures and generic compatibility;
  - `public_review_submission_reaches_status_and_dashboard_projection` fails
    because publicly authored report rows do not yet reach either read consumer.
- Acceptance criteria:
  - real MCP clean flow completes the checked-out review then accepts one clean
    report, returns `detail: clean` plus one evidence ID and no finding IDs, and
    reads back the same authored clean evidence through C02 status;
  - real MCP returned flow accepts 1 through 64 normalized findings directly,
    returns `detail: changes_requested` and normalized-order identities, and
    reads every authored field, binding, and ordered association through C02;
  - missing/forbidden report, non-null planning decision summary, mismatch,
    bounds, duplicate, invalid/out-of-candidate target, stale authority, and
    retained-finding failures have the exact structured error and no state
    effect;
  - simulated lost response exact retry and reordered-equivalent retry return the
    original cursor and identities; changed request under the occupied key is
    non-retryable `coordination_rejected`;
  - resolution, corrected-candidate publication, selective invalidation, clean
    acceptance, and unrelated workspace/project isolation remain observable
    through the public service and C02 page reader;
  - planning-review `return_assignment` and `release_reservation` each emit the
    dedicated administrative event, release/return/reseed exactly as before,
    return the stable administrative operation/detail/current context/cursor,
    and create no evidence, finding, link, disposition, or review receipt;
  - administrative stale, terminal, unauthorized, missing-candidate, and
    non-releasable cases retain their exact existing failure classes without
    report/lifecycle mutation; repeated recovery retains existing no-effect
    semantics;
  - non-planning return/release still uses the existing generic submission path
    and result; historical planning events replay; forced administrative event
    failure rolls back every reconciliation effect;
  - one public changes-requested report appears in the unchanged bounded
    dashboard finding summary, and a selectively invalidated out-of-scope finding
    does not; no private report-row seeding proves either behavior;
  - focused tests call the real MCP entry points and live C02 status/dashboard
    consumers, not private adapter shortcuts or authored test inventories; the
    existing assignment-review monolith does not absorb the new suites;
  - no new raw stdio report scenario, final docs/bundled guidance, dashboard
    report model, schema/migration, dependency, feature, root artifact, public
    Rust reexport, or unsafe change lands.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::mcp::tests::planning_review_submit -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::planning_review_recovery -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::status_readback -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::dashboard_runtime -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `checks/conformance-comprehensive`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  - `cargo doc --offline --locked --no-deps`
- Dependencies: P07-C03-T02.
- Intended commit: `feat(review): separate public review decisions`

## Completion
### Observable cycle acceptance

- Real MCP clean and changes-requested decisions enforce the closed normalized
  report matrix, return server-owned structured receipts, and are completely
  readable through C02 without direct report-row seeding.
- Equal or reordered-equivalent retry recovers the original committed result
  before changed-state checks; changed content under the retry key rejects;
  restart/rebuild preserves the same result and pages.
- Each report event, projection row, association, reconciliation, lifecycle
  effect, and cursor commits or rolls back together. Strict replay rejects every
  contradictory event relation while historical report-free variants remain
  supported.
- Durable new-event provenance enables clean snapshot-ancestor status coverage
  without schema drift, event-JSON scanning, or fabricated legacy association.
- Both planning-review administrative corrections use one explicit report-free
  recovery event and stable public result. Non-planning return/release and all
  existing lifecycle, correction, promotion, isolation, and dashboard behavior
  remain compatible.
- Structured concerns reside in focused model, orchestration/reducer, and test
  modules. C03 introduces no schema, dependency, feature, public Rust, root,
  raw-stdio closure, final guidance, dashboard-model, or unsafe change.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::planning_review::tests -- --nocapture
cargo test --offline --locked --lib coordination::planning_review_replay_tests -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::planning_review_submit -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::planning_review_recovery -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::status_readback -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::dashboard_runtime -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture
cargo test --offline --locked --all-targets
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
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

Final evidence also includes the exact cycle-range diff, tracked-file inventory
excluding `tmp/`, an owned-Rust unsafe scan, one clean task review for each task,
one clean holistic cycle review, and a complete post-review command rerun at the
unchanged candidate.

### Handoff

Publish and remotely verify the clean C03 candidate from `main`. Report the
candidate and observed remote-main SHA, final structured report request/result
and retry/error vocabulary, the three new event kinds, durable authored-clean
scope discriminator, unchanged v6 identity/digest, strict replay/rollback
evidence, and the explicit report-free administrative recovery boundary. Hand
that exact leaf source to C04 for raw stdio, compiled discovery, documentation,
bundled guidance, and root-owned integration-handoff closure.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- User-owned repository state overlaps an owned C03 path and cannot be isolated
  safely.
- Exact retry cannot be derived and recovered from the immutable v6 role ledger
  without a schema/dependency change outside the reviewed specification.
- Durable authored-clean provenance cannot be proven from the new event kind and
  recorded sequence without schema drift, payload-JSON scanning, or guessed
  legacy association.
