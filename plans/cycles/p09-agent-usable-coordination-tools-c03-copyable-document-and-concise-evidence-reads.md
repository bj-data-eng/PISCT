# P09-C03 Copyable Document And Concise Evidence Reads

## Header

- Cycle ID: P09-C03
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `eb2936d264d627f7c8992cb234550938bafc565a`
- Reviewed specification: `plans/specs/p09-agent-usable-coordination-tools.md`
- Specification revision: commit `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`; normalized SHA-256 `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`.
- Specification sections: P09-S01 goals 1 and 3; applicable P09-S02 and P09-S03;
  P09-S04.1 through P09-S04.3; P09-S07; P09-S08; applicable P09-S10.3 and
  P09-S10.4; P09-S12 clauses 1, 2, 5, 6, 11, and 12.
- Reviewed sequence: `plans/sequences/p09-agent-usable-coordination-tools.md`
- Sequence revision: commit `ff302f566d9f9cf2441b51d16504553773e84c57`; normalized SHA-256 `7ad695363890cdf0b2c5342cefee1687a92b58ae9b5ce4ea1d337273b237fbf4`.
- Sequence entry: P09-C03, Copyable document and concise evidence reads.
- Bounded outcome: make document search/read locators, bases, paging, exact body frames, and UTF-8 chunks directly reusable; convert dependency, Git, generation preview, commit validation, and help reads to their one concise deterministic result without changing domain authority or later P09 lifecycle work.

## Boundary

### Current evidence

- P09-C01 is clean-reviewed and remotely verified: local `main`, `origin/main`, and observed remote `main` equal the cycle base. Its post-publication clean removed 23,416 files and 24.1 GiB; `target` is absent and the Process audit is zero.
- `DocumentReadRequest` is `{path,offset,limit,body_limit_bytes,format}` and `DocumentSearchInput` is `{path,query,limit,excerpt_bytes,include_revisions,format}`. Results expose verbose structured document/section fields and a separate compact summary; neither result provides a copyable guarded source/locator continuation.
- `read_output.rs` owns the shared `summary|json` switch and verbose renderers.
  C03 removes selectors only from operations named here; `ReadFormat` remains
  temporarily for unconverted C02/C05/C06/C07 consumers and is removed in C07.
- Existing literal search already escapes SQL metacharacters and enforces candidate,
  identity, selected-byte, payload, and numeric-order bounds. C03 replaces its
  public basis, selection, ordering, excerpt, paging, and accounting contract; it
  does not add regex, FTS syntax, or another query engine.
- `git_evidence` currently returns direct and recursive evidence together;
  generation preview is structured; `commit_validate` and `tool_help` retain
  presentation selectors. Dependency rows are not one authoritative topological
  display shared with eligibility.
- The public registry remains exactly 26 tools. C03 changes request/result schemas
  for existing tools but adds or removes no tool name, dependency, feature, schema
  version, database relation, lifecycle event, or dashboard route.

### Included constraints and decisions

- One private concise-output owner implements the exact P09-S07 ASCII JSON-string,
  source token, locator token, continuation line, response byte accounting, and
  body-frame primitives. Other renderers construct typed rows and use that owner;
  they do not duplicate escaping or delimiter rules.
- Document bases and continuations are closed semantic types. Draft guards bind
  generation plus ordered draft-basis digest; immutable revisions remain stable;
  assignment/snapshot guards and continuation cursors are validated before rows.
- Search stays one ASCII-case-insensitive literal substring operation. It scans
  only the closed basis and bounded fields, orders the complete eligible union,
  charges emitted material only, and postflights an empty result without running
  a second search.
- Document bodies remain raw UTF-8 inside declared byte-count frames. Page and
  chunk boundaries are UTF-8 boundaries; continuation JSON is complete and never
  splits a body frame.
- Dependency display is `precedent -> dependent`, stable topological waves, then
  numeric path order. The same parsed graph supplies eligibility and display;
  invalid or divergent topology fails closed.
- Git evidence selects exactly one `direct|recursive` aggregation and preserves
  captured span/commit topology. Generation `apply` stays structured/destructive;
  only `preview` becomes concise. `tools/list`, not `tool_help`, remains descriptor
  and schema authority.
- Run one Cargo/check process at a time, poll the same yielded process to terminal
  exit, never duplicate it, and end every task/review/final/publication transition
  with the Process audit at zero.

### Non-goals

- No issue tools/catalog (C02), sequence declarations (C04), central/review graph
  (C05), PISCT reopen (C06), final shared-presentation cleanup/dashboard (C07), or
  root/sibling work.
