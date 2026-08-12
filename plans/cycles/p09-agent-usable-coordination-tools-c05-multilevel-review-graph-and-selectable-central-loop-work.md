# P09-C05 Multilevel Review Graph And Selectable Central-Loop Work
## Header

- Cycle ID: P09-C05
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `c5a52b2e08c23e8ca44777955aecf2437349a4d5`
- Reviewed specification: `plans/specs/p09-agent-usable-coordination-tools.md` at `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`, normalized SHA-256 `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`.
- Specification sections: P09-S01 goals 4/5; P09-S04/P09-S04.3; P09-S06 except C06's direct reopen; P09-S07 concise grammar; P09-S09.1 and materialization/eligibility in P09-S09.2/S09.3; applicable P09-S10.2-S10.4; P09-S12 clauses 1, 2, 7, 9, 11, 12.
- Reviewed sequence: `plans/sequences/p09-agent-usable-coordination-tools.md` at `ff302f566d9f9cf2441b51d16504553773e84c57`, normalized SHA-256 `7ad695363890cdf0b2c5342cefee1687a92b58ae9b5ce4ea1d337273b237fbf4`.
- Sequence entry: P09-C05, Multilevel review graph and selectable central-loop work.
- Bounded outcome: explicit T/C/I/P review prerequisites; complete eligible-task and ready-cycle inventories; exact checkout and sequence-backed cycle materialization; and closed, bounded, current, economical status, prompt, verification, and submission contracts. Materialization creates only one JIT cycle authoring generation.

## Boundary
### Current evidence and authority

- Authority `main` equals the cycle base. Local `main` contains only C05 planning commits `3f92e5d`, `079a7ed`, and later reviewed plan/status-only revisions atop it; all are allowed non-task cycle commits. Published C03 owns concise framing/continuations and C04 owns reviewed sequence generations, edges, and publication-derived readiness.
- The lifecycle still funnels composed work through one project review. Completion can advance dependencies without an explicit accepted-review graph; selection cannot enumerate all independent tasks and ready cycles; create can allocate C without consuming C04's exact declaration and availability basis.
- The exact catalog is `surgeist-agent:coordination:v8`, digest `sha256:f54a5fd463dddee4036a11bc3f4d3fac8c95a5fc4ccb4972ae377307a1982d35`. C05 may replace its exact catalog/digest, never migrate, alias, reset, or add authority.
- Owning seams are role/lifecycle/review/status/command/read/MCP/schema/store/transaction/Git owners, dashboard projection, conformance, and bundled guidance. Root owns no C05 artifact.

### Included constraints and decisions

- Action graph: implementation -> T review; all accepted T reviews -> C review; all accepted C reviews -> I review; all accepted I reviews -> P review; accepted P review -> generation -> publication. S organizes C dependencies and has no boundary review.
- Completion is not acceptance. Reviews freeze path, prerequisite receipts, and Git basis. Independent branches remain selectable; changes requested invalidates only changed descendants and their C/I/P ancestor chain, retaining accepted siblings.
- Status is concern-tagged. Next separates no-write complete inspection from checkout, which revalidates one selected affordance/cursor before reserving or resuming it.
- Create is allocate/materialize. Legal ordinary P/I/S/T allocation remains; S->C requires one exact C04 affordance and creates only `C/g` authoring plus one cursor advance, never body, T, action, assignment, command, or file.
- Prompts use P09-S07 concise grammar; four-state verification stays structured; submit returns one closed receipt. Preflight every complete request/result/row before mutation.
- Exact retry is byte-equal. Changed/stale/incomplete/corrupt/interrupted/oversized operations use P09-S06.5 without partial rows or writes.
- Run one Cargo/check process at a time to terminal exit, never duplicate it, and end every worker/review/final/publication/cleanup transition with a zero Process audit.
- All Surgeist-owned Rust `unsafe` constructs and allowances are absolutely prohibited.

### Non-goals

- No C06 direct reopen/reconciliation; C05 supplies only its review/receipt foundation.
- No C07 final pruning/dashboard redesign, root integration, or product artifact generation.
- No sequence redesign, new tool, dependency/feature/MSRV, migration/reset/cloud authority, Git replacement, dashboard write authority, or unsafe code.

