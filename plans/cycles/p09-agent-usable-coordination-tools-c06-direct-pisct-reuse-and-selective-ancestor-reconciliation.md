# P09-C06 Direct PISCT Reuse And Selective Ancestor Reconciliation
## Header

- Cycle ID: P09-C06
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `4ad37c5b1067d5e2ce530326991b0ed6f2fcf9d3`
- Reviewed specification: `plans/specs/p09-agent-usable-coordination-tools.md` at `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`, normalized SHA-256 `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`.
- Specification sections: P09-S01 goals 5/6; applicable P09-S04 bounds and authority; P09-S06.4/S06.5; P09-S09.1/S09.3 and sequence constraints in P09-S09.2; applicable P09-S10.2-S10.4; P09-S12 clauses 7-12.
- Reviewed sequence: `plans/sequences/p09-agent-usable-coordination-tools.md` at `ff302f566d9f9cf2441b51d16504553773e84c57`, normalized SHA-256 `7ad695363890cdf0b2c5342cefee1687a92b58ae9b5ce4ea1d337273b237fbf4`.
- Sequence entry: P09-C06, Direct PISCT reuse and selective ancestor reconciliation.
- Bounded outcome: direct reopen advances only one selected closed P/I/S/C/T document generation, opens its exact C/I/P reconciliation chain, selectively invalidates and reseeds current review/generation/publication authority, preserves immutable history and unaffected siblings, and recloses through fresh exact checkpoints. Sequence reopen changes only future unmaterialized declarations and incoming edges.

## Boundary
### Current evidence and authority

- Authority `main`, its tracking ref, and cycle base are identical. P09-C05 is published and remotely verified; its exact action/review graph, checkout receipts, cycle-materialization receipts, and currentness predicates are C06 prerequisites.
- Current `coordinator_reopen` rejects T and opens a P08 parent-re-authoring session for P/I/S/C. That authority permits additive descendants but does not implement the exact direct-generation, selective invalidation, or ancestor-reconciliation receipt in P09-S06.4/S09.3.
- Current exact catalog is `surgeist-agent:coordination:v8`, digest `sha256:17d9c371e8f6e8dbe0750bb18088c3312de7f9eb2823d8ece833e0c08f7d6306`. C06 may replace that exact greenfield catalog and remove obsolete P08 authority; it may not migrate, alias, reset, or retain a second reopen truth.
- Owning seams are public role/MCP models, lifecycle/review/sequence/reopen reducers and services, exact storage/replay/rebuild/purge, transaction/Git currentness, dashboard read projection, conformance, and bundled guidance. Root owns no C06 artifact.

### Included constraints and decisions

- Receipt lookup and full canonical receipt validation precede live guards. Exact normalized retry is byte-equivalent and changed, stale, corrupt, interrupted, or oversized requests write nothing.
- One transaction advances only the selected document from closed `g` to authoring `g+1`; containing current C/I/P documents retain their generation and become `open_reconciliation` only when applicable.
- Invalidation is currentness state, never deletion. All prior documents, findings, Git spans, actions, receipts, generations, and publication facts remain immutable and addressable.
- Only selected and affected ancestor review/action/current project generation/publication authority is invalidated and reseeded. Unaffected sibling receipts/evidence keep exact identities and eligibility.
- P/I/C/T reopen follows the exact P09-S09.3 scope matrix. S reopen copies its prior reviewed graph and may alter only future unmaterialized declarations and edges whose target is future and unmaterialized.
- Reclosure waits for fresh accepted T reviews, then C, I, P review receipts in order. Only fresh accepted P review makes a new project generation and explicitly authorized publication eligible. Sequence-only future changes use S planning review, then I/P review, generation, publication.
- Complete request and result are each preflighted at one MiB; opened reconciliation, invalidated review, and reseeded action collections are each complete, numeric-path ordered, and bounded to 4,096 rows.
- Run one Cargo/check process at a time to terminal exit, never duplicate it, and end every worker/review/final/publication/cleanup transition with the exact zero Process audit.
- All Surgeist-owned Rust `unsafe` constructs and allowances are absolutely prohibited.

