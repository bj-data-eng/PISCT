# P09-C07 Presentation, Dashboard, Conformance, And Standalone Closure
## Header

- Cycle ID: P09-C07
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `6da67c40de60c98c03f29597cbc91241e6da25d6`
- Reviewed specification: `plans/specs/p09-agent-usable-coordination-tools.md` at `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`, normalized SHA-256 `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`.
- Specification sections: P09-S01-S03; P09-S04.1-S04.4; P09-S05.1-S05.4; P09-S06.1-S06.5; P09-S07; P09-S08.1-S08.4; P09-S09.1-S09.3; P09-S10.1-S10.4; P09-S11; all P09-S12 acceptance clauses.
- Reviewed sequence: `plans/sequences/p09-agent-usable-coordination-tools.md` at `ff302f566d9f9cf2441b51d16504553773e84c57`, normalized SHA-256 `7ad695363890cdf0b2c5342cefee1687a92b58ae9b5ce4ea1d337273b237fbf4`.
- Sequence entry: P09-C07, Presentation, dashboard, conformance, and standalone closure.
- Bounded outcome: remove the last obsolete presentation selector and `ReadFormat` authority, reconcile every changed tool with one canonical result, expose only bounded current read-only dashboard facts, and make Rust, MCP, raw/authenticated runtime, Node, conformance, help, documentation, plugin metadata, profiles, and bundled guidance agree on the final standalone P09 contract.

## Boundary
### Current evidence and authority

- Authority `main`, `origin/main`, and cycle base are identical. P09-C02 and P09-C06 and all of their declared predecessors are published and remotely verified.
- The exact greenfield catalog is `surgeist-agent:coordination:v8` with digest `sha256:a45948e25ae5e551178d251a81a181650c47559a899c4c716bdd6c970406de04`; the compiled MCP inventory has 28 tools; RMCP is `=3.1.2` with only `server|macros|transport-io|schemars`; MCP is `2026-07-28`.
- Most P09 tool contracts already have their final representation. Remaining `ReadFormat` authority is concentrated in dashboard opening and private legacy document/dashboard adapters, while inactive conformance helpers and reference text still encode obsolete `format` calls or dual-output assumptions.
- Dashboard projections already expose issues, review/declaration readiness, and direct-reopen reconciliation facts. C07 proves their complete bounded current read model and removes any duplicate, stale, or mutation-shaped presentation residue.

### Included constraints and decisions

- Every changed operation has exactly the representation assigned by P09-S04.1. Concise results contain no structured mirror; structured results contain no duplicated semantic text.
- `ReadFormat`, request `format` fields, and equivalent presentation selectors disappear from public and internal authority. Closed schemas reject them without state reads or writes.
- Dashboard opening returns only its closed structured loopback result. Dashboard projection and UI remain bounded, current, read-only, deterministic, and non-authoritative; no route or rendered control can checkout, materialize, reopen, submit, or mutate.
- Final conformance uses real direct/raw/authenticated runtime operations, the exact compiled 28-tool registry, restart/rebuild/purge where applicable, and zero surviving process assertions. It retains no synthetic compatibility dispatcher or inactive legacy presentation oracle.
- Complete normalized requests/results keep the P09 one-MiB limits and established error partitions. C07 does not reinterpret issue, document, sequence, review, reopen, storage, or Git authority.
- Run one Cargo/check/MCP/Node process at a time to terminal exit. Immediately after every numbered task/completion command and every worker, reviewer, final, publication, or cleanup transition, run the exact Process audit and require zero output before continuing.
- All Surgeist-owned Rust `unsafe` constructs and allowances are absolutely prohibited.

### Non-goals

- No new tool, protocol version, database family, migration, compatibility alias, dependency, feature, MSRV change, issue/review/reopen semantics, root integration, sibling change, root API artifact, dashboard write authority, or external workflow installation.
- No visual redesign beyond the smallest presentation needed to render the final bounded facts accurately.
- No retained alternate format for tests, fixtures, dashboard adapters, CLI help, or deprecated callers.

### Process audit