### Process audit

This audit must return zero output. Terminate only a verified process owned by the
current assignment, then rerun it.

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; command=$(ps -p "$pid" -o command=); case "$command" in cargo\ *|*/cargo\ *|rustc\ *|*/rustc\ *|*"$repo/target/"*|*surgeist-agent-mcp*|*mcp_conformance*|*coordination_runtime_contract*|*checks/conformance-comprehensive*|*checks/conformance-stress*|*checks/node-tests*|*node*--test*|*.test.cjs*|*.test.mjs*) ;; *) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); case "$cwd" in "$repo"|"$repo"/*) ps -p "$pid" -o pid=,ppid=,command=; found=1;; "") kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2;; esac; done; test "$found" -eq 0'
```

## Impacts

| Surface | C05 effect |
| --- | --- |
| Public API | Breaking closed request/result schemas for status, next, create, prompt, verify, and submit; tool inventory remains exactly 28. |
| Persistence | Replace exact v8 with action prerequisites, boundary-review bases/receipts, and cycle-materialization receipts; replay, validation, rebuild, and purge cover every new fact. |
| Dependencies/features/MSRV | None; preserve the lockfile, feature set, RMCP 3.1.2, and Rust 1.97 floor. |
| Generated artifacts | Compiled schemas/help/fingerprints and deterministic concise output change from source; materialization creates no files. |
| Docs/conformance | Direct MCP, raw stdio, Node, dashboard-read, storage, plugin, help, and bundled-guidance contracts change. |
| Root follow-up | None. C06 consumes exact review, invalidation, and materialization receipts from published C05. |
| Unsafe | Absolutely prohibited in all tracked and non-ignored untracked Surgeist-owned Rust. |

## Tasks

After each focused list, run this exact serialized tail: `cargo fmt --check`, then
`cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`, then
the exact Process audit.

### P09-C05-T01. Define closed central-loop and multilevel-review contracts

- Files/area: private control/review semantic owners, `role.rs`, existing public
  reexports only where required, and focused model/serialization/schema tests. No
  routing, persistence, or mutation.
- Intended behavior/outcome: encode the concern-tagged status union, inspect/checkout
  affordances, allocate/materialize create union, four-level review prerequisites,
  closed prompt/verification/submission receipts, bounds, and semantic phases.
- RED evidence: add `central_loop_contracts_close_unions_bounds_and_unknown_fields`,
  `review_graph_excludes_sequences_and_requires_accepted_receipts`, and
  `materialization_affordance_binds_complete_availability_basis`; prove current models
  cannot represent or validate the specified states.
- Acceptance criteria:
  - semantic types distinguish authored requests, normalized guards, frozen evidence,
    checkout affordances, review decisions, and stored receipts;
  - status concerns and continuation shapes, inventories, predecessor bases, finding
    targets, verification states, nullable receipt fields, count/byte limits, positive
    values, duplicates, and closed unions match P09-S04/P09-S06 exactly;
  - the graph admits task/C/I/P reviews only, requires accepted receipts rather than
    completion, and canonicalizes numeric paths and semantic digests deterministically;
  - no route, storage, lifecycle, tool inventory, dependency, or generated file changes.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::control_contracts -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::router_schema -- --nocapture`
- Dependencies: reviewed C05 plan only.
- Intended commit: `feat(control): define selectable review contracts`

### P09-C05-T02. Persist the exact action and review prerequisite graph

- Files/area: `schema.rs`, `database_family.rs`, `store/`, lifecycle reducers,
  transaction boundary, rebuild/purge paths, and focused storage/replay/corruption tests.
- Intended behavior/outcome: persist immutable action prerequisites, frozen boundary
  review bases/receipts, invalidation lineage, and materialization receipts under one
  strict exact-v8 reducer and validation boundary.
- RED evidence: add `review_graph_replays_exact_prerequisites_and_receipts`,
  `review_graph_rejects_missing_extra_or_divergent_rows`, and
  `review_graph_purge_is_atomic_and_workspace_isolated`; prove the current catalog has
  no authoritative multilevel graph or materialization receipt.
- Acceptance criteria:
  - append-only facts own action prerequisites, accepted/changes-requested decisions,
    frozen child receipts/Git evidence, invalidation ancestry, and materialization basis;
  - live apply, restart, rebuild, and validation use one deterministic reducer and
    byte-equal semantic receipt validation; projection disagreement fails closed;
  - receipt lookup precedes mutable guards; transaction interruption, exact retry,
    changed retry, corruption, overflow, and concurrent writers preserve atomicity;
  - purge removes every new authority/projection/receipt row for one workspace only;
    fresh init accepts only the new exact v8 catalog/digest and rejects every other
    family without migration, reset, or handle publication.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::review_graph_replay -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::transaction_boundary_tests -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C05-T01 task-clean.
- Intended commit: `feat(reviews): persist multilevel review graph`

### P09-C05-T03. Enforce accepted-review dependencies and boundary closure

- Files/area: lifecycle action graph, planning/boundary review services and reducers,
  Git evidence binding, dependency eligibility, and focused concurrency/invalidation tests.
- Intended behavior/outcome: make accepted review the only dependency checkpoint and
  derive task, cycle, initiative, and project review readiness from exact current receipts.
- RED evidence: add `task_dependency_waits_for_accepted_review_not_completion`,
  `boundary_reviews_freeze_exact_children_and_git_basis`, and
  `changes_requested_invalidates_only_descendant_and_ancestor_closure`; prove current
  project-wide gating cannot preserve independent accepted siblings.
- Acceptance criteria:
  - independent implementations and task reviews can be active/interleaved; each task
    dependency waits for the accepted current task-review receipt;
  - C review waits for every current task review, I review for every current C review,
    P review for every current I review, and only P review unlocks generation/publication;
  - no S review action exists; sequence publication prerequisites remain the separate
    C04 availability predicate;
  - every review freezes ordered prerequisite receipts and exact Git basis; clean and
    changes-requested decisions are receipt-backed and deterministic;
  - changes requested targets exact T/g rows and invalidates only changed descendants
    plus C/I/P ancestors; unaffected siblings retain current identities and evidence;
  - exact retry, stale basis, rollback, restart, rebuild, and concurrent independent
    progress have no partial state or duplicate identity.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::review_graph_tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::role_tests::dependency -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::planning_review -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C05-T02 task-clean.
- Intended commit: `feat(reviews): enforce multilevel review closure`

### P09-C05-T04. Return bounded concern-scoped status

- Files/area: status query/read model, `review_status.rs`, `command_boundary.rs`,
  `read_output.rs`, `mcp.rs`, and focused JSON/concise/cursor/budget tests.
- Intended behavior/outcome: replace mixed broad status with the exact `workspace`,
  `scope`, `review_records`, and `recovery` concerns and their specified framing.
- RED evidence: add `status_concerns_are_closed_complete_and_bounded`,
  `review_and_recovery_continuations_stale_without_rows`, and
  `status_concise_rows_are_line_safe_and_json_equivalent`; prove the current status
  cannot select or guard the four views.
- Acceptance criteria:
  - workspace and scope return complete deterministic concise inventories within
    99-project, 256-action, 1,024-edge, and 128-finding-prefix bounds;
  - review records use canonical `review_cursor`/finding/evidence continuation and
    recovery uses its independent cursor; relevant role mutations stale the right
    cursor before any row is returned;
  - defaults appear only on omitted whole first-page inputs; unknown, null, partial,
    duplicate, malformed, stale, and oversized inputs use the closed error partition;
  - workspace, scope, and review records are concise-only in the shared ASCII
    JSON-string grammar; recovery alone has its closed structured result; no duplicate
    structured status mirror exists and no indivisible row is split;
  - reads are transactionally pinned and perform no writes.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::status_tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::status -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::read_output_tests -- --nocapture`
- Dependencies: P09-C05-T03 task-clean.
- Intended commit: `feat(status): expose concern-scoped coordination state`

### P09-C05-T05. Inspect and checkout complete legal work

- Files/area: `coordinator_next` command/lifecycle adapter, C04 availability query,
  workspace admission/reservation, concise prompt handoff, and focused inventory,
  currentness, concurrency, and response-budget tests.
- Intended behavior/outcome: make inspection a no-write complete enumeration and
  checkout an exact selection from that same guarded affordance set.
- RED evidence: add `inspect_returns_all_independent_tasks_and_ready_cycles`,
  `inspect_is_no_write_and_never_silently_truncates`, and
  `checkout_revalidates_exact_affordance_before_reservation`; prove broad next currently
  hides legal parallel work behind the existing assignment.
- Acceptance criteria:
  - inspect returns exact structured mode/checkout/assignment/prompt request,
    affordance cursor, scope action, every eligible task, and every available cycle;
  - eligible tasks bind path/generation/role/action/eligibility digest/checkout request;
    available cycles bind the current declaration and complete C04 publication basis;
  - each inventory is complete, deterministic, duplicate-free, and bounded to 256;
    overflow/one-MiB failure supplies a narrower inspect request and returns no rows;
  - inspection performs no write; checkout revalidates selection, cursor, eligibility,
    and preflighted result under the mutation boundary, then reserves/resumes one exact
    action or returns a closed stale/unavailable error without mutation;
  - an active independent assignment never hides another eligible task or ready cycle.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::next_tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::workspace_admission -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::mcp_tests::coordinator_next -- --nocapture`
- Dependencies: P09-C05-T04 task-clean and published C04 availability handoff.
- Intended commit: `feat(control): inspect and checkout legal work`

### P09-C05-T06. Materialize reviewed cycle declarations exactly once

- Files/area: `coordinator_create` request/router, lifecycle/materialization service,
  sequence availability/store receipts, allocation cursor, and focused retry/rollback tests.
- Intended behavior/outcome: consume one exact available-cycle affordance and create
  only its declared cycle authoring generation; reject all free-form S-to-C allocation.
- RED evidence: add `cycle_materialization_consumes_exact_reviewed_availability`,
  `ordinary_sequence_child_cycle_allocation_is_rejected`, and
  `materialization_retry_rollback_and_stale_basis_are_atomic`; prove current create can
  allocate a C without reviewed sequence authority.
- Acceptance criteria:
  - the closed allocate/materialize union retains legal P/P->I/I->S/C->T allocation and
    rejects inferred C allocation at the raw command boundary;
  - materialization requires the exact path, workspace cursor, authorization, sequence
    generation/digest, ordered predecessor receipts, and availability digest from inspect;
  - under one transaction it revalidates current/unmaterialized status and every remotely
    verified predecessor receipt, records one immutable receipt, advances the cursor once,
    and creates only `C/g` authoring identity;
  - no body, T, action, assignment, reservation, command, Markdown, or file is created;
    a second declaration remains independently selectable;
  - receipt-first exact retry is byte-equal; changed/stale/occupied requests, interruption,
    response overflow, restart, rebuild, and corruption create no partial state.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::sequence_materialization -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::coordinator_create -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::transaction_boundary_tests -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C05-T05 task-clean.
- Intended commit: `feat(sequence): materialize reviewed cycle declarations`

### P09-C05-T07. Close prompt, verification, and submission receipts

- Files/area: prompt renderers, verification adapters, `coordinator_submit` routing,
  review decisions/invalidation service, read output, and focused transport/retry tests.
- Intended behavior/outcome: make the central loop self-describing after selection and
  return closed structured control outcomes without duplicative prose.
- RED evidence: add `prompt_is_concise_and_points_to_exact_guarded_calls`,
  `verification_returns_passed_failed_incomplete_or_unsafe_cleanup`, and
  `submission_receipt_is_complete_retryable_and_scope_exact`; prove current prompt,
  verify, and submit shapes cannot encode the reviewed control contract.
- Acceptance criteria:
  - prompts lead with exact path/generation/context digest and concise relevant evidence,
    then name permitted next operations without dictating an implementation plan;
  - verification returns exactly `passed|failed|incomplete|unsafe_cleanup` with bounded
    structured evidence and no redundant text; incomplete or unsafe cleanup never
    becomes an ordinary failed check or exposes submission;
  - submit accepts only blocked, returned assignment, completed, accepted+clean report,
    or changes requested+report with all inapplicable fields forbidden;
  - boundary findings bind exact current T/g targets; planning findings retain frozen
    revision/section binding; review receipts include ordered evidence/findings and the
    complete invalidated/reseeded rows;
  - retry identity binds path/generation/context/outcome; exact retry is byte-equal and
    changed/stale/illegal outcomes, rollback, restart, rebuild, and response overflow
    leave no partial mutation.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::prompt_tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::verification_tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::mcp_tests::submission -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C05-T06 task-clean.
- Intended commit: `feat(control): close review decision receipts`

### P09-C05-T08. Close dashboard, transport, and guidance contracts

- Files/area: bounded read-only dashboard projection/UI only where C05 facts are shown;
  raw stdio/conformance/Node/runtime fixtures and compiled fingerprints; README, MCP,
  storage/conformance/dashboard docs, plugin/bundled coordination guidance, and validator.
- Intended behavior/outcome: prove the entire selectable multilevel workflow through the
  public binary and teach coordinators/reviewers the exact economical loop.
- RED evidence: add `selectable-multilevel-review-transport`, update exact 28-tool
  descriptors, and require the C05 guidance artifact range; prove current fixtures and
  guidance expose the project-wide review/implicit cycle-create contract.
- Acceptance criteria:
  - raw stdio proves independent inspect/checkout, accepted-review dependency gating,
    C/I/P review closure, exact cycle materialization/retry/stale rejection, concern
    continuations, prompts, verification, submit receipts, restart, and zero live process;
  - dashboard remains read-only and bounded while showing current eligible/review/materialized
    facts; it never becomes selection or mutation authority;
  - compiled discovery remains exactly 28 tools with closed schemas, correct annotations,
    compact semantic help, CLI parity, and current catalog digest/fingerprints;
  - README/docs/plugin/bundled guidance state the exact control loop, review levels,
    no sequence review, accepted-review dependencies, independent work, cycle
    materialization, guards, errors, and no-redundant-output economy rule;
  - validator fails closed on missing/mixed/out-of-scope owned artifacts and compares
    source, runtime, CLI, plugin, and guidance authority from the cycle base.
- Exact commands:
  1. `SURGEIST_CONFORMANCE_SCENARIO=selectable-multilevel-review-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  2. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  3. `checks/node-tests`
  4. `checks/guidance-validation c5a52b2e08c23e8ca44777955aecf2437349a4d5`
  5. `checks/plugin-validation`
- Dependencies: P09-C05-T07 task-clean.
- Intended commit: `feat(control): close selectable review workflow`

## Cycle completion commands

Run serially, awaiting each command's terminal exit. After every command and at final
publication, use the exact Process audit and do not launch a duplicate.

1. `cargo fmt --check`
2. `cargo test --offline --locked --all-targets`
3. `checks/conformance-comprehensive`
4. `checks/conformance-stress`
5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
6. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
7. `checks/node-tests`
8. `checks/guidance-validation c5a52b2e08c23e8ca44777955aecf2437349a4d5`
9. `checks/plugin-validation`
10. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_status --help`
11. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_next --help`
12. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_create --help`
13. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_prompt --help`
14. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_verify --help`
15. `cargo run --offline --locked --bin surgeist-agent-mcp -- reviewer_verify --help`
16. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_submit --help`
17. `cargo doc --offline --locked --no-deps`
18. `git fsck --full --strict`
19. `sh -c 'pattern="#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{"; status=0; git grep -n -P "$pattern" -- "*.rs" || status=$?; test "$status" -eq 1 || exit 1; status=0; rg -n --pcre2 "$pattern" --hidden --glob "*.rs" --glob "!.git/**" --glob "!target/**" . || status=$?; test "$status" -eq 1'`
20. `git status --short --branch`
21. `git diff --check`
22. `git log --format='%H %P %s' --reverse c5a52b2e08c23e8ca44777955aecf2437349a4d5..HEAD`
23. `git diff --name-status c5a52b2e08c23e8ca44777955aecf2437349a4d5..HEAD`
24. the exact Process audit

After holistic CLEAN and the repeated list, publish with these exact commands:

25. `sh -c 'upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; case "$upstream" in */main) ;; *) exit 1;; esac; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; printf "upstream=%s\nremote=%s\nurl=%s\n" "$upstream" "$remote" "$url"'`
26. `sh -c 'upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; git fetch --no-tags "$remote" main || exit; tracking=$(git rev-parse "$upstream") || exit; observed=$(git ls-remote --exit-code "$url" refs/heads/main | sed -n "1s/[[:space:]].*//p") || exit; test "$tracking" = "$observed" && git merge-base --is-ancestor "$observed" HEAD'`
27. `sh -c 'upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; expected=$(git ls-remote --exit-code "$url" refs/heads/main | sed -n "1s/[[:space:]].*//p") || exit; candidate=$(git rev-parse HEAD) || exit; test -z "$(git status --porcelain)" || exit 2; if git merge-base --is-ancestor "$candidate" "$expected"; then exit 0; fi; git merge-base --is-ancestor "$expected" "$candidate" || exit 3; git push --porcelain --force-with-lease=refs/heads/main:"$expected" "$remote" "$candidate":refs/heads/main'`
28. `sh -c 'candidate=$(git rev-parse HEAD) || exit; upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "main@{upstream}") || exit; remote=${upstream%/main}; url=$(git remote get-url "$remote") || exit; attempt=1; while test "$attempt" -le 3; do git fetch --no-tags "$remote" main || exit; tracking=$(git rev-parse "$upstream") || exit; observed=$(git ls-remote --exit-code "$url" refs/heads/main | sed -n "1s/[[:space:]].*//p") || exit; if test "$tracking" = "$observed"; then if test "$(git rev-parse main)" != "$observed"; then git merge-base --is-ancestor "$candidate" "$observed" && git merge --ff-only "$upstream" || exit 3; fi; test "$(git rev-parse main)" = "$observed" && git merge-base --is-ancestor "$candidate" "$observed" && exit 0; fi; attempt=$((attempt + 1)); done; exit 4'`