### Non-goals

- No C07 final presentation pruning, broad dashboard redesign, final cross-contract reconciliation, root integration, or root-generated artifact.
- No new tool, hierarchy kind, sequence review level, parent-scoped implementation action, migration/reset/compatibility layer, dependency/feature/MSRV change, cloud authority, Git replacement, dashboard write authority, or unsafe code.
- No modification of a materialized cycle through S reopen; existing materialized work changes only through direct C or T reopen.

### Process audit

This audit must return zero output. Terminate only a verified process owned by the current assignment, then rerun it.

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; command=$(ps -p "$pid" -o command=); case "$command" in cargo\ *|*/cargo\ *|rustc\ *|*/rustc\ *|*"$repo/target/"*|*surgeist-agent-mcp*|*mcp_conformance*|*coordination_runtime_contract*|*checks/conformance-comprehensive*|*checks/conformance-stress*|*checks/node-tests*|*node*--test*|*.test.cjs*|*.test.mjs*) ;; *) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); case "$cwd" in "$repo"|"$repo"/*) ps -p "$pid" -o pid=,ppid=,command=; found=1;; "") kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2;; esac; done; test "$found" -eq 0'
```

## Impacts

| Surface | C06 effect |
| --- | --- |
| Public API | Breaking replacement of `coordinator_reopen` request/result semantics for exact direct P/I/S/C/T reuse; tool inventory remains exactly 28. |
| Persistence | Replace exact v8 reopen/session authority with direct reopen receipts, invalidation/reseed facts, reconciliation currentness, and deterministic replay/rebuild/purge. |
| Dependencies/features/MSRV | None; preserve lockfile, feature set, RMCP 3.1.2, and Rust 1.97 floor. |
| Generated artifacts | Compiled schemas/help/fingerprints and exact catalog digest change from owned source. |
| Docs/conformance | Direct MCP, raw stdio, restart/rebuild, Node/dashboard-read, plugin, help, and bundled-guidance reopen contracts change. |
| Root follow-up | None. C07 consumes the published direct-reopen and selective-reclosure contract. |
| Unsafe | Absolutely prohibited in all tracked and non-ignored untracked Surgeist-owned Rust. |

## Tasks

After each focused list, run this exact serialized tail: `cargo fmt --check`, then `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`, then the exact Process audit.

### P09-C06-T01. Define exact direct-reopen and reconciliation contracts

- Files/area: private reopen/reconciliation semantic owner, `role.rs`, existing public reexports only where required, and focused model/schema tests. No route, storage, or mutation.
- Intended behavior/outcome: encode closed normalized P/I/S/C/T reopen commands, complete receipts, selective closure facts, semantic phases, bounds, currentness, and error partition.
- RED evidence: add `direct_reopen_contract_closes_pisct_union_and_bounds`, `reopen_receipt_orders_complete_selective_closure`, and `sequence_reopen_model_forbids_materialized_targets`; prove current parent-only models cannot represent the required transition.
- Acceptance criteria:
  - request is exactly `{path,expected_generation,reason}` with positive generation and normalized reason `1..=2,048` bytes;
  - result and stored receipt bind operation/path/kind/from/to/project/cursor, complete opened/invalidated/reseeded rows, retained sibling count, actor/workspace/incarnation, command digest, and canonical result digest;
  - exact P/I/S/C/T closure phases, sequence editable-basis rules, 4,096-row limits, one-MiB request/result budgets, numeric ordering, duplicates, overflow, and closed errors match P09-S06.4-S06.5/S09.3;
  - no route, ledger, projection, catalog, lifecycle, dependency, or generated artifact changes.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::reopen_contracts -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::router_schema -- --nocapture`
- Dependencies: reviewed C06 plan only.
- Intended commit: `feat(reopen): define direct hierarchy contracts`

### P09-C06-T02. Persist exact reopen authority and selective closure facts

- Files/area: `schema.rs`, database family, reopen storage/reducer, lifecycle event ledger, rebuild/purge, transaction boundary, and focused replay/corruption tests.
- Intended behavior/outcome: replace P08 parent-session authority with one direct-reopen ledger and exact projections for receipt, reconciliation, invalidation, reseed, and selected-generation linkage.
- RED evidence: add `direct_reopen_replays_exact_receipt_and_closure`, `direct_reopen_rejects_missing_extra_or_divergent_authority`, and `direct_reopen_purge_is_atomic_and_workspace_isolated`; prove the current exact catalog owns only the parent-session model.
- Acceptance criteria:
  - append-only facts own command/result bytes, selected prior/new generation, opened ancestor states, invalidated review/generation/publication authority, reseeded actions/prerequisites, and retained-sibling count;
  - one canonical reducer drives live apply, startup, restart, rebuild, validation, and projection comparison; any semantic/canonical/projection disagreement fails closed before mutation;
  - receipt lookup is indexed by complete normalized command and current actor/target authority, validates historical ledger basis independently, and never aliases a changed request;
  - rebuild ordering respects Git/publication and C05 review prerequisites; interruption rolls back all derived projections; purge removes one workspace only;
  - fresh init accepts only the new exact v8 catalog/digest, rejects every other family without migration/reset, and retains no executable P08 parent-session compatibility authority.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::reopen_replay -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::transaction_boundary_tests -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C06-T01 task-clean.
- Intended commit: `feat(reopen): persist selective closure authority`

### P09-C06-T03. Reopen P I C and T with one selective transaction

- Files/area: lifecycle reopen service and reducer, C05 review/action graph, document generations, reservation/Git currentness, project generation/publication authority, and focused scope/concurrency tests.
- Intended behavior/outcome: atomically reopen P/I/C/T according to the exact scope matrix while preserving unaffected siblings and immutable history.
- RED evidence: add `direct_pict_reopen_advances_only_selected_generation`, `direct_task_reopen_preserves_unaffected_sibling_receipts`, and `reopen_retry_rollback_and_concurrent_sibling_progress_are_atomic`; prove current parent sessions reject T and cannot return the selective receipt.
- Acceptance criteria:
  - receipt-first validation and preflight occur before one immediate transaction; selected closed `g` alone becomes authoring `g+1` and applicable C/I/P ancestors become `open_reconciliation` at unchanged generations;
  - exact affected review/action/project generation/publication receipts lose currentness, only live affected reservations release, and replacements wait on exact fresh prerequisites;
  - P/I/C/T matrices match P09-S09.3, including task-scoped work only and no inferred descendant generation advances;
  - unaffected siblings retain exact action/receipt/evidence identities and remain independently eligible during serialized mutations;
  - exact retry is byte-equal; changed/stale/conflicting/oversized/interrupted/corrupt cases and commit-before-ack recovery have exact no-partial-write censuses.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::direct_reopen_tests::scope -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::direct_reopen_tests::atomicity -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::review_graph_tests -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C06-T02 task-clean.
- Intended commit: `feat(reopen): reconcile selected hierarchy closure`

### P09-C06-T04. Reopen sequences from reviewed immutable graphs

- Files/area: sequence reopen lifecycle, candidate/edit authority, declaration/edge projections, materialization currentness, and focused graph/retry tests.
- Intended behavior/outcome: reopen S by copying its prior accepted graph into S/(g+1) and constrain reauthoring to future unmaterialized declarations and incoming edges.
- RED evidence: add `sequence_reopen_copies_exact_reviewed_graph`, `sequence_reauthoring_rejects_materialized_or_published_targets`, and `accepted_reopened_sequence_reconciles_without_rewriting_cycles`; prove current session authority cannot enforce the accepted graph/materialization basis.
- Acceptance criteria:
  - S/g must be closed and its accepted reviewed generation/digest and declaration statuses must validate before S/(g+1) authoring is created;
  - copied editable graph is canonical and byte-stable; removed history remains addressable; only future unmaterialized declarations and edges targeting them may change;
  - materialized/published C generations, materialization receipts, predecessor publication bases, and their identities never change through S reopen;
  - clean S planning acceptance supersedes only prior future graph currentness and opens the I/P reconciliation chain; sequence-only changes seed no C/T work;
  - exact retry, stale graph/materialization races, rollback, restart, rebuild, and corruption are receipt-backed and atomic.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::direct_reopen_tests::sequence -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::lifecycle::sequence -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::sequence_replay -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C06-T03 task-clean.
- Intended commit: `feat(sequence): reopen reviewed future authority`

### P09-C06-T05. Reclose affected descendants and ancestors in order

- Files/area: planning review, task work/review, boundary review graph, submission receipts, generation/publication eligibility, and focused selective-reclosure tests.
- Intended behavior/outcome: progress each reopened generation through fresh exact planning/work/review checkpoints without repeating unaffected sibling work.
- RED evidence: add `reclosure_waits_for_fresh_changed_child_receipts`, `changes_requested_targets_only_exact_current_tasks`, and `fresh_project_review_alone_restores_generation_publication`; prove current closure can reuse invalidated ancestors or over-invalidate siblings.
- Acceptance criteria:
  - planning changes retain selected g+1 authoring and bind findings to the rejected immutable revision; clean planning exposes only exact new/changed task work;
  - boundary changes target only exact current T/g rows, reseed their task work/review and affected C/I/P ancestors, and never create parent implementation;
  - eligibility order is fresh T implementation/review, C review, I review, P review, generation, then explicit publication; S-only change begins at accepted S planning then I/P;
  - invalidated receipts cannot satisfy prerequisites; unaffected current sibling receipts remain sufficient and byte-identical;
  - exact submission retry after later progress, rollback, restart, rebuild, corruption, independent branch progress, and nested reopen conflicts fail closed or reproduce exactly.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::direct_reopen_tests::reclosure -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::planning_review -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::review_graph_tests -- --nocapture`
  4. `cargo test --offline --locked --lib coordination::role_tests::dependency -- --nocapture`
  5. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C06-T04 task-clean.
- Intended commit: `feat(reopen): enforce selective reclosure order`

### P09-C06-T06. Expose exact direct reopen and recovery state

- Files/area: `coordinator_reopen` MCP route, command/error adapters, compiled schema/help, status/recovery and bounded dashboard read projection, plus focused raw-boundary/budget tests.
- Intended behavior/outcome: replace parent-only public behavior with the exact direct PISCT request/result and make current reconciliation inspectable without adding write authority.
- RED evidence: add `coordinator_reopen_routes_all_pisct_and_returns_complete_receipt`, `reopen_boundary_rejects_unknown_null_overflow_without_writes`, and `status_dashboard_show_bounded_current_reconciliation`; prove current route rejects T and returns the obsolete parent-session shape.
- Acceptance criteria:
  - route accepts only the exact closed request, returns one complete structured result, maps P09-S06.5 errors exactly, and preflights request/result before mutation;
  - T/P/I/S/C cases, exact retry after later progress, changed/stale guard, conflicting reconciliation, overflow, and corrupt receipt are indistinguishable across direct service and raw RMCP boundaries;
  - status/recovery and dashboard expose bounded current selected generation, open reconciliation, affected pending actions, and retained sibling count from service projection; reads do not infer history or mutate;
  - compiled discovery remains exactly 28 tools; help/examples are copyable and no obsolete public parent-session fields remain.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::mcp_tests::coordinator_reopen -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::status_tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::dashboard_projection -- --nocapture`
  4. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
- Dependencies: P09-C06-T05 task-clean.
- Intended commit: `feat(reopen): expose exact direct reuse receipts`

### P09-C06-T07. Close direct-reopen conformance and guidance

- Files/area: raw stdio/conformance/Node/runtime fixtures and fingerprints; README, MCP/storage/conformance/dashboard docs; plugin/bundled coordination guidance and validator; obsolete P08 reopen/session presentation residue.
- Intended behavior/outcome: prove all five direct reopen scopes, selective reclosure, persistence, and economical public presentation through the shipped standalone binary.
- RED evidence: add `direct-pisct-reopen-transport`, update exact 28-tool reopen descriptor/help fingerprints, and require the C06 guidance range; prove current fixtures/guidance expose parent-only additive reauthoring.
- Acceptance criteria:
  - raw transport proves P/I/S/C/T reopen matrices, receipt retry/stale rejection, sibling preservation, sequence materialization constraint, reclosure order, restart/rebuild, purge isolation, and zero live processes;
  - direct/raw/follower/runtime/Node schemas and results agree on one exact request, result, error partition, catalog identity/digest, and unchanged 28-tool inventory;
  - dashboard remains bounded read-only while showing reconciliation/recovery facts and no reopen affordance;
  - README/docs/plugin/bundled guidance teach direct reuse, immutable history, selective invalidation, S constraints, fresh reclosure, explicit publication, retry/recovery, and standalone no-root ownership;
  - source/catalog/tests/guidance contain no executable obsolete P08 parent-session authority or mixed public semantics; validator fails closed on missing/mixed/out-of-scope artifacts.
- Exact commands:
  1. `SURGEIST_CONFORMANCE_SCENARIO=direct-pisct-reopen-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  2. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  3. `checks/node-tests`
  4. `checks/guidance-validation 4ad37c5b1067d5e2ce530326991b0ed6f2fcf9d3`
  5. `checks/plugin-validation`
- Dependencies: P09-C06-T06 task-clean.
- Intended commit: `docs(reopen): close direct hierarchy reuse contract`

## Cycle completion commands

Run serially, awaiting each command's terminal exit. After every command and at final publication, use the exact Process audit and do not launch a duplicate.

1. `cargo fmt --check`
2. `cargo test --offline --locked --all-targets`
3. `checks/conformance-comprehensive`
4. `checks/conformance-stress`
5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
6. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
7. `checks/node-tests`
8. `checks/guidance-validation 4ad37c5b1067d5e2ce530326991b0ed6f2fcf9d3`
9. `checks/plugin-validation`
10. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_reopen --help`
11. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_status --help`
12. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_next --help`
13. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_submit --help`
14. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_generate --help`
15. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_publish --help`
16. `cargo doc --offline --locked --no-deps`
17. `git fsck --full --strict`
18. `sh -c 'pattern='"'"'#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'"'"'; scan_status=0; git grep -n -P "$pattern" -- "*.rs" || scan_status=$?; test "$scan_status" -eq 1 || exit 1; scan_status=0; rg -n --pcre2 "$pattern" --hidden --glob "*.rs" --glob "!.git/**" --glob "!target/**" . || scan_status=$?; test "$scan_status" -eq 1'`
19. `git status --short --branch`
20. `git diff --check`
21. `git log --format='%H %P %s' --reverse 4ad37c5b1067d5e2ce530326991b0ed6f2fcf9d3..HEAD`
22. `git diff --name-status 4ad37c5b1067d5e2ce530326991b0ed6f2fcf9d3..HEAD`
23. the exact Process audit

After holistic CLEAN and the repeated list, publish with these exact commands:

24. `sh -c 'upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; case "$upstream" in */main) ;; *) exit 1;; esac; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; printf "upstream=%s\nremote=%s\nurl=%s\n" "$upstream" "$remote" "$url"'`
25. `sh -c 'upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; git fetch --no-tags "$remote" main || exit; tracking=$(git rev-parse "$upstream") || exit; observed=$(git ls-remote --exit-code "$url" refs/heads/main | sed -n "1s/[[:space:]].*//p") || exit; test "$tracking" = "$observed" && git merge-base --is-ancestor "$observed" HEAD'`
26. `sh -c 'upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; expected=$(git ls-remote --exit-code "$url" refs/heads/main | sed -n "1s/[[:space:]].*//p") || exit; candidate=$(git rev-parse HEAD) || exit; test -z "$(git status --porcelain)" || exit 2; if git merge-base --is-ancestor "$candidate" "$expected"; then exit 0; fi; git merge-base --is-ancestor "$expected" "$candidate" || exit 3; git push --porcelain --force-with-lease=refs/heads/main:"$expected" "$remote" "$candidate":refs/heads/main'`
27. `sh -c 'candidate=$(git rev-parse HEAD) || exit; upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; attempt=1; while test "$attempt" -le 3; do git fetch --no-tags "$remote" main || exit; tracking=$(git rev-parse "$upstream") || exit; observed=$(git ls-remote --exit-code "$url" refs/heads/main | sed -n "1s/[[:space:]].*//p") || exit; if test "$tracking" = "$observed"; then if test "$(git rev-parse main)" != "$observed"; then git merge-base --is-ancestor "$candidate" "$observed" && git merge --ff-only "$upstream" || exit 3; fi; test "$(git rev-parse main)" = "$observed" && git merge-base --is-ancestor "$candidate" "$observed" && exit 0; fi; attempt=$((attempt + 1)); done; exit 4'`

