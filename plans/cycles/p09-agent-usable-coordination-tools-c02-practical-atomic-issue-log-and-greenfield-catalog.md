# P09-C02 Practical Atomic Issue Log And Greenfield Catalog

## Header

- Cycle ID: P09-C02
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `23a6fe515dcfaca4cfdc499bc336f6b3a9e25efa`
- Reviewed specification: `plans/specs/p09-agent-usable-coordination-tools.md`
- Specification revision: commit `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`; normalized SHA-256
  `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`.
- Specification sections: issue-facing P09-S04; P09-S05; the P09-S07 ASCII
  JSON-string grammar; P09-S10.2 issue and greenfield persistence; P09-S10.3
  issue/public API effects; applicable P09-S10.4 seams and proof outline;
  P09-S11 issue guidance; P09-S12 clauses 1 through 4 and 9 through 12.
- Reviewed sequence: `plans/sequences/p09-agent-usable-coordination-tools.md`
- Sequence revision: commit `ff302f566d9f9cf2441b51d16504553773e84c57`;
  normalized SHA-256
  `7ad695363890cdf0b2c5342cefee1687a92b58ae9b5ce4ea1d337273b237fbf4`.
- Sequence entry: P09-C02, Practical atomic issue-log surface and greenfield
  catalog.
- Bounded outcome: replace the development v7 migration family and the
  `coordinator_issue`/legacy `issue_read` pair with one fresh-only exact catalog
  and the closed, bounded, atomic `issue_create`, `issue_search`, replaced
  `issue_read`, and `issue_update` contracts. The compiled registry ends at 28
  exact tools; issue state remains independent from planning and lifecycle.

## Boundary

### Entry evidence

- P09-C03 is clean-reviewed, published, and remotely verified: local `main`,
  `origin/main`, and observed remote `main` equal the cycle base. Its cleanup
  removed 54,061 files and 59.3 GiB; `target` is absent and the Process audit is
  zero.
- The exact 26-tool router exposes `coordinator_issue` and a list/detail
  `issue_read`. Current issue tables, mutation receipts, replay, rebuild, purge,
  and dashboard projection belong to the v7 catalog and lack the P09-S05 labels,
  attributes, references, bulk rows/actions, search ordering, and complete
  preflight receipts.
- C03 supplies the canonical concise variable-token and `--next` grammar used by
  `issue_search`. C01 supplies stateless MCP 2026-07-28 request admission and the
  shared leader-owned writer; C02 changes neither contract.

### Resolved cycle constraints

- This is greenfield storage work. The new exact catalog accepts only itself or
  an absent database. Exact v7/v6/v5, partial, modified, unknown, future, and
  corrupt catalogs fail without migration, reset, overwrite, or partial publish.
- Issue identity is server-owned UUIDv7. Attachment is one immutable existing
  P/I/S/C/T path, including completed or archived entities. References remain
  evidence and never become dependencies or authority.
- Mutation preflight assigns every candidate identity and derives the complete
  canonical request, provisional states, events, projection rows, cursor,
  revisions, and success receipt before the first authoritative write. Request
  and response each remain within 1,048,576 bytes.
- Receipt lookup precedes live guards. Exact normalized retries return the
  original byte-equivalent result after later progress; changed requests must
  satisfy current authority, workspace cursor, issue revisions, transitions,
  and no-op rules and otherwise write nothing.
- Search uses literal ASCII-case-insensitive matching only. Scope ancestry is
  parsed, filter and sort unions are closed, complete ordering precedes paging,
  and every continuation binds the normalized first page plus issue cursor.
- Run one Cargo/check process at a time, poll the same yielded process to terminal
  exit, never duplicate it, and finish every transition with the Process audit at
  zero.

### Non-goals

- No sequence declarations/materialization (C04), multilevel review or central
  affordances (C05), PISCT reconciliation (C06), final shared-presentation or
  dashboard redesign (C07), root integration, sibling work, or installed-skill
  maintenance.
- No human-readable or caller-supplied issue ID, issue type taxonomy, automatic
  issue-to-task conversion, dependency edge, regex/query AST/FTS surface, cloud
  sync, external tracker, migration, compatibility alias, reset command, or
  simultaneous text/JSON success.
- No RMCP/MCP, one-writer runtime, Git authority, document, planning, review,
  publication, dependency, feature, MSRV, or unsafe change.

### Process audit

