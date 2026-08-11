# P09-C01 Stateless MCP 2026-07-28 And RMCP 3.1.2 Foundation

## Header

- Cycle ID: P09-C01
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `ff302f566d9f9cf2441b51d16504553773e84c57`
- Reviewed specification: `plans/specs/p09-agent-usable-coordination-tools.md`
- Specification revision: commit `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`; normalized SHA-256 `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`.
- Specification sections: P09-S01 goal 7; protocol P09-S02; P09-S03; P09-S04.4;
  P09-S10.1; runtime P09-S10.2; applicable P09-S10.3/10.4; P09-S11 protocol
  guidance; and P09-S12 clauses 9, 11, and 12.
- Reviewed sequence: `plans/sequences/p09-agent-usable-coordination-tools.md`
- Sequence revision: commit `ff302f566d9f9cf2441b51d16504553773e84c57`; normalized SHA-256 `7ad695363890cdf0b2c5342cefee1687a92b58ae9b5ce4ea1d337273b237fbf4`.
- Sequence entry: P09-C01, Stateless MCP 2026-07-28 and RMCP 3.1.2 foundation.
- Bounded outcome: pin RMCP exactly at `=3.1.2` with defaults disabled and only
  `server`, `macros`, `transport-io`, and `schemars`; make MCP `2026-07-28` the
  sole stateless protocol; preserve 26-tool domain behavior except envelope and
  `resultType`; retain one writer with complete direct/follower cleanup.

## Boundary

### Current evidence

- Clean `main`, `origin/main`, and `HEAD` equal the cycle base. The 383-package lock
  resolves RMCP 2.2.0 with implicit defaults and explicit `schemars`/`transport-io`.
- `CoordinationService::get_info` and Rust/Node clients use `initialize`
  `2025-06-18` plus `notifications/initialized`; there is no `server/discover`
  or standard request-local admission.
- Custom workspace metadata is per tool, but worker/reviewer prompt/verify allow
  absence. Protocol version, capabilities, and optional client info are not
  validated per request.
- One file-backed leader owns Turso/dashboard while authenticated followers proxy
  stdio. Existing focused tests cover peers, readers, leases, writers, dashboard,
  verification children, cancellation, and replacement cleanup.
- The front door and fixtures expose exactly 26 no-alias tools. C01 changes no
  tool/domain/storage/lifecycle/issue/document/dashboard semantics.
- Rust 1.97.0, Node 23.7.0, `cargo-audit` 0.22.1, `cargo-deny` 0.19.4, and the
  advisory database are installed. RMCP 3.1.2 is not cached; T01's bounded
  online lock update and locked fetch are the only authorized acquisition,
  then all work is offline/no-fetch.

### Included constraints and decisions

- `server/discover` accepts only required standard `_meta` and returns exactly
  P09-S10.1: sole version, tools/resources/App extension, server info,
  instructions, private zero-TTL cache hints, and no prompts capability.
- Initialization, initialized notification, legacy ping, and prompts/list are
  unavailable; well-formed calls return `-32601` and create no session state.
- Every request validates standard metadata. Discovery, cancellation,
  tool/resource discovery, launcher read, `commit_validate`, and `tool_help` are
  workspace-context-free; the other tools require one custom worktree afterward.
- Admission order is request shape `-32600`, method `-32601`, metadata/client info
  `-32602`, then version `-32022` with exact data. P09 has no `-32021` case.
- Open MCP extensions remain open. Client info is display/debug only; no stream,
  process, prior call, CWD, or client value supplies cached authority.
- Run one Cargo/check process at a time; poll a yielded/timed-out process to exit,
  never duplicate it, and end every task/review/final/publication gate with the
  Process audit at zero.
- T01's exact update and locked fetch are the sole network-capable commands. Do
  not install, make another online request, retry online, or enable another
  feature; a later cache miss blocks.

### Non-goals

- No C02 issues/catalog; C03 concise/locator/`ReadFormat`; C04 declarations; C05
  reviews/selectable work; C06 PISCT reopen; or C07 presentation/dashboard work.