This audit must return zero output. Terminate only a verified process owned by the current assignment, then rerun it.

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; command=$(ps -p "$pid" -o command=); case "$command" in cargo\ *|*/cargo\ *|rustc\ *|*/rustc\ *|*"$repo/target/"*|*surgeist-agent-mcp*|*mcp_conformance*|*coordination_runtime_contract*|*checks/conformance-comprehensive*|*checks/conformance-stress*|*checks/node-tests*|*node*--test*|*.test.cjs*|*.test.mjs*) ;; *) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); case "$cwd" in "$repo"|"$repo"/*) ps -p "$pid" -o pid=,ppid=,command=; found=1;; "") kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2;; esac; done; test "$found" -eq 0'
```

## Impacts

| Surface | C07 effect |
| --- | --- |
| Public API | Breaking removal of `ReadFormat` and remaining presentation selectors; exact 28-tool inventory is unchanged. |
| Persistence | Unchanged exact v8 catalog and digest; C07 validates existing restart/rebuild/purge authority without adding storage vocabulary. |
| Dependencies/features/MSRV | Unchanged RMCP `=3.1.2`, feature set, lockfile, and Rust 1.97 floor. |
| Generated artifacts | Compiled descriptors/help/fingerprints and conformance fixtures change only where final source contracts require it. |
| Docs/dashboard | Final bounded dashboard facts, README/docs, plugin metadata, profiles, and bundled guidance become source-accurate. |
| Root follow-up | None. C07 is the standalone P09 completion boundary and requests no root work. |
| Unsafe | Absolutely prohibited in all tracked and non-ignored untracked Surgeist-owned Rust. |

## Tasks

Immediately after each numbered task command, run the exact Process audit. After each focused list, also run `cargo fmt --check`, the exact Process audit, `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`, and the exact Process audit in that order.

### P09-C07-T01. Remove presentation selectors and close canonical results

- Files/area: `role.rs`, `read_output.rs`, MCP routing/schema/help, private dashboard/document callers, public front door, and focused schema/result tests.
- Intended behavior/outcome: remove `ReadFormat` and every remaining `format` authority; preserve the exact concise-versus-structured result assigned to each P09 tool.
- RED evidence: add `public_tools_have_one_canonical_result_without_read_format`, `dashboard_open_is_structured_without_selector`, and `compiled_source_contains_no_presentation_selector_authority`; prove the current dashboard and private read model still accept or compile obsolete format selection.
- Acceptance criteria:
  - no public or internal presentation-authority model, route, schema, example, or callable adapter contains `ReadFormat`, a caller-selected `format`/`summary` field, or an equivalent presentation switch; semantic fields named `summary` remain where the reviewed contracts require them;
  - prompt tools are concise-only; verification, mutation, recovery, and dashboard opening are structured-only; status and generation retain only their reviewed tagged-operation distinctions;
  - dashboard opening rejects unknown/legacy fields before state access and returns the exact closed `DashboardOpenResult` without duplicate text;
  - complete request/result byte bounds and structured failure mappings remain intact; exact tool count remains 28; no persistence or dependency change.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::read_output_tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::router_schema -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::mcp_tests::dashboard_runtime -- --nocapture`
- Dependencies: reviewed C07 plan only.
- Intended commit: `feat(presentation): remove selectable read formats`

### P09-C07-T02. Reconcile the bounded current dashboard projection

- Files/area: dashboard projection/loading/service, routing/HTML assets, Rust/Node dashboard fixtures, and focused projection tests.
- Intended behavior/outcome: expose the final issue, action/review, sequence declaration/materialization, direct-reopen reconciliation, and recovery facts as one bounded current read-only projection.
- RED evidence: add `dashboard_projects_final_p09_facts_are_bounded_current_and_read_only`, `dashboard_rejects_projection_disagreement_without_history_inference`, and `dashboard_routes_expose_no_coordination_mutation`; prove any missing, duplicate, stale, inferred, or mutation-shaped presentation.
- Acceptance criteria:
  - selected-project facts are canonically ordered and limited by the existing per-project/total row and response-byte ceilings; first-excess rows fail or report exact truncation according to the established model;
  - projection joins validate exact current ledger-backed identities and fail closed on missing/extra/divergent authority; no UI query reconstructs historical truth;
  - query count is fixed, service and UI retain loopback/read-only behavior, and no dashboard request or control can mutate coordination state;
  - existing accessibility, escaping, large-integer, narrow-layout, workspace/project isolation, and process cleanup assertions remain green.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::dashboard_projection -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::dashboard_runtime -- --nocapture`
  3. `node --test tests/dashboard-routing.test.cjs`
- Dependencies: P09-C07-T01 task-clean.
- Intended commit: `feat(dashboard): reconcile final coordination facts`

### P09-C07-T03. Reconcile real transport runtime and conformance

- Files/area: Rust direct/raw conformance, custom conformance harness, authenticated shared-runtime and process fixtures, Node runtime clients, descriptor/schema/catalog fingerprints, and directly coupled tests.
- Intended behavior/outcome: exercise the complete final 28-tool standalone contract without synthetic compatibility, inactive legacy presentation calls, duplicated Rust test registration, or process leaks.
- RED evidence: add `final_standalone_contract_uses_every_registered_tool_once`, `raw_requests_reject_all_removed_presentation_selectors`, and `authenticated_followers_match_direct_results_and_cleanup`; prove stale format helpers or unexercised final surfaces remain.
- Acceptance criteria:
  - registry-derived direct/raw traces cover all 28 tools and their one canonical success/failure representation; removed selectors are rejected with no reads/writes;
  - issue, document/evidence, sequence/materialization, selectable multilevel review, direct P/I/S/C/T reopen, generation/publication, restart/rebuild/purge, concurrency, and error partitions run through current product operations;
  - the custom `mcp_conformance` target registers exactly fast/comprehensive/stress, preserves filter/ignored semantics, and never duplicates the library test corpus;
  - direct, leader, follower, cancellation/replacement, and 17-process paths end with zero peers/readers/leases/writers/children; Node uses the same compiled schemas and operation results.
- Exact commands:
  1. `SURGEIST_CONFORMANCE_SCENARIO=final-standalone-contract cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  2. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  3. `checks/node-tests`
  4. `checks/conformance-comprehensive`
  5. `checks/conformance-stress`
- Dependencies: P09-C07-T02 task-clean.
- Intended commit: `test(conformance): close final standalone transport`

### P09-C07-T04. Close source guidance and initiative acceptance

- Files/area: README, MCP/storage/conformance/dashboard docs, plugin metadata, agent profiles, bundled skills, tool help/registry descriptors, guidance validator, and final source-inventory tests.
- Intended behavior/outcome: make every authoritative and user-facing source describe one final P09 product, exact compatibility boundary, and standalone completion handoff.
- RED evidence: add `final_guidance_matches_compiled_p09_contract` and `source_inventory_contains_no_obsolete_p08_or_presentation_contract`; run guidance validation to show the pre-T04 source range lacks the complete final closure.
- Acceptance criteria:
  - README/docs/help/plugin/profiles/bundled guidance agree on MCP `2026-07-28`, RMCP `=3.1.2`, exact 28 tools, v8 catalog identity/digest, one-representation results, issues, concise reads, reviewed sequence/JIT cycles, selectable review work, direct reuse, dashboard bounds, and error/recovery semantics;
  - compatibility is explicitly breaking/fresh-only; pre-P09 databases have no migration/reset/alias; obsolete P08 parent-session and `ReadFormat` guidance is absent;
  - dependency/features/MSRV/license facts and the no-root/no-sibling/no-root-artifact boundary match source;
  - compiled descriptors/examples/fingerprints, direct/raw/Node fixtures, plugin validation, and guidance validation agree; no placeholder, broken path, stale command, generated hand-edit, unsafe, or process survives.
- Exact commands:
  1. `checks/guidance-validation 6da67c40de60c98c03f29597cbc91241e6da25d6`
  2. `checks/plugin-validation`
  3. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  4. `cargo test --offline --locked --all-targets`
- Dependencies: P09-C07-T03 task-clean.
- Intended commit: `docs(coordination): close p09 standalone contract`

## Completion and handoff

Cycle acceptance requires all four task ranges task-reviewed CLEAN, status `complete` in a separate status-only commit, a fresh holistic CLEAN over `6da67c40..cycle_head`, and two green executions of this exact list around that holistic review. Run the exact Process audit immediately after every command below and require zero output before the next command; the audit after command 23 is also the final completion-transition audit:

1. `cargo fmt --check`
2. `cargo test --offline --locked --all-targets`
3. `checks/conformance-comprehensive`
4. `checks/conformance-stress`
5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
6. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
7. `checks/node-tests`
8. `checks/guidance-validation 6da67c40de60c98c03f29597cbc91241e6da25d6`
9. `checks/plugin-validation`
10. `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`
11. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_status --help`
12. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_next --help`
13. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_reopen --help`
14. `cargo run --offline --locked --bin surgeist-agent-mcp -- dashboard_open --help`
15. `cargo run --offline --locked --bin surgeist-agent-mcp -- tool_help --help`
16. `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`
17. `cargo doc --offline --locked --no-deps`
18. `git fsck --full --strict`
19. the repository-wide tracked/non-ignored Rust unsafe scan from P09-S12
20. `git status --short --branch`
21. `git diff --check`
22. `git log --format='%H %P %s' --reverse 6da67c40de60c98c03f29597cbc91241e6da25d6..HEAD`
23. `git diff --name-status 6da67c40de60c98c03f29597cbc91241e6da25d6..HEAD`

After holistic CLEAN and the repeated list, resolve `main@{upstream}`, fetch and compare tracking/remote `main`, require the observed remote to be an ancestor of the reviewed candidate, push only a lease-protected fast-forward, fetch/read back local/tracking/remote agreement, and allow at most three complete race reconciliations. A patch mismatch, conflict, non-containing remote, sidegrade, rewind, or fourth race returns to the publication gate.

After publication/readback and an exact zero Process audit, record `du -sk target` and `find target -type f | wc -l`, run `cargo clean --offline --locked`, prove `target` absent, prove local/tracking/remote SHA agreement, clean status, and zero processes. The final handoff records the published SHA; exact protocol/RMCP/dependency/MSRV/catalog/tool identities; public breakage; canonical result map; issue/document/evidence/sequence/review/reopen/dashboard contracts; conformance/process evidence; cleanup counts; and that P09 is complete without root work.

## Genuine blockers

- A remaining caller requires presentation selection or dual success output contrary to P09-S04, and source evidence cannot preserve one canonical result without revising the reviewed specification.
- Final dashboard facts cannot be derived boundedly and read-only from current exact authority without adding a second truth or mutation surface.
- Complete direct/raw/authenticated/Node conformance exposes an owning behavioral defect that cannot be corrected within P09's reviewed contract or exact v8 authority.
- Completion would require a new dependency/feature/MSRV, migration/compatibility layer, root or sibling mutation, root-owned artifact, external workflow change, Surgeist-owned `unsafe`, unowned process/resource mutation, or non-fast-forward publication authority. No such blocker is presently unresolved.
