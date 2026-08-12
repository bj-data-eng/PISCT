# P09-C04 Reviewed Sequence Declarations And Publication Availability

## Header

- Cycle ID: P09-C04
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `505fffbffa01c7cd36b9ee4e01dbd30ca67b1056`
- Reviewed specification: `plans/specs/p09-agent-usable-coordination-tools.md`
- Specification revision: commit `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`; normalized SHA-256
  `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`.
- Specification sections: applicable P09-S04 shared bounds, authority, control,
  and errors; P09-S09.2; P09-S10.2 sequence ledger, projection, replay, purge,
  and greenfield rules; applicable P09-S10.3 and P09-S10.4; P09-S12 clauses 1,
  2, 7, 9, 10, and 12.
- Reviewed sequence: `plans/sequences/p09-agent-usable-coordination-tools.md`
- Sequence revision: commit `ff302f566d9f9cf2441b51d16504553773e84c57`; normalized SHA-256
  `7ad695363890cdf0b2c5342cefee1687a92b58ae9b5ce4ea1d337273b237fbf4`.
- Sequence entry: P09-C04, Reviewed sequence declarations and publication availability.
- Bounded outcome: move sequence meaning from document content into one
  server-owned declaration/edge graph with atomic authoring, immutable candidate
  and review currentness, deterministic persistence/rendering, and readiness
  derived only from exact verified predecessor publication receipts. A
  declaration remains planning metadata and creates no cycle body or work.

## Boundary

### Current evidence and authority

- Local `main`, `origin/main`, and observed authority-remote `main` are the exact
  cycle base. The worktree and Process audit are clean. P09-C01 is C04's sole
  semantic predecessor and is published; the composed current source also contains
  published C03 and C02, which are implementation baseline only and create no
  C04 compatibility or dependency requirement.
- Sequence semantics currently live in authored document sections. `coordinator_edit`
  accepts only document and action-dependency operations; revision publication
  freezes document content but no declaration digest; planning review freezes a
  project snapshot rather than an explicit sequence graph.
- The current exact greenfield catalog is `surgeist-agent:coordination:v8`.
  Core planning, role, Git, and issue ledgers/projections already rebuild and
  purge, while the Git journal records durable `publication_recorded` facts.
  C04 extends that exact v8 source catalog and compiled digest; it does not add a
  migration, compatibility reader, reset, alias, or new schema-family version.
- `role.rs`, `document.rs`, `planning_store.rs`, `lifecycle.rs`, `planning_review.rs`,
  `schema.rs`, `store/`, `git_publication/`, `git_journal.rs`,
  `renderer.rs`, and `mcp.rs` are the existing owning seams. Public Rust remains
  the intentional `src/lib.rs` front door; root owns no C04 artifact or follow-up.

### Included constraints and decisions

- Authored declarations/edges, normalized edits, immutable candidates, accepted
  current graphs, and availability views are distinct phases.
  Server-owned paths, generations, digests, statuses, and publication bases are
  semantic values; one reducer owns graph validation and deterministic ordering.
- One ordered sequence-author edit request may combine document and sequence
  operations against the same live `S/g`. It validates and accounts for the
  complete final graph and success receipt before one transaction writes anything.
  A nonempty `dependency_operations` list is invalid and inapplicable to sequence
  authoring, so a request that combines dependency and sequence operations writes
  nothing. Declared paths advance the workspace allocation cursor once per
  declaration; every other operation leaves it unchanged. Legacy task dependency
  behavior outside sequence authoring remains unchanged.
- Candidate publication freezes one exact document revision plus canonical graph
  digest. Review assignment, findings, accepted evidence, currentness, and later
  visibility bind that same `S/g`, revision, and digest. Rejected, superseded,
  removed, and prior accepted records remain immutable and addressable but never
  become current or ready.
- Availability is a derived read predicate, not authored state: a declaration is
  current, accepted, unmaterialized, and every explicit predecessor has an exact
  durable publication receipt proving the recorded cycle generation reached and
  was remotely verified at its publication basis. Numeric order never implies an
  edge. C05, not C04, consumes the handoff to expose selectable central-loop work
  and materialize a JIT cycle generation.
- Sequence review/export Markdown is generated deterministically from the frozen
  graph. It is not parsed back as authority and never creates cycle/task Markdown,
  files, commands, bodies, actions, assignments, or reservations.
- Run one Cargo/check process at a time, poll the same yielded process to terminal
  exit, never duplicate it, and finish every worker, review, final, publication,
  and cleanup transition with the Process audit at zero.