- No change to 26 names, domain schemas/results, v7/migrations/ledgers/receipts,
  lifecycle/Git, dashboard HTTP, or current structured/compact choices.
- No root/sibling/API artifact, CI/hook/policy, alias, RMCP client/HTTP/auth/Tasks/
  elicitation/sampling/roots/logging/subscriptions, or external workflow change.
- No unsafe allowance, detached resource, reset, unowned kill, or pre-push clean.

### Process audit

This exact audit excludes current-shell ancestry and non-agent Codex Node. It
requires zero output; terminate only a verified owned process tree, then rerun.

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; command=$(ps -p "$pid" -o command=); case "$command" in cargo\ *|*/cargo\ *|rustc\ *|*/rustc\ *|*"$repo/target/"*|*surgeist-agent-mcp*|*mcp_conformance*|*coordination_runtime_contract*|*checks/conformance-comprehensive*|*checks/conformance-stress*|*checks/node-tests*|*node*--test*|*.test.cjs*|*.test.mjs*) ;; *) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); case "$cwd" in "$repo"|"$repo"/*) ps -p "$pid" -o pid=,ppid=,command=; found=1;; "") kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2;; esac; done; test "$found" -eq 0'
```

## Impacts

| Surface | C01 effect |
| --- | --- |
| Public API | Breaking wire-protocol envelope and RMCP-backed descriptor/result model; `CoordinationRuntime`, `CoordinationService`, `ToolName`, all 26 names, and domain request/result meaning otherwise remain unchanged. |
| Dependencies/features | `rmcp = "=3.1.2"`, `default-features = false`, exactly `server`, `macros`, `transport-io`, `schemars`; lockfile delta fully audited; no other direct dependency or feature. |
| Generated artifacts | None; root owns product API artifacts and is excluded. Compiled schemas/descriptors are verified from source, not persisted manually. |
| Docs/examples | README, MCP/conformance/runtime authority docs, plugin metadata, bundled coordination guidance, CLI help, and executable clients state the stateless contract while retaining current 26-tool semantics. |
| MSRV | Repository remains Rust 1.97; RMCP's upstream floor is Rust 1.88 and the resolved graph must pass on installed 1.97.0. |
| Persistence/dashboard | v7 storage, migration, projections, and dashboard HTTP behavior unchanged; only MCP resource/result envelopes adapt. |
| Root follow-up | None. The handoff is to ready C03 and C04 in this leaf only. |
| Unsafe | Prohibited across every tracked or non-ignored untracked owned Rust file. |

## Tasks

### P09-C01-T01. Pin RMCP 3.1.2 and establish modern stateless discovery

- Files/area: `Cargo.toml`, `Cargo.lock`, `src/coordination/mcp.rs`,
  `src/coordination/mcp_support.rs`, `src/coordination/tool_registry.rs`,
  `src/coordination/mod.rs`, any narrowly
  required new private protocol module, and focused router/protocol-foundation
  tests. T01 owns the RMCP compile adaptation; later tasks may edit shared MCP
  seams only after T01 is task-clean.
- Intended behavior/outcome: resolve only the reviewed RMCP feature set, adapt
  macros/models/server lifecycle and every existing tool/resource result to
  RMCP 3.1.2, expose exact closed `server/discover`, and preserve the 26-tool
  inventory and domain behavior while legacy methods remain unavailable.
- RED evidence: before the manifest or production adaptation, add base-compatible
  raw/direct boundary tests and run them against the cycle base:
  `server_discover_matches_modern_closed_contract` fails because discovery is
  absent, `legacy_session_methods_are_unavailable` fails on current initialized/
  ping behavior, and `existing_registry_results_add_only_complete_result_type`
  fails because current results lack the modern envelope. Record focused GREEN
  after implementation; a dependency compile error is not behavioral RED.
- Acceptance criteria:
  - manifest and lock select exact RMCP 3.1.2 and macros 3.1.2, defaults false,
    and no RMCP capability/transport outside the four reviewed features;
  - discovery request rejects non-`_meta` siblings and the response is field-for-
    field P09-S10.1, including open extension points and private zero-TTL hints;
  - prompts are not advertised, legacy methods are unavailable, and no protocol
    Task or `input_required` result exists;
  - all pre-P09 tools, public registry order, annotations, schemas, resources,
    structured/compact content, `isError`, and domain failures remain identical
    except the protocol envelope and required complete `resultType`;
  - inspect the full `Cargo.toml`/`Cargo.lock` delta and resolved feature tree;
    enumerate every added, removed, and version-changed transitive crate, its
    reason, source, license, Rust-version/MSRV fact, and advisory result;
  - `cargo-audit` and `cargo-deny` use only their installed binaries and existing
    advisory/license data; no audit finding, unknown license/source, unreviewed
    feature, or Rust 1.97 failure is accepted.
- Exact commands, serialized in this order:
  1. `CARGO_NET_OFFLINE=false cargo update --package rmcp@2.2.0 --precise 3.1.2`
  2. `CARGO_NET_OFFLINE=false cargo fetch --locked`
  3. `cargo tree --offline --locked --target all --edges features`
  4. `cargo deny --offline --locked list --layout crate`
  5. `cargo audit --no-fetch --file Cargo.lock --deny warnings`
  6. `rustup run 1.97.0 cargo test --offline --locked --lib coordination::mcp_tests::protocol_foundation -- --nocapture`
  7. `cargo test --offline --locked --lib coordination::mcp_tests::router_schema -- --nocapture`
  8. `cargo test --offline --locked --lib coordination::tool_registry::tests -- --nocapture`
  9. `cargo fmt --check`
  10. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  11. `git diff --check ff302f566d9f9cf2441b51d16504553773e84c57 -- Cargo.toml Cargo.lock src/coordination`
  12. the exact Process audit.
- Dependencies: reviewed specification and sequence; no implementation task.
- Intended commit: `feat(mcp): establish rmcp 3 stateless discovery`

### P09-C01-T02. Enforce request-local protocol and workspace admission

- Files/area: `src/coordination/request_workspace.rs`, T01's private protocol
  module, `src/coordination/mcp.rs`, `src/coordination/mcp_tests/protocol_admission.rs`,
  and `src/coordination/mcp_tests/workspace_admission.rs`. This shared seam follows
  T01; it does not own external conformance clients or docs.
- Intended behavior/outcome: decode the required protocol version,
  `ClientCapabilities`, optional `Implementation`, and custom turn workspace on
  every request; apply the exact protocol/domain error partition; remove all
  cached or metadata-less stateful authority from direct, tool-router, and
  resource paths; and keep cancellation on its distinct notification contract.
- RED evidence: `protocol_errors_follow_shape_method_meta_version_order` fails
  because standard per-request metadata is not admitted; `request_authority_is_not_inherited`
  fails when a second stateful call omits metadata after a valid call;
  `role_tools_require_one_current_workspace` fails because worker/reviewer tools
  currently accept absence; and `client_info_never_selects_authority` exposes no
  current typed client-info boundary.
- Acceptance criteria:
  - every JSON-RPC request, including discovery/list/resource requests,
    independently requires exact protocol `2026-07-28` and a valid capabilities
    object; valid optional client info and protocol-prefixed extensions round-trip
    but never affect dispatch or authority;
  - cancellation remains the context-free MCP `notifications/cancelled` shape;
    it validates its request ID and notification metadata independently, carries
    no request-only protocol/capabilities fields, and opens no store or Git state;
  - request-object shape, method availability, `_meta` shape, version, and
    capabilities are checked in that order with exact `-32600`, `-32601`,
    `-32602`, and `-32022` responses; unsupported-version data is exact;
  - context-free operations open no Turso store, inspect no Git, and accept no
    cached workspace; all other 24 current tools independently require the sole
    custom workspace object after protocol admission;
  - zero/multiple/non-object/relative/non-Git/detached/inconsistent/transient
    workspace cases retain the P09-S04.4 closed domain result, retryability, and
    no-read/no-write ordering; foreign target errors remain non-leaking;
  - direct service helpers and router calls exercise the same typed admission;
    removing one request's metadata after a prior success always fails, while a
    later valid request succeeds without stream reset;
  - no tool inventory, domain model/result, store/schema, runtime ownership,
    docs, dependency, or unsafe change.
- Exact commands, serialized in this order:
  1. `cargo test --offline --locked --lib coordination::mcp_tests::protocol_admission -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::mcp_tests::workspace_admission -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::request_workspace::tests -- --nocapture`
  4. `cargo test --offline --locked --lib coordination::mcp_tests -- --nocapture`
  5. `cargo fmt --check`
  6. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  7. the exact Process audit.
- Dependencies: P09-C01-T01 task-clean.
- Intended commit: `feat(mcp): require request-local authority`

### P09-C01-T03. Close stateless runtime and process cleanup

- Files/area: `src/coordination/runtime.rs`, `src/coordination/shared_runtime/`,
  `src/coordination/process/`, `src/coordination/verification.rs`, and focused tests; no T02
  protocol-admission or T04 external-client files.
- Intended behavior/outcome: direct leader and authenticated follower requests
  share one writer under the stateless RMCP lifecycle, while request
  cancellation, stdin close, peer failure, leader shutdown/drop, replacement,
  verification cancellation, and timeout synchronously transfer, reap, or
  fail-closed retain every owned peer, reader, lease, writer, and child process.
- RED evidence: `stateless_peer_cancellation_reaps_request_and_readers` and
  `leader_replacement_waits_for_zero_old_generation_owners` fail until RMCP 3
  request cancellation and waiting semantics are wired into the existing owner;
  `cancelled_stateless_verification_reaps_child_tree` fails if request drop can
  detach the existing process supervisor. Existing cleanup tests are
  characterization evidence, not substitutes for these new stimuli.
- Acceptance criteria:
  - direct and follower calls observe byte-equivalent domain results and one
    pointer-identical leader store/writer; followers never open Turso/dashboard;
  - cancellation is scoped to the request/peer and cannot poison another
    stateless request; every supervisor retains ownership until descendant tree,
    stdout/stderr drains, transaction, and task joins are terminal;
  - leader shutdown/replacement closes or aborts all authenticated peers within
    existing deadlines, releases the lease/writer only after proven cleanup, and
    preserves fail-closed retention for incomplete cleanup;
  - stale generation cannot retain an accepted peer, reader, database owner, or
    writable lease after successful replacement; no second writer is observable
    under follower contention;
  - tests await explicit state/events with diagnostic deadlines and finish with
    zero owned processes; no arbitrary completion sleep, runtime leak, store
    behavior, protocol admission, domain schema, docs, dependency, or unsafe
    change.
- Exact commands, serialized in this order:
  1. `cargo test --offline --locked --lib coordination::shared_runtime::tests -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::runtime::tests -- --nocapture`
  3. `cargo test --offline --locked --lib coordination::process::tests -- --nocapture`
  4. `cargo test --offline --locked --lib coordination::verification::tests -- --nocapture`
  5. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  6. `cargo fmt --check`
  7. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  8. the exact Process audit.
- Dependencies: P09-C01-T02 task-clean.
- Intended commit: `fix(runtime): reap stateless request ownership`

### P09-C01-T04. Close raw, Node, descriptor, and guidance conformance

- Files/area: `tests/conformance/`, runtime/conformance and MCP-speaking Node tests;
  `src/main.rs`, `src/coordination/tool_registry.rs`, `README.md`, `docs/`,
  `.mcp.json`, `.codex-plugin/plugin.json`, `skills/coordination/SKILL.md`,
  `checks/guidance-validation`, and coupled fixtures. Shared seams follow T01;
  no production protocol semantics move here.
- Intended behavior/outcome: every real stdio, follower, Node, descriptor,
  resource, help, manifest, and guidance consumer uses `server/discover` and
  self-describing per-request metadata, agrees on the exact modern envelope, and
  proves unchanged current 26-tool behavior without importing later P09 work.
- RED evidence: the Rust and Node clients fail because they still send
  `initialize`/`notifications/initialized` and omit standard metadata from later
  requests; raw discovery/error/resultType assertions are absent; docs and
  guidance still allow metadata-less role tools and omit RMCP 3.1.2/MCP
  2026-07-28; executable descriptor/help comparisons do not require the modern
  envelope.
- Acceptance criteria:
  - raw stdio proves exact discovery bytes semantically, closed params, private
    zero-TTL hints, no prompts, unavailable ping/legacy methods, and the complete
    error partition including request IDs and unsupported-version data;
  - Rust and Node clients attach fresh standard metadata to every request and
    fresh custom workspace metadata only where required; optional client info
    changes no result; cancellation and replacement end with zero processes;
  - `tools/list`, resource list/read, `tools/call`, every current descriptor and
    schema, CLI help, plugin registration, and the fixed widget resource carry
    complete `resultType` and preserve exact pre-P09 26-tool semantics;
  - direct, raw, leader, follower, restart, high-contention, malformed-line,
    bounded-reader, resource, and Node paths agree without an initialization
    state or second writer;
  - docs name exact RMCP/version/features, request-local protocol/workspace
    authority, context-free set, errors, discovery result, runtime cleanup,
    current 26 tools, v7 persistence unchanged, and standalone no-root boundary;
  - validation derives claims from compiled descriptors/runtime responses and
    the exact cycle base; it does not assert test inventory or later P09
    completion. No C02+ name/schema/presentation/review/reopen change lands.
- Exact commands, serialized in this order:
  1. `SURGEIST_CONFORMANCE_SCENARIO=stateless-protocol-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  2. `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  3. `checks/conformance-comprehensive`
  4. `checks/conformance-stress`
  5. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  6. `checks/node-tests`
  7. `checks/guidance-validation ff302f566d9f9cf2441b51d16504553773e84c57`
  8. `checks/plugin-validation`
  9. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
  10. `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`
  11. `cargo run --offline --locked --bin surgeist-agent-mcp -- serve --help`
  12. `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_start --help`
  13. `cargo run --offline --locked --bin surgeist-agent-mcp -- worker_prompt --help`
  14. `cargo run --offline --locked --bin surgeist-agent-mcp -- commit_validate --help`
  15. `cargo run --offline --locked --bin surgeist-agent-mcp -- tool_help --help`
  16. `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`
  17. `cargo doc --offline --locked --no-deps`
  18. `cargo fmt --check`
  19. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  20. the exact Process audit.
- Dependencies: P09-C01-T03 task-clean.
- Intended commit: `docs(mcp): close stateless protocol conformance`

## Completion

### Observable cycle acceptance

- Exact audited RMCP 3.1.2/four-feature graph passes Rust 1.97 with no unexplained
  dependency, source, license, advisory, or MSRV delta.
- Discovery, metadata, client info, workspace admission, methods, and errors are
  stateless and exact; direct/raw/leader/follower/Node preserve one writer and all
  26 domain behaviors except envelope/`resultType`.
- All cleanup owners reach zero; source/descriptors/help/docs/plugin/guidance/
  clients agree; v7 and later P09 semantics are unchanged; no root or unsafe.

### Ordered review, final gates, publication, and cleanup

1. Before T01, change only the administrative status to `in_progress`. For each
   task in order, use one fresh `surgeist-worker`, commit only its owned logical
   range, run its acceptance commands and Process audit, then use a fresh
   `surgeist-task-reviewer` on the exact ordered task range. Any finding receives
   a fresh focused worker commit and a fresh full-range task re-review; the
   coordinator reruns that task's commands and audit before advancing.
2. After all four tasks are `TASK_CLEAN`, change only this plan status to
   `complete` in a separate commit. Run the following exact final list serially;
   wait/poll any yielded process rather than starting another:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/guidance-validation ff302f566d9f9cf2441b51d16504553773e84c57
checks/plugin-validation
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- serve --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
cargo tree --offline --locked --target all --edges features
cargo deny --offline --locked list --layout crate
cargo audit --no-fetch --file Cargo.lock --deny warnings
git fsck --full --strict
sh -c 'manifest=$(mktemp); trap '\''rm -f "$manifest"'\'' EXIT HUP INT TERM; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | sort -zu >"$manifest"; test -s "$manifest"; xargs -0 -n 1 sh -c '\''rg -n --pcre2 '\''\''\''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'\''\''\'' "$1"; status=$?; test "$status" -eq 1'\'' sh <"$manifest"'
```

3. Run the exact Process audit. Inspect `git status --short`, every task span,
   `cycle_base..cycle_head`, `git diff --check`, and the complete dependency and
   owned-file inventories. A formatter, check, generator, or audit that changes
   source returns the plan to `in_progress`, the affected task to a fresh worker
   and reviewer, then repeats step 2.
4. Give a fresh `surgeist-holistic-reviewer` the exact cycle range, this reviewed
   plan revision, exact referenced spec/sequence sections and revisions, task
   verdict artifacts, and final evidence. Resolve every finding through the
   affected task and repeat task review, status completion, final gates, and
   holistic review until `CLEAN`.
5. On the exact holistic-reviewed head, rerun step 2's command list and Process
   audit. Fetch `origin/main`. If it differs from the cycle base, follow the
   publication gate's patch-ID/range-diff reconciliation and repeat every
   invalidated plan/task/final/holistic review; never rewrite remote history.
   Land the reviewed candidate on clean local `main`, then rerun step 2's list
   and audit on local `main`.
6. Resolve `expected_remote_sha` and immutable `candidate_sha` immediately before
   push, prove a fast-forward, and publish only with this compare-and-swap lease:

```sh
sh -c 'expected_remote_sha=$(git ls-remote --exit-code origin refs/heads/main | awk '\''{print $1}'\''); candidate_sha=$(git rev-parse HEAD); test "$(git rev-parse --abbrev-ref HEAD)" = main; git merge-base --is-ancestor "$expected_remote_sha" "$candidate_sha"; git push --porcelain --force-with-lease=refs/heads/main:"$expected_remote_sha" origin "$candidate_sha":refs/heads/main'
git fetch origin main
sh -c 'candidate_sha=$(git rev-parse HEAD); local_sha=$(git rev-parse main); tracking_sha=$(git rev-parse refs/remotes/origin/main); remote_sha=$(git ls-remote --exit-code origin refs/heads/main | awk '\''{print $1}'\''); test "$candidate_sha" = "$local_sha"; test "$candidate_sha" = "$tracking_sha"; test "$candidate_sha" = "$remote_sha"; printf '\''candidate=%s remote=%s\n'\'' "$candidate_sha" "$remote_sha"'
```

7. Only after successful remote readback, run the exact Process audit at zero.
   Then record target size, run `cargo clean` as the only Cargo process and
   capture Cargo's `Removed ... files, ... bytes` output, record the post-clean
   target state, rerun the audit, and prove the worktree remains clean:

```sh
du -sk target
cargo clean --offline --locked
sh -c 'if test -e target; then du -sk target; else printf '\''target removed\n'\''; fi'
git status --short
```

8. Run the exact Process audit once more. Handoff the candidate/remote SHA,
   reviewed planning revisions, task ranges and RED/GREEN evidence, dependency
   and unsafe evidence, process audits, Cargo removal counts/bytes, and the
   request-local protocol/runtime contract to ready C03 and C04. No root handoff
   or later-cycle implementation is part of C01.

### Genuine blockers

- The sole online update cannot cache the exact graph, or an offline gate later
  proves a missing artifact.
- The contract requires another feature/dependency, unsafe, cached authority,
  second writer, changed domain behavior, or has an unclosed audit/MSRV defect.
- Unowned state/processes, incomplete cleanup, missing tooling, or bounded remote
  reconciliation prevents review/publication.