This exact audit must return zero output:

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; command=$(ps -p "$pid" -o command=); case "$command" in cargo\ *|*/cargo\ *|rustc\ *|*/rustc\ *|*"$repo/target/"*|*surgeist-agent-mcp*|*mcp_conformance*|*coordination_runtime_contract*|*checks/conformance-comprehensive*|*checks/conformance-stress*|*checks/node-tests*|*node*--test*|*.test.cjs*|*.test.mjs*) ;; *) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); case "$cwd" in "$repo"|"$repo"/*) ps -p "$pid" -o pid=,ppid=,command=; found=1;; "") kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2;; esac; done; test "$found" -eq 0'
```

## Impacts

| Surface | C02 effect |
| --- | --- |
| Public API | Breaking issue-family request/result models; remove `CoordinatorIssue`, add `IssueCreate`, `IssueSearch`, and `IssueUpdate`; replace `IssueRead`; exact tool inventory changes 26 to 28. |
| Persistence | Replace the development v7 migration family with one fresh-only exact catalog containing the final C02 issue ledger, current/activity/search projections, cursors, and receipts. |
| Dependencies/features/MSRV | None; retain the reviewed RMCP 3.1.2 feature graph and Rust 1.97 floor. |
| Generated artifacts | Compiled schemas, descriptors, fingerprints, and conformance fixtures change from authoritative source; no root-owned API artifact exists. |
| Docs/examples | README, MCP/storage/conformance references, plugin metadata, and bundled coordination guidance teach bulk/search/read/update and mutation guards. |
| Dashboard | Preserve the existing bounded read-only issue summary through a private adapter to the new projection; final dashboard presentation remains C07. |
| Root follow-up | None; standalone leaf. C07 consumes the published catalog identity, four issue schemas, and 28-name inventory. |
| Unsafe | Prohibited in every tracked and non-ignored untracked owned Rust file. |

## Tasks

### P09-C02-T01. Close the final issue semantic and wire models

- Files/area: `issues.rs`, `role.rs`, `src/lib.rs`, semantic normalization helpers,
  and focused issue/schema tests; no routed tool behavior yet.
- Intended behavior/outcome: define the closed P09-S05 title/body/reason,
  priority/state, labels, canonical attributes, references, create rows, update
  actions, summaries/guards, search filters/sorts, expanded read/activity, and
  public request/result phases with invalid states unconstructable.
- RED evidence: add `issue_values_normalize_exact_bounds_and_closed_unions`,
  `issue_update_actions_enforce_transition_and_noop_rules`, and
  `issue_public_schemas_are_recursive_closed_and_bounded`; prove current model
  cannot represent labels, attributes, references, bulk rows/actions, or search.
- Acceptance criteria:
  - every P09-S05.2 normalization, byte/node/depth/count bound, UUID/path/object
    identity, reference union, transition, and self/no-op rejection is exact;
  - authored wire, normalized semantic, provisional mutation, persisted event,
    current/activity projection, and public result phases have narrow conversions;
  - request/result schemas deny unknown fields, use i64-safe numeric bounds, and
    expose no presentation selector or caller-supplied identity.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::issue_tests::model -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::issue_tools::schemas -- --nocapture`
  3. `cargo fmt --check`
  4. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  5. the exact Process audit.
- Dependencies: reviewed C02 plan only.
- Intended commit: `feat(issues): define final issue contracts`
### P09-C02-T02. Install one fresh-only exact issue catalog

- Files/area: `schema.rs`, `schema_migration.rs`, `database_family.rs`, `store/`,
  issue storage DDL/query helpers, and focused schema/family tests.
- Intended behavior/outcome: compile one exact post-v7 catalog for the complete C02
  issue ledger, current/activity/search projections, cursor, and receipts; remove
  migration admission and reject every other catalog without mutation.
- RED evidence: add `absent_database_initializes_exact_c02_catalog`,
  `pre_p09_catalogs_fail_without_reset_or_mutation`, and
  `altered_issue_catalog_is_rejected_before_publish`; prove v7 and v5/v6 migration
  entry points still open and mutate predecessor families.
- Acceptance criteria:
  - absent initialization is one atomic publish of the compiled identity, digest,
    metadata, core relations, and final issue relations/indexes/triggers;
  - exact reopen is read-only; v7/v6/v5, partial, extra, altered, future, and
    corrupt catalogs fail closed and leave bytes/metadata unchanged;
  - migration code, predecessor identities, and migration-only fixtures are
    removed; concurrent openers publish or observe the same exact catalog;
  - fresh workspaces start issue cursor zero and no issue state.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::tests::schema -- --nocapture`
  3. `cargo fmt --check`
  4. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  5. the exact Process audit.
- Dependencies: P09-C02-T01 task-clean.
- Intended commit: `feat(storage): replace v7 with fresh issue catalog`
### P09-C02-T03. Preflight and atomically create issue batches

- Files/area: `issue_mutation.rs`, `issue_storage.rs`, issue lifecycle
  event/reducer/transaction wiring, receipt/error mapping, and focused create tests.
- Intended behavior/outcome: normalize, authorize, measure, assign identities,
  derive the complete receipt, and publish 1..=512 ordered creates in one
  transaction with one cursor advance and exact retry semantics.
- RED evidence: add `issue_bulk_preflight_accounts_complete_receipt_before_write`,
  `issue_create_388_row_census_is_atomic_and_recognizable`, and
  `issue_create_retry_is_byte_equal_after_progress`; prove current single-command
  mutation publishes identities before complete batch accounting.
- Acceptance criteria:
  - every attachment/reference is validated after actor authority and before any
    identity/event; input order is preserved while normalized sets/object keys are
    canonical;
  - the 388-row census succeeds when request and receipt fit; 0/513 rows,
    request/result overflow, invalid row/reference, cursor overflow, backend
    interruption, and workspace isolation produce no candidate ID or partial state;
  - success commits all events/current/activity/search/receipt/cursor facts once;
    exact retry returns byte-equivalent success before live guards.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::issue_tests::bulk_create -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::issue_tests::mutation -- --nocapture`
  3. `cargo fmt --check`
  4. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  5. the exact Process audit.
- Dependencies: P09-C02-T02 task-clean.
- Intended commit: `feat(issues): create bounded issue batches atomically`
### P09-C02-T04. Apply atomic updates and durable replay

- Files/area: issue mutation/reducer/storage, lifecycle event admission,
  restart/rebuild/purge paths, transaction boundary, and focused update/replay tests.
- Intended behavior/outcome: apply 1..=128 distinct issue rows and 1..=16 ordered
  edit/comment/transition actions provisionally, advance revisions per action and
  the workspace cursor once, and make ledger recovery deterministic.
- RED evidence: add `issue_update_batch_rolls_back_first_failing_action`,
  `issue_update_retry_and_guards_survive_restart`, and
  `issue_rebuild_purge_and_corruption_are_exact`; prove current one-operation
  receipts and projections cannot represent provisional multi-action histories.
- Acceptance criteria:
  - receipt/authority/cursor/row/action guard order and first-failure recovery are
    exact; changed stale/no-op/illegal requests have no effect;
  - comments retain current classification, edits replace only supplied values,
    transitions follow the closed matrix, and activity revisions are immutable;
  - before-commit rollback, lost acknowledgement, file restart, strict startup,
    full rebuild, purge/reincarnation, and corrupt event/projection/receipt/search
    state preserve exact ledger/projection equality or fail closed.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::issue_tests::bulk_update -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::issue_tests::replay -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  4. `cargo fmt --check`
  5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  6. the exact Process audit.
- Dependencies: P09-C02-T03 task-clean.
- Intended commit: `feat(issues): persist atomic update activity`
### P09-C02-T05. Search complete current issue meaning concisely

- Files/area: `issue_status.rs`, issue search/query projection helpers,
  `read_output.rs`, continuation framing, and focused search tests.
- Intended behavior/outcome: implement literal current-issue search over parsed
  scope, content/classification filters, four exhaustive sorts, ranked excerpts,
  one cursor line, and one copyable guarded continuation.
- RED evidence: add `issue_search_orders_complete_union_before_page`,
  `issue_search_literals_filters_and_excerpts_are_exact`, and
  `issue_search_continuation_stales_after_any_mutation`; prove legacy list reads
  lack query, classification, stable sort tuples, and concise paging.
- Acceptance criteria:
  - all query/filter/attribute/scope unions and bounds are closed; literal `%` and
    `_` stay literal and foreign/unsupported values never leak;
  - relevance/updated/created/priority ordering, UUID tie-break, match choice,
    whitespace collapse, ASCII JSON strings, label grammar, and numeric paths are
    deterministic over the complete union before limit;
  - first page omits cursor inputs, later pages bind the normalized first request,
    sort position, and current issue cursor; stale pages return only fresh recovery;
  - one-MiB accounting reserves continuation and excludes omitted lookahead.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::issue_tests::search -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::read_output::tests::issue -- --nocapture`
  3. `cargo fmt --check`
  4. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  5. the exact Process audit.
- Dependencies: P09-C02-T04 task-clean.
- Intended commit: `feat(issues): search concise current issue pages`
### P09-C02-T06. Read complete issues and immutable activity

- Files/area: issue read/storage service, `role.rs`, result/error mapping, private
  dashboard projection adapter, and focused read/dashboard compatibility tests.
- Intended behavior/outcome: replace legacy list/detail read with one issue-ID
  read returning complete current content, mutation guard, ascending bounded
  activity, and a structured cursor-pinned continuation.
- RED evidence: add `issue_read_returns_complete_current_and_activity`,
  `issue_read_cursor_stales_without_partial_rows`, and
  `dashboard_issue_summary_survives_projection_replacement`; prove legacy query
  unions repeat paths and cannot return P09 content or complete guards.
- Acceptance criteria:
  - first page needs only issue ID and limit; continuation repeats ID, cursor,
    limit, and activity position; attachment resolves only after workspace authority;
  - current attributes/references and ascending activity are complete and bounded,
    mutation guard is exact, first omitted activity is uncharged, and intervening
    mutation stales without rows;
  - not-found/foreign/corrupt/backend failures are closed and no read writes;
    dashboard retains its bounded read-only summary without gaining history or
    mutation authority.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::issue_tests::reader -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::dashboard_projection::tests::issue -- --nocapture`
  3. `cargo fmt --check`
  4. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  5. the exact Process audit.
- Dependencies: P09-C02-T05 task-clean.
- Intended commit: `feat(issues): read complete guarded activity`
### P09-C02-T07. Route the exact four-tool public issue family

- Files/area: `mcp.rs`, `mcp_support.rs`, `role.rs`, `tool_registry.rs`, `src/lib.rs`,
  direct MCP/router/runtime contract tests, and compiled descriptors/fingerprints.
- Intended behavior/outcome: remove `coordinator_issue`, route the four closed
  issue operations through request-local authority and the T03-T06 services, and
  publish one structured or concise result exactly as P09-S04.1 specifies.
- RED evidence: add `issue_registry_is_exactly_create_search_read_update`,
  `issue_mutations_preflight_before_public_write`, and
  `issue_public_pages_copy_guards_without_mirrors`; prove the 26-tool registry and
  old route/schema cannot satisfy the 28-name contract.
- Acceptance criteria:
  - `ToolName`, routes, schemas, annotations, help, CLI discovery, and public Rust
    reexports contain exactly 28 no-alias names and no `CoordinatorIssue`;
  - direct/follower requests revalidate stateless protocol/workspace authority;
    errors expose only the specified guard/recovery and no partial text/JSON mirror;
  - mutation success is closed structured, search is one concise text result, read
    is closed structured, and all complete request/result byte bounds are preflighted.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::mcp_tests::issue_tools -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::router_schema -- --nocapture`
  3. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  4. `cargo fmt --check`
  5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  6. the exact Process audit.
- Dependencies: P09-C02-T06 task-clean.
- Intended commit: `feat(mcp): expose atomic issue log tools`
### P09-C02-T08. Close issue transport, guidance, and catalog agreement

- Files/area: `tests/conformance/`, MCP-speaking Node fixtures, descriptor/help
  fingerprints, README, `docs/`, plugin metadata, bundled coordination guidance,
  `checks/guidance-validation`, and directly coupled dashboard fixtures.
- Intended behavior/outcome: exercise the final issue family through real stateless
  stdio/follower clients and align every executable schema, catalog fact, example,
  guide, and 28-tool inventory without claiming later-cycle behavior.
- RED evidence: capture raw/Node clients sending `coordinator_issue` and legacy
  `issue_read`, catalog tests accepting v7, and guidance validation expecting 26
  tools before adapting those exact fixtures and artifacts.
- Acceptance criteria:
  - raw stdio/follower proves 388-row create, exact retry, multi-action rollback,
    literal search/continuation, expanded activity read, stale guards, byte limits,
    workspace isolation, restart, and zero surviving processes;
  - direct/raw/Node prove exactly 28 names, closed schemas/annotations/fingerprints,
    canonical one-representation results, fresh-only catalog identity/digest, and
    dashboard read-only compatibility;
  - README/MCP/storage/conformance docs, plugin metadata, and bundled guidance
    teach search-before-create, bulk creation, retained guards, expanded read,
    atomic updates, and issue/lifecycle independence; no P08/root handoff remains;
  - guidance validation derives claims from compiled descriptors and executable
    scenarios and contains no suite/completion bookkeeping assertion.
- Exact commands:
  1. `SURGEIST_CONFORMANCE_SCENARIO=atomic-issue-log-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  2. `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  3. `checks/conformance-comprehensive`
  4. `checks/conformance-stress`
  5. `checks/node-tests`
  6. `checks/guidance-validation 23a6fe515dcfaca4cfdc499bc336f6b3a9e25efa`
  7. `checks/plugin-validation`
  8. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
  9. `cargo run --offline --locked --bin surgeist-agent-mcp -- issue_create --help`
  10. `cargo run --offline --locked --bin surgeist-agent-mcp -- issue_search --help`
  11. `cargo run --offline --locked --bin surgeist-agent-mcp -- issue_read --help`
  12. `cargo run --offline --locked --bin surgeist-agent-mcp -- issue_update --help`
  13. `cargo doc --offline --locked --no-deps`
  14. `cargo fmt --check`
  15. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  16. the exact Process audit.
- Dependencies: P09-C02-T07 task-clean.
- Intended commit: `docs(issues): close atomic issue log contract`
## Completion

### Observable cycle acceptance

- One bounded call atomically creates the 388-row census when both byte budgets
  fit; every returned row is recognizable by title/excerpt/classification/path and
  carries its complete next mutation guard without a follow-up read.
- Bulk update is transactionally ordered, exact retry is byte-equivalent, stale or
  invalid changes write nothing, and restart/rebuild/purge/corruption behavior
  preserves the authoritative ledger and complete projections.
- Literal search and expanded read page deterministically with copyable current
  guards; issue state remains independent from planning, eligibility, reviews,
  generation, publication, and dashboard write authority.
- Fresh-only catalog admission, exact 28-tool discovery, direct/raw/follower/Node
  behavior, docs/plugin/guidance, unsafe scan, and process cleanup agree.
### Final gates, publication, cleanup, and handoff

After all eight task ranges are task-clean, make a separate status-only `complete`
commit. Run this exact list serially:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/guidance-validation 23a6fe515dcfaca4cfdc499bc336f6b3a9e25efa
checks/plugin-validation
cargo run --offline --locked --bin surgeist-agent-mcp -- issue_create --help
cargo run --offline --locked --bin surgeist-agent-mcp -- issue_search --help
cargo run --offline --locked --bin surgeist-agent-mcp -- issue_read --help
cargo run --offline --locked --bin surgeist-agent-mcp -- issue_update --help
cargo doc --offline --locked --no-deps
git fsck --full --strict
sh -c 'manifest=$(mktemp); trap '\''rm -f "$manifest"'\'' EXIT HUP INT TERM; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | sort -zu >"$manifest"; test -s "$manifest"; xargs -0 -n 1 sh -c '\''rg -n --pcre2 '\''\'''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'\''\''' "$1"; status=$?; test "$status" -eq 1'\'' sh <"$manifest"'
```

Run the Process audit; inspect every task span, complete cycle diff, compiled
catalog/descriptors, status, and owned-file inventory; then obtain one fresh
`surgeist-holistic-reviewer` verdict over the exact cycle range. Any finding or
source-changing gate returns status to `in_progress` and the affected task to a
fresh worker/reviewer loop before repeating completion and holistic review.

On the exact clean-reviewed head, repeat the final list and Process audit. Publish
the immutable fast-forward candidate to authority remote `main` with lease, fetch,
and prove local/tracking/observed remote `main` agree. After remote readback and a
zero Process audit, record `du -sk target`, run `cargo clean --offline --locked` as
the only Cargo process, record removed files/bytes, prove `target` absent and the
worktree/process audit clean, and hand C07 the candidate SHA, catalog identity and
digest, issue event/projection vocabulary, four schemas, mutation guards/receipts,
28-name inventory, review/gate evidence, and cleanup count.
### Genuine blockers

- The 388-row census cannot fit both independently measured one-MiB budgets under
  the reviewed complete receipt, or one required normalized value cannot be
  represented without weakening P09-S05.
- Exact ledger replay cannot deterministically rebuild the current/activity/search
  projections or preserve receipt-first retry across restart.
- Completion would require migration/reset compatibility, lifecycle authority,
  new dependency/feature, root work, unsafe, or a later-cycle semantic decision.