- No regex, query AST, fuzzy/vector search, raw SQL/FTS surface, simultaneous
  text/JSON success, caller-selected format, human-readable ID, or prescriptive
  universal next call.
- No persistence catalog/migration, lifecycle, reservation, review, publication,
  one-writer runtime, dashboard HTTP, dependency, feature, MSRV, or unsafe change.

### Process audit

This audit must return zero output. Terminate only a verified process owned by the
current assignment, then rerun it.

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; command=$(ps -p "$pid" -o command=); case "$command" in cargo\ *|*/cargo\ *|rustc\ *|*/rustc\ *|*"$repo/target/"*|*surgeist-agent-mcp*|*mcp_conformance*|*coordination_runtime_contract*|*checks/conformance-comprehensive*|*checks/conformance-stress*|*checks/node-tests*|*node*--test*|*.test.cjs*|*.test.mjs*) ;; *) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); case "$cwd" in "$repo"|"$repo"/*) ps -p "$pid" -o pid=,ppid=,command=; found=1;; "") kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2;; esac; done; test "$found" -eq 0'
```

## Impacts

| Surface | C03 effect |
| --- | --- |
| Public API | Breaking existing MCP request/result schemas for the named read operations; crate-public `ReadFormat` remains until C07 and no tool name changes. |
| Dependencies/features | None; exact RMCP 3.1.2 four-feature graph and Rust 1.97 remain unchanged. |
| Generated artifacts | None persisted; compiled schemas/descriptors and Markdown generation output are tested from source. |
| Docs/examples | README, MCP/conformance guidance, plugin help, and bundled coordination guidance describe the copyable concise contracts. |
| Persistence/dashboard | Existing v7 data and dashboard behavior remain unchanged; C03 may add private read projections/queries but no relation or authoritative write. |
| Root follow-up | None; standalone leaf only. C02, C05, and C07 consume the published grammar and schema basis. |
| Unsafe | Prohibited in all tracked and non-ignored untracked owned Rust. |

## Tasks

### P09-C03-T01. Own the bijective concise grammar and converted read envelopes

- Files/area: new private `src/coordination/concise_output.rs` (or equally narrow
  owner), `role.rs`, `read_output.rs`, `mcp_support.rs`, `mcp.rs`, `tool_registry.rs`,
  module wiring, and focused model/router tests. Later tasks use this owner rather
  than adding local escaping or paging implementations.
- Intended behavior/outcome: encode line-safe JSON strings, closed source/locator
  tokens, exact response-byte budgets, and one complete continuation; remove
  `format`/`summary` selectors from only C03-converted request schemas and make
  success construction incapable of returning duplicate text and structured data.
- RED evidence: before production changes, add real model/schema tests named
  `concise_variable_tokens_are_bijective_and_line_safe`,
  `continuation_is_one_complete_ascii_json_request_line`, and
  `converted_requests_reject_presentation_selectors`; prove the current renderers
  lose/delimit variable text or current schemas admit `format`.
- Acceptance criteria:
  - all P09-S07 escapes, controls, non-ASCII scalars, surrogate pairs, LF, quote,
    backslash, and delimiter-looking strings round-trip without another row;
  - bare source/locator/enum/digest tokens accept only their closed ASCII grammar;
  - continuation construction accepts one registered tool plus one schema-valid
    complete request, orders keys by schema, ends with exactly one LF, and rejects
    any over-budget or embedded-row representation;
  - exact UTF-8 accounting includes every emitted byte and reserves continuation
    before retaining a row/frame; omitted lookahead is not charged;
  - converted request/result schemas are closed and single-representation while
    unconverted tools retain their current `ReadFormat` behavior until C07;
  - no tool inventory, domain authority, persistence, docs, dependency, or unsafe
    change.
- Exact commands, serialized:
  1. `cargo test --offline --locked --lib coordination::concise_output::tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::router_schema -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::read_output::tests -- --nocapture`
  4. `cargo fmt --check`
  5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  6. the exact Process audit.
- Dependencies: reviewed C03 plan only.
- Intended commit: `feat(reads): define canonical concise framing`

### P09-C03-T02. Make literal document search return copyable guarded pages

- Files/area: `search.rs`, `planning_store.rs`, document/source query helpers,
  `role.rs`, `mcp.rs`, focused document/search and MCP tests; use T01 framing.
- Intended behavior/outcome: implement the closed search basis/query/filter/page
  contract, copyable source and section locators, deterministic match-centered
  excerpts, complete-union ordering, continuation currentness, and exact bounds.
- RED evidence: add front-door tests `document_search_locators_copy_into_read`,
  `document_search_draft_continuation_stales_on_basis_change`,
  `document_search_orders_complete_union_before_page`, and
  `document_search_empty_literal_result_is_a_useful_success`; prove current path/
  query requests and verbose views cannot satisfy the closed basis or continuation.
- Acceptance criteria:
  - all basis/source/query/fields/kinds/archive unions are closed, normalized, and
    bounded exactly as P09-S07; explicit revisions are distinct and numerically
    ordered where hierarchy order applies;
  - assignment, accepted, candidate, drafts, and explicit-revision bases bind the
    exact authority/currentness facts before search; foreign facts do not leak;
  - literal ASCII-case-insensitive matching includes literal `%` and `_`, searches
    only requested fields/kinds/archive state, and an empty match succeeds with no
    fabricated row or second query;
  - ordering is exact title, exact heading, other title, other heading, body, then
    numeric document/section; page selection occurs only after complete ordering;
  - excerpts retain the match, roughly five surrounding words, max 512 UTF-8 bytes,
    and use only leading/trailing `...` for clipping;
  - candidate/count/identity/scanned/result ceilings and continuation stale/error
    partition are exact; only emitted bytes are charged and no partial row escapes.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::document_tests::search -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::document_tools::search -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::search::tests -- --nocapture`
  4. `cargo fmt --check`
  5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  6. the exact Process audit.
- Dependencies: P09-C03-T01 task-clean.
- Intended commit: `feat(documents): return copyable search locators`

### P09-C03-T03. Read exact outlines and UTF-8 body chunks

- Files/area: `document.rs`, `planning_store.rs`, private document-read/query
  helpers, `role.rs`, `mcp.rs`, `read_output.rs`, focused document/MCP tests.
- Intended behavior/outcome: resolve copied search selectors against exact sources,
  emit minimal outlines or counted section-body frames, and page/chunk without
  truncating, duplicating, or delimiter-scanning body content.
- RED evidence: add `document_read_copied_selectors_reconstruct_exact_bodies`,
  `document_read_utf8_chunks_are_contiguous_and_bijective`,
  `document_read_frame_ignores_delimiter_looking_body`, and
  `document_read_mutable_guard_stales_while_revision_stays_stable`; prove current
  offset/body-limit view cannot provide guarded selections or exact reconstruction.
- Acceptance criteria:
  - outline and 1..=128 ordered section selections accept only copyable T02
    source/locator pairs, reject duplicates, and resolve the entire first-page
    basis atomically;
  - outline rows omit repeated metadata/internal IDs; section headers and raw body
    frames exactly follow P09-S07 byte-count grammar, including empty/trailing-LF
    and embedded apparent-header bodies;
  - ordinary pages stop only between complete rows/frames and reserve continuation;
    an indivisible oversized first body yields exactly one nonempty UTF-8-aligned
    chunk; concatenated half-open ranges reconstruct exact bytes;
  - continuations repeat the complete normalized selection, bind read basis/body
    digest/index/offset, and stale mutable sources without disturbing immutable
    revision reads;
  - invalid/not-found/stale/query-too-broad/response-too-large distinctions expose
    no partial body or foreign data and perform no write.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::document_tests::read -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::document_tools::read -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::document::tests -- --nocapture`
  4. `cargo fmt --check`
  5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  6. the exact Process audit.
- Dependencies: P09-C03-T02 task-clean.
- Intended commit: `feat(documents): stream exact section body frames`

### P09-C03-T04. Align dependency topology and selected Git evidence

- Files/area: lifecycle dependency graph/query helpers, `role.rs`, `git_store.rs`,
  `git_span.rs`, `read_output.rs`, `mcp.rs`, focused dependency/Git tests.
- Intended behavior/outcome: derive eligibility and displayed dependency rows from
  one validated graph, and return exactly one captured `direct|recursive` Git
  evidence aggregation with subjects, change kinds, stable pages, and line-safe text.
- RED evidence: add `dependency_display_matches_eligibility_topological_waves`,
  `dependency_display_rejects_projection_disagreement`,
  `git_evidence_requires_one_aggregation`, and
  `git_evidence_pages_only_between_complete_commits`; prove current document/status
  dependency views and dual Git evidence result violate the one-view contracts.
- Acceptance criteria:
  - every edge renders `precedent -> dependent`; roots and each topological wave
    use numeric path order; self/cycle/missing/illegal/divergent graphs fail closed;
  - the exact graph used for task eligibility supplies the displayed projection;
    completion without accepted task review remains ineligible;
  - Git request requires one closed aggregation, returns its captured scope/span,
    full commit SHA/escaped subject, then escaped `A|M|D|T` paths in preserved
    topology order; it never consults mutable Git to fill missing stored facts;
  - continuation binds the immutable evidence snapshot and stops only between
    complete commits; byte/candidate bounds never yield a partial commit;
  - no Git mutation, reservation, lifecycle transition, other read presentation,
    schema catalog, or unsafe change.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::role_tests::dependency -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::git_tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::mcp_tests::evidence_reads -- --nocapture`
  4. `cargo fmt --check`
  5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  6. the exact Process audit.
- Dependencies: P09-C03-T03 task-clean.
- Intended commit: `feat(evidence): render ordered dependency and git facts`

### P09-C03-T05. Make drift, validation, and help meaning-first

- Files/area: `renderer.rs`, generation preview boundary in `mcp.rs`,
  `commit_message.rs`, `tool_registry.rs`, `read_output.rs`, `role.rs`, focused
  renderer/commit/help/schema tests. Apply generation remains structured.
- Intended behavior/outcome: emit exact Git-like drift rows and basis, concise
  commit validation, and semantic tool help without format choice, echoed input,
  recursive schemas, descriptor mirrors, or prescriptive next action.
- RED evidence: add `generation_preview_leads_with_change_kind_and_exact_basis`,
  `commit_validation_is_one_line_safe_result`, and
  `tool_help_is_semantic_not_descriptor_or_next_action`; prove current structured
  preview and summary/JSON validation/help contracts fail these observables.
- Acceptance criteria:
  - preview rows are `A|M|D|? <json-string-path>` then exact `--basis` digests;
    ordering and accounting are deterministic and `?` never authorizes deletion;
  - apply revalidates the preview basis and retains its closed atomic destructive
    receipt plus ordered drift facts; no preview has an authoritative side effect;
  - validation returns `valid` or bounded `invalid` diagnostic rows with code,
    line/hyphen, escaped message, no echoed commit message, JSON mirror, or selector;
  - help derives purpose, schema-valid minimal example, precondition, effect,
    recovery, and related tools from the finalized registry, while omitting schemas,
    output descriptors, format alternatives, and a prescriptive next action;
  - compiled closed schemas/help and exact 26-name inventory agree.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::renderer_tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::commit_message::tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::tool_registry::tests -- --nocapture`
  4. `cargo test --offline --locked --lib coordination::mcp_tests::diagnostic_reads -- --nocapture`
  5. `cargo fmt --check`
  6. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  7. the exact Process audit.
- Dependencies: P09-C03-T04 task-clean.
- Intended commit: `feat(reads): make drift validation and help concise`

### P09-C03-T06. Close raw, Node, schema, and guidance agreement

- Files/area: `tests/conformance/`, MCP-speaking Node tests/fixtures, compiled
  descriptor fingerprints, README, `docs/`, plugin metadata, bundled coordination
  guidance, `checks/guidance-validation`, and directly coupled help fixtures.
  Production changes are limited to an evidenced integration gap in T01-T05 seams.
- Intended behavior/outcome: exercise every C03 contract through real stateless
  stdio/follower clients and align all executable schemas, examples, docs, plugin,
  and guidance without claiming C02/C04+ work.
- RED evidence: raw and Node clients currently send old document/evidence shapes
  and assert structured/dual results; authoritative guidance validation currently
  lacks C03 artifact/schema/grammar predicates. Capture those exact failures before
  adapting fixtures/guidance; do not fabricate production RED.
- Acceptance criteria:
  - raw stdio copies search locator and `--next` JSON into subsequent calls,
    reconstructs chunked exact bodies, proves mutable stale/immutable stable bases,
    and covers empty/not-found/invalid/too-broad/too-large partitions;
  - raw/direct/follower/Node prove line-safe variable fixtures, selected Git pages,
    dependency/eligibility agreement, preview/apply separation, validation, and
    semantic help with no duplicate structured mirror;
  - `tools/list`, closed schemas, annotations, descriptor fingerprints, CLI help,
    plugin, docs, and bundled guidance agree on exactly 26 tools and C03's removed
    selectors; unconverted presentation surfaces remain explicitly transitional;
  - guidance validation derives claims from compiled descriptors and executable
    scenarios, uses the exact cycle base, and tests no suite/completion inventory;
  - all external processes report/reach zero and no C02/C04+ behavior appears.
- Exact commands:
  1. `SURGEIST_CONFORMANCE_SCENARIO=concise-document-evidence-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  2. `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  3. `checks/conformance-comprehensive`
  4. `checks/conformance-stress`
  5. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  6. `checks/node-tests`
  7. `checks/guidance-validation eb2936d264d627f7c8992cb234550938bafc565a`
  8. `checks/plugin-validation`
  9. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
  10. `cargo run --offline --locked --bin surgeist-agent-mcp -- document_search --help`
  11. `cargo run --offline --locked --bin surgeist-agent-mcp -- document_read --help`
  12. `cargo run --offline --locked --bin surgeist-agent-mcp -- git_evidence --help`
  13. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_generate --help`
  14. `cargo run --offline --locked --bin surgeist-agent-mcp -- commit_validate --help`
  15. `cargo run --offline --locked --bin surgeist-agent-mcp -- tool_help --help`
  16. `cargo doc --offline --locked --no-deps`
  17. `cargo fmt --check`
  18. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  19. the exact Process audit.
- Dependencies: P09-C03-T05 task-clean.
- Intended commit: `docs(reads): close concise evidence conformance`

## Completion

### Observable cycle acceptance

- Search locators/continuations paste directly into read, and exact UTF-8 body
  frames/chunks reconstruct every selected body with no silent truncation.
- Mutable bases and pages stale on exact guard changes while immutable revisions
  remain stable; literal search, excerpt, ordering, and all work/result bounds are
  deterministic and charge only emitted material.
- Dependency display and eligibility share one validated graph; selected Git,
  drift, validation, and help results follow their concise line-safe contract;
  every C03 operation has one representation and exact 26-tool discovery remains.

### Review, final gates, publication, and cleanup

1. Change only status to `in_progress` before T01. For T01 through T06 in order,
   use a fresh `surgeist-worker`, commit its logical range, run its exact commands
   and Process audit, then obtain a fresh full-range `surgeist-task-reviewer`
   `CLEAN` verdict. Findings receive fresh worker commits and fresh complete-range
   re-review; rerun acceptance before the next task.
2. After all tasks are clean, make a separate status-only `complete` commit. Run
   this exact final list serially and poll any yielded process:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/guidance-validation eb2936d264d627f7c8992cb234550938bafc565a
checks/plugin-validation
cargo run --offline --locked --bin surgeist-agent-mcp -- document_search --help
cargo run --offline --locked --bin surgeist-agent-mcp -- document_read --help
cargo run --offline --locked --bin surgeist-agent-mcp -- git_evidence --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_generate --help
cargo run --offline --locked --bin surgeist-agent-mcp -- commit_validate --help
cargo run --offline --locked --bin surgeist-agent-mcp -- tool_help --help
cargo doc --offline --locked --no-deps
git fsck --full --strict
sh -c 'manifest=$(mktemp); trap '\''rm -f "$manifest"'\'' EXIT HUP INT TERM; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | sort -zu >"$manifest"; test -s "$manifest"; xargs -0 -n 1 sh -c '\''rg -n --pcre2 '\''\''\''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'\''\''\'' "$1"; status=$?; test "$status" -eq 1'\'' sh <"$manifest"'
```

3. Run the Process audit; inspect status, every ordered task span, the complete
   cycle range, `git diff --check`, compiled descriptors, and owned-file inventory.
   Any source-changing gate returns status to `in_progress` and the affected task
   to fresh worker/reviewer closure.
4. Obtain a fresh `surgeist-holistic-reviewer` `CLEAN` verdict over the exact
   cycle range and canonical task artifacts. Resolve findings through affected
   task review, then repeat completion status, final gates, and holistic review.
5. On the exact reviewed head, repeat the final list and Process audit. Reconcile
   any changed authority `main` only through the publication gate; publish the
   immutable fast-forward candidate with lease, fetch, and prove local/tracking/
   observed remote `main` agree.
6. After remote readback and a zero Process audit, record `du -sk target`, run
   `cargo clean --offline --locked` as the only Cargo process, report Cargo's
   removed file/byte count, prove target state/worktree clean, and rerun the audit.
7. Handoff the candidate/remote SHA, reviewed planning revisions, task spans and
   RED/GREEN evidence, concise grammar/locator/continuation contracts, schema and
   unsafe evidence, process audits, and Cargo removal count to C02, C05, and C07.

### Genuine blockers

- The reviewed source/locator/continuation grammar cannot represent a required
  variable or exact UTF-8 body within the one-MiB result without ambiguity.
- A single authoritative dependency graph cannot preserve current eligibility,
  or captured Git evidence lacks facts required by the specified immutable view.
- Completing C03 would require a new dependency, catalog migration, lifecycle or
  later-cycle semantic change, unsafe, unowned process/state, or non-fast-forward
  publication decision outside this plan.