If command 26 or 27 observes a moved non-containing remote, run the full publication-gate reconciliation, remap and re-review every affected range/plan, and repeat final/holistic gates; allow at most three complete race attempts. A rewind, sidegrade, conflict, patch mismatch, or fourth race is a blocker, never a blind push retry.

## Completion and handoff

- Every task range is implementation-reviewed clean; the status-only completion commit
  changes only this plan from `in_progress` to `complete` without changing its normalized
  semantic digest.
- Reconcile commands 20-23 against allowed non-task planning commits `3f92e5d`,
  `079a7ed`, later plan revision/status commits, every ordered T01-T08 task/fix span,
  and completion commit. Any unknown/missing/overlapping/out-of-scope state returns
  `in_progress` and the affected task through a fresh worker/reviewer loop.
- A fresh holistic review covers the exact cycle range. After CLEAN, repeat commands
  1-24, then 25-28; record immutable candidate/push/readback identities.
- After publication/readback, run the exact Process audit, `du -sk target`,
  `find target -type f | wc -l`, `cargo clean --offline --locked`,
  `test ! -e target`, `git status --short --branch`, then the exact Process audit again.
  Record the pre-clean file count/size and Cargo's exact removed file/byte report;
  any remaining target, source change, or process fails cleanup.
- Handoff to C06: published SHA; exact action/review graph and current receipt rules;
  eligibility and affordance digests; materialization receipt and predecessor basis;
  central-loop schemas, continuations, and currentness; catalog identity/digest; exact
  public tool inventory; verification results; and zero-process/clean-worktree evidence.

## Genuine blockers

- C04 authority cannot yield an exact current sequence availability and verified
  predecessor-publication basis without changing the reviewed C04 contract.
- The one-writer transaction cannot atomically preserve receipt-first retry, complete
  preflight, and no-write stale/failure semantics for review or materialization.
- Completion would require C06 direct-reopen semantics, C07 final presentation/pruning,
  a migration or compatibility path, a new dependency/feature/MSRV, root or sibling
  changes, Surgeist-owned `unsafe`, an unowned process/state mutation, or non-fast-forward
  publication authority. No such blocker is presently unresolved.