If command 25 or 26 observes a moved non-containing remote, run the full publication-gate reconciliation, remap and re-review every affected range/plan, and repeat final/holistic gates; allow at most three complete race attempts. A rewind, sidegrade, conflict, patch mismatch, or fourth race is a blocker, never a blind push retry.

## Completion and handoff

- Every task range is implementation-reviewed clean; the status-only completion commit changes only this plan from `in_progress` to `complete` without changing its normalized semantic digest.
- Reconcile commands 19-22 against allowed C06 planning/status commits, every ordered T01-T07 task/fix span, and the completion commit. Unknown, missing, overlapping, or out-of-scope state returns the plan to `in_progress` and the affected task through a fresh worker/reviewer loop.
- A fresh holistic review covers the exact cycle range. After CLEAN, repeat commands 1-23, then 24-27; record immutable candidate/push/readback identities.
- After publication/readback, run the exact Process audit, `du -sk target`, `find target -type f | wc -l`, `cargo clean --offline --locked`, `test ! -e target`, `git status --short --branch`, then the exact Process audit again. Record pre-clean count/size and Cargo's exact removed file/byte report; any remaining target, source change, or process fails cleanup.
- Handoff to C07: published SHA; exact direct-reopen request/result and retry identity; P/I/S/C/T closure matrices; invalidation/reseed and sibling-preservation rules; sequence future-authority constraint; reclosure/currentness predicates; catalog identity/digest; exact 28-tool inventory; verification results; and zero-process/clean-worktree evidence.

## Genuine blockers

- C05 authority cannot identify an exact immutable selected/ancestor review, Git, generation, publication, or sibling basis without changing the reviewed C05 contract.
- The one-writer transaction cannot atomically preserve receipt-first lookup, complete preflight, selected generation advance, selective invalidation/reseed, and no-write stale/failure semantics.
- Sequence authority cannot distinguish future unmaterialized declarations from materialized/published C identities using the reviewed C04/C05 ledgers.
- Completion would require C07 final presentation work, a migration or compatibility path, a new dependency/feature/MSRV, root or sibling changes, Surgeist-owned `unsafe`, an unowned process/state mutation, or non-fast-forward publication authority. No such blocker is presently unresolved.