- Surgeist-owned code contains no `unsafe` code. There is no approval escape hatch:
  do not add or retain unsafe blocks, functions, traits, impls, extern declarations,
  unsafe attributes, mutable statics, or lint allowances that permit unsafe.

### Non-goals

- No C05 affordances, declaration consumption/materialization, multilevel review,
  or implementation-action creation; no C06 direct PISCT
  reopen/reconciliation; no C07 presentation/dashboard overhaul.
- No document or issue semantic change, free-form child-cycle creation, inferred
  predecessor from numeric/document order, graph parsing from Markdown, planning
  oracle, compatibility migration, reset, cloud authority, root, or sibling work.
- No dependency, feature, RMCP/MCP baseline, MSRV, Git mutation semantics, remote
  publication protocol, dashboard write authority, or unsafe change.

### Process audit

This audit must return zero output. Terminate only a verified process owned by the
current assignment, then rerun it.

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; command=$(ps -p "$pid" -o command=); case "$command" in cargo\ *|*/cargo\ *|rustc\ *|*/rustc\ *|*"$repo/target/"*|*surgeist-agent-mcp*|*mcp_conformance*|*coordination_runtime_contract*|*checks/conformance-comprehensive*|*checks/conformance-stress*|*checks/node-tests*|*node*--test*|*.test.cjs*|*.test.mjs*) ;; *) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); case "$cwd" in "$repo"|"$repo"/*) ps -p "$pid" -o pid=,ppid=,command=; found=1;; "") kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2;; esac; done; test "$found" -eq 0'
```

## Impacts

| Surface | C04 effect |
| --- | --- |
| Public API | Breaking schema change to `coordinator_edit` sequence operations/result and directly coupled publish/review read models; tool names remain exactly 28. |
| Persistence | Extend the exact greenfield v8 catalog with sequence semantic ledger, immutable candidates/status, projections, and receipt linkage; rebuild and purge cover them. |
| Dependencies/features/MSRV | None; preserve current locked graph, features, and Rust 1.97 floor. |
| Generated artifacts | Deterministic sequence review/export rendering and compiled schemas/descriptors change from source; declarations generate no files. |
| Docs/conformance | Only directly coupled MCP, storage, conformance, plugin/help, and bundled-guidance claims close around the C04 contracts. |
| Existing surfaces | Issue/document meaning, concise grammar, runtime admission, publication execution, dashboard behavior, and unrelated public requests/results remain unchanged. |
| Root follow-up | None. C05 receives the published declarations, digest/currentness, and availability-basis contract. |
| Unsafe | Absolutely prohibited in all tracked and non-ignored untracked Surgeist-owned Rust. |

## Tasks

After each T01-T05 focused list, run this exact serialized tail: `cargo fmt --check`,
then `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`,
then the exact Process audit.

### P09-C04-T01. Define closed declaration, edge, edit, and digest models

- Files/area: a private sequence model owner, `role.rs`, `document.rs`, `sha256.rs`,
  `src/lib.rs` reexports only where already public, and focused model,
  digest, serialization, and schema tests. No persistence or routed mutation yet.
- Intended behavior/outcome: separate authored, normalized, candidate, accepted,
  status, and availability phases; encode all bounds/unions and one canonical graph
  digest/render order without allowing callers to construct an invalid graph.
- RED evidence: first add `sequence_models_close_bounds_and_unknown_fields`,
  `sequence_graph_rejects_missing_self_duplicate_and_cycles`, and
  `sequence_digest_is_order_independent_but_semantic`; prove current types cannot
  represent or validate the reviewed declarations/edges.
- Acceptance criteria:
  - exact declaration fields, scalar/list/count/byte limits, same-sequence paths,
    256 active-declaration and 1,024-edge ceilings, and closed five-operation union
    normalize before graph construction;
  - duplicate lists/edges, missing paths, self-edges, cycles, illegal status/edit
    targets, unknown fields, and over-budget request/result candidates fail with
    semantic errors and no lossy string control flow;
  - canonical digest and numeric render ordering depend only on normalized semantic
    meaning; phases and conversions cannot confuse authored edits with accepted state;
  - no public tool inventory, storage, lifecycle, generated file, or dependency change.
- Exact commands, serialized:
  1. `cargo test --offline --locked --lib sequence -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::router_schema -- --nocapture`
- Dependencies: reviewed C04 plan only.
- Intended commit: `feat(sequence): define declaration graph contracts`

### P09-C04-T02. Apply document and sequence authoring atomically

- Files/area: sequence reducer/service, `planning_store.rs`, `lifecycle.rs`,
  `command_boundary.rs`, `transaction_boundary.rs`, `mcp.rs`, `role.rs`, and
  focused direct-service/MCP mutation tests.
- Intended behavior/outcome: extend sequence-author `coordinator_edit` with ordered
  sequence operations, exact cursor rules, final-graph preflight, and the exact
  `sequence_edited` receipt in the same transaction as document edits. Reject a
  nonempty `dependency_operations` list as invalid and inapplicable to sequence
  authoring without changing legacy task dependency behavior elsewhere.
- RED evidence: add
  `document_and_sequence_edit_batch_is_atomic_and_allocates_in_order`,
  `dependency_and_sequence_edit_batch_is_rejected_without_writes`,
  `sequence_edit_stale_or_invalid_graph_writes_nothing`, and
  `sequence_declarations_never_create_cycle_work`; prove the current boundary
  cannot author a graph, reject an inapplicable dependency-plus-sequence batch, or
  avoid creating a body through current child creation.
- Acceptance criteria:
  - `expected_workspace_cursor` is required iff a declaration exists; declared
    paths allocate in operation order, advance the cursor once each, and are never
    reused after remove; all other edits preserve the cursor;
  - document and sequence lists share one live `S/g`, apply in request order,
    preflight the complete result/one-MiB budgets, and commit once or roll back
    every semantic event, projection row, allocation, tombstone, and revision;
  - any nonempty `dependency_operations` list on sequence authoring fails as
    invalid and inapplicable with no semantic event, projection row, allocation,
    tombstone, revision, or cursor movement; dependency-plus-sequence batches fail
    as a unit, while legacy task dependency edits outside sequence authoring retain
    their existing behavior;
  - revise/remove/edge mutations accept only current unmaterialized targets;
    remove tombstones one path and removes incident edges without erasing history;
  - success returns exactly operation/path/generation/workspace cursor/allocated
    paths/sequence digest; stale and invalid failures return the closed existing
    error partition and expose no partial allocation;
  - declaration/edit success creates no cycle entity/document, task, action,
    assignment, reservation, command list, or generated file.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::lifecycle::sequence -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::sequence_edit -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::transaction_boundary_tests -- --nocapture`
- Dependencies: P09-C04-T01 task-clean.
- Intended commit: `feat(sequence): apply atomic declaration edits`

### P09-C04-T03. Persist and replay the exact v8 sequence ledger

- Files/area: `schema.rs`, `database_family.rs`, `store/`, sequence storage/reducer,
  purge/rebuild paths, compiled catalog evidence, and focused restart, replay,
  corruption, catalog, and purge tests.
- Intended behavior/outcome: add append-only edit/candidate/status facts and
  rebuildable current projections to the exact v8 family, with one
  deterministic reducer for live mutation, restart, rebuild, and validation.
- RED evidence: add `sequence_ledger_replays_exact_projection`,
  `sequence_rebuild_rejects_corrupt_graph_or_status`, and
  `sequence_purge_removes_authority_projection_and_receipts`; prove the current v8
  catalog neither stores nor rebuilds sequence declarations.
- Acceptance criteria:
  - authored edits, removed history, immutable candidates, generation/digest
    currentness, materialized status linkage, and publication-basis linkage have
    one append-only authority and derived projection with deterministic equality;
  - restart and full projection rebuild reproduce byte-equivalent current graph,
    statuses, candidates, and digest; missing/extra/divergent rows or impossible
    event order fail closed rather than repairing authority;
  - workspace purge atomically removes all new authoritative/projection/receipt
    rows while another workspace remains isolated;
  - fresh databases initialize only the updated exact v8 catalog/digest; every
    pre-v8, prior-v8-digest, partial, altered, future, unavailable, or corrupt
    family fails without migration, reset, overwrite, or handle publication.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::sequence_replay -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::transaction_boundary_tests -- --nocapture`
- Dependencies: P09-C04-T02 task-clean.
- Intended commit: `feat(storage): persist reviewed sequence authority`

### P09-C04-T04. Bind immutable candidates and planning review currentness

- Files/area: sequence render owner, `planning_store.rs`, `renderer.rs`,
  `planning_review.rs`, lifecycle reducers, `mcp.rs`, document-read
  adapter, and focused publication/review/reopen/currentness tests.
- Intended behavior/outcome: freeze one immutable sequence document revision plus
  graph digest, render it deterministically for review/export, and make a clean
  review accept only that exact generation/revision/digest as current.
- RED evidence: add `sequence_revision_freezes_graph_digest_and_rendering`,
  `sequence_review_accepts_only_exact_candidate`, and
  `rejected_superseded_removed_declarations_stay_immutable`; prove document-only
  revision/review snapshots cannot establish graph currentness.
- Acceptance criteria:
  - document revision publication for `S/g` atomically records the exact immutable
    revision and canonical graph digest; review assignment/prompt/findings bind both;
  - changes requested preserves rejected candidate/history, returns `S/g` to
    authoring, and requires a new semantic edit plus new revision/digest; exact
    accepted review alone marks generation/digest current;
  - reauthoring copies the prior reviewed future graph, permits only unmaterialized
    declarations/edge targets, and acceptance supersedes only prior future state;
  - deterministic review/export Markdown contains all and only frozen declarations
    and explicit edges in numeric order and is never an editable or parsed authority;
  - draft, rejected, removed, and superseded declarations are absent from current
    visibility, with prior immutable generations still addressable.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::planning_review -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::sequence_review -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::review -- --nocapture`
- Dependencies: P09-C04-T03 task-clean.
- Intended commit: `feat(sequence): accept exact reviewed generations`

### P09-C04-T05. Derive readiness from verified publication receipts

- Files/area: sequence availability projection, lifecycle queries,
  `git_publication/`, `git_journal.rs`, status/read adapters,
  and focused publication, replay, concurrency, and availability tests. Do not
  expose C05 selection or materialization.
- Intended behavior/outcome: derive current ready declarations only from explicit
  edges and exact durable predecessor cycle-generation publication receipts, while
  preserving independent roots and immutable prior materializations.
- RED evidence: add
  `sequence_availability_requires_exact_verified_predecessor_receipts`,
  `sequence_availability_ignores_numeric_and_lineage_order`, and
  `stale_generation_or_publication_basis_exposes_no_ready_declaration`; prove the
  current service has no declaration readiness predicate.
- Acceptance criteria:
  - a current accepted unmaterialized root is ready; a dependent is ready iff every
    declared predecessor's recorded cycle generation has the exact consumed
    authority-remote publication receipt and verified object/basis required by the
    declaration generation;
  - C03/C02 ancestry and numeric path order do not satisfy undeclared edges; missing,
    stale, retryable, fsck-only, cancelled, superseded, foreign-workspace, or
    mismatched generation/digest/remote/object facts never satisfy readiness;
  - accepted reauthoring recomputes only future availability; materialized paths,
    their sequence generation/digest/publication basis, and prior receipts remain
    immutable and unavailable for rematerialization;
  - query ordering is deterministic and replay agrees with live state; readiness
    performs no write and creates no lifecycle body/action/assignment/file;
  - C05 receives a narrow internal availability contract without C05 public
    affordance, selection, retry receipt, or cycle-creation behavior.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::lifecycle::sequence_availability -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::git_publication_tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::mcp_tests::sequence_availability -- --nocapture`
- Dependencies: P09-C04-T04 task-clean.
- Intended commit: `feat(sequence): derive publication-backed readiness`

### P09-C04-T06. Close transport, catalog, docs, and guidance agreement

- Files/area: `mcp.rs`, `role.rs`, `tool_registry.rs`, `tests/conformance/`, Node
  clients/fixtures, compiled descriptor/catalog fingerprints, README, directly
  coupled `docs/`, plugin/help metadata, bundled coordination guidance, and
  `checks/guidance-validation`. Production changes are limited to evidenced
  T01-T05 integration gaps.
- Intended behavior/outcome: prove atomic editing, frozen review, v8 replay,
  immutable status, deterministic export, and readiness through
  direct/raw/follower boundaries while keeping the 28-name inventory and unrelated
  surfaces unchanged.
- RED evidence: raw/Node/schema fixtures currently know no `sequence_operations`,
  graph digest, or sequence ledger/catalog rows. Capture those exact failures before
  adapting fixtures/docs; do not manufacture a production RED for unchanged tools.
- Acceptance criteria:
  - compiled schemas deny unknown fields and expose the exact mixed-edit cursor and
    receipt rules; direct/raw/follower scenarios prove success, stale/invalid
    no-write, immutable review, restart/rebuild/purge, and availability partitions;
  - catalog identity/digest, event/projection vocabulary, deterministic rendering,
    descriptors, CLI help, README/storage/MCP/conformance docs, plugin, and bundled
    guidance agree and state that declarations create no cycle work;
  - exact 28-tool discovery, issue/document semantics, concise grammar, request-local
    admission, one-writer cleanup, existing dashboard behavior, and publication
    execution remain unchanged except their directly coupled C04 evidence;
  - all spawned processes are terminal and no C05-C07 behavior or root artifact lands.
- Exact commands:
  1. `SURGEIST_CONFORMANCE_SCENARIO=reviewed-sequence-publication-availability cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  2. `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  3. `checks/conformance-comprehensive`
  4. `checks/conformance-stress`
  5. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  6. `checks/node-tests`
  7. `checks/guidance-validation 505fffbffa01c7cd36b9ee4e01dbd30ca67b1056`
  8. `checks/plugin-validation`
  9. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
  10. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_edit --help`
  11. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_publish --help`
  12. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_submit --help`
  13. `cargo doc --offline --locked --no-deps`
  14. `cargo fmt --check`
  15. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  16. the exact Process audit.
- Dependencies: P09-C04-T05 task-clean.
- Intended commit: `docs(sequence): close reviewed declaration contract`

## Completion

### Observable cycle acceptance

- One bounded mixed edit atomically declares, revises, removes, adds edges, and
  removes edges against one live sequence generation; invalid graphs, stale guards,
  and over-budget requests/results write nothing and allocate nothing observable.
- Immutable candidate/review identity is exactly sequence generation, document
  revision, and graph digest. Only the latest clean-accepted graph is current;
  rejected, superseded, removed, and materialized history remains immutable.
- Live, restart, rebuild, and purge agree under the exact updated v8 catalog.
  Availability follows explicit edges and exact verified predecessor publication
  receipts only; declarations/export rendering never pre-create cycle work/files.

### Review, final gates, publication, cleanup, and C05 handoff

1. Change only plan status to `in_progress` before T01. Execute T01 through T06
   serially. Give each task to a fresh `surgeist-worker`, commit one logical range,
   run its exact commands and Process audit, then obtain a fresh full-task-range
   `surgeist-task-reviewer` `CLEAN` verdict. Findings use fresh worker fix commits
   and fresh complete-range re-review before the next task.
2. After every task is clean, make a separate status-only `complete` commit. Run
   this final list exactly in order, one process at a time, waiting for terminal
   exit and running the Process audit afterward:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/guidance-validation 505fffbffa01c7cd36b9ee4e01dbd30ca67b1056
checks/plugin-validation
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_edit --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_publish --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_submit --help
cargo doc --offline --locked --no-deps
git fsck --full --strict
sh -c 'pattern="#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:\"[^\"]*\")?\s*\{"; status=0; git grep -n -P "$pattern" -- "*.rs" || status=$?; test "$status" -eq 1 || exit 1; status=0; rg -n --pcre2 "$pattern" --hidden --glob "*.rs" --glob "!.git/**" --glob "!target/**" . || status=$?; test "$status" -eq 1'
```

3. Inspect `git status --short`, `git diff --check`, every ordered task span, the
   complete cycle range, compiled catalog/descriptors, deterministic render output,
   and owned-file inventory. Any source-changing gate or inspection failure returns
   the plan to `in_progress` and the affected task through a fresh worker/reviewer
   loop before a new status-only `complete` commit and repeated final gates.
4. Obtain a fresh `surgeist-holistic-reviewer` `CLEAN` verdict over the exact cycle
   range and canonical task evidence. Resolve every finding through the affected
   task loop, then repeat completion status, final gates, and holistic review.
5. On the immutable holistic-clean head, rerun the final list and Process audit.
   Reconcile authority `main` only through the publication gate; fast-forward
   publish with lease, fetch, and prove local `main`, its tracking ref, and observed
   remote `main` agree. Never rewrite remote history.
6. Only after remote readback and a zero Process audit, record `du -sk target`, run
   `cargo clean --offline --locked` as the sole Cargo process, record Cargo's exact
   removed file/byte count, prove the worktree clean and `target` absent, and rerun
   the Process audit at zero.
7. Handoff C05 the candidate/remote SHA; reviewed spec, sequence, and C04 digests;
   task spans and RED/GREEN/review evidence; exact declaration/edge/edit schemas;
   sequence generation/digest and status/currentness rules; accepted rendering;
   publication-receipt availability basis; v8 catalog identity/digest; unsafe and
   process evidence; and Cargo cleanup count. Do not hand off a pre-created C05
   cycle, task, action, command, or generated file.

### Genuine blockers

- The current publication ledger cannot prove an exact predecessor cycle generation,
  authority-remote target, and verified published object without changing the
  reviewed publication contract outside C04.
- One atomic mixed edit cannot preserve both server-owned path allocation and
  no-write failure semantics within the reviewed one-MiB bounds.
- Completion would require a migration/reset/compatibility path, new dependency or
  feature, C05+ semantics, root/sibling work, Surgeist-owned `unsafe`, an unowned
  process/state mutation, or non-fast-forward publication authority.
