# P10-C01 Bounded Observable Transports

## Header

- Cycle ID: P10-C01
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `69d07f507a466ab3aca8af6cd953d1bfc849e25a`
- Reviewed specification: `plans/specs/p10-transport-boundary-corrections.md`
  at `e36c82fcb54ec26ebd84c099a51c65011e1550cf`, normalized SHA-256
  `e10bee49deb02ee172a8baf745722ac044bfb3e55b61596ae1f9f986115f1fc1`.
- Specification sections: P10-S00 through P10-S07.
- Reviewed sequence: none; P10 is one cycle in one repository.
- Bounded outcome: return a canonical parse error for malformed JSON, enforce
  the existing 2 MiB MCP line ceiling on direct and follower input, and make the
  tested dashboard `GET`/`HEAD` contract consistent across product guidance.

## Boundary

### Current evidence and decisions

- `StatelessIoTransport` currently clears invalid JSON without responding; a
  production malformed-line probe returned zero stdout bytes.
- Authenticated followers use `BoundedLineReader` with
  `MAX_MCP_MESSAGE_BYTES`, while direct leader stdio reaches the line-buffering
  transport without that wrapper.
- Dashboard routing, response suppression, and `Allow` already implement
  `GET`/`HEAD`; only explicit characterization and three shipped guidance
  surfaces are missing.
- MCP 2026-07-28 through pinned RMCP `=3.1.2` omits unreadable `id` from a parse
  error. The cycle does not synthesize `id: null`.
- `StatelessIoTransport::new` will own the one line bound for every service path;
  follower-only wrapping will be removed rather than retained in parallel.

### Non-goals

- No tool/schema, request-authority, lifecycle/review, persistence, route,
  dashboard mutation, dependency, feature, MSRV, root, sibling, migration,
  compatibility, validator, or unrelated architectural change.
- No alternate transport or second MCP byte limit.
- No Surgeist-owned `unsafe`.

## Impacts

| Surface | Effect |
| --- | --- |
| Public API | Corrective MCP wire behavior for invalid/oversized input; Rust front door and tool schemas unchanged. |
| Dependencies/features/MSRV | Unchanged; use existing Tokio, RMCP `=3.1.2`, and Rust 1.97. |
| Persistence/generated artifacts | Unchanged. |
| Docs/examples | README, dashboard documentation, and bundled coordination skill adopt `GET`/`HEAD`. |
| Root follow-up | None. |
| Unsafe | Prohibited across all owned Rust. |

## Tasks

### P10-C01-T01. Bound MCP input and report malformed JSON

- Files/area: `src/coordination/protocol_transport.rs`,
  `src/coordination/shared_runtime/mod.rs`, direct protocol-admission tests, and
  production runtime-contract tests.
- Intended outcome: one transport-owned 2 MiB line limit applies to leaders and
  followers; syntactically invalid JSON receives `-32700` with omitted `id` and
  does not poison the following request.
- RED evidence: add
  `malformed_json_returns_parse_error_and_preserves_session` and show the
  response deadline expires or no response is present; add production-process
  `direct_leader_stdio_reports_malformed_json_and_preserves_session` with the
  same malformed-then-valid exchange; add
  `direct_leader_stdio_accepts_exact_message_limit` as a required production
  characterization; add
  `direct_leader_stdio_rejects_first_byte_past_limit` and show the oversized line
  reaches dispatch instead of bounded termination.
- Acceptance criteria:
  - malformed JSON produces exactly one MCP parse-error response with code
    `-32700`, message `Parse error`, no `id`, and no data, then the next valid raw
    request succeeds at both the transport seam and a direct production leader
    process;
  - well-formed invalid request shapes retain `-32600`;
  - all `CoordinationService::serve` paths install one 2 MiB pre-LF limit;
    the named direct production tests prove exactly 2 MiB is admitted and 2 MiB
    plus one ends the session without parse or dispatch;
  - LF resets the bound, follower regressions remain green, and no new public
    type, dependency, or limit is introduced.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::mcp_tests::protocol_admission -- --nocapture`
  2. `cargo test --offline --locked --lib coordination::shared_runtime::tests::authenticated_mcp_input -- --nocapture`
  3. `cargo test --offline --locked --test coordination_runtime_contract direct_leader_stdio -- --nocapture`
  4. `cargo fmt --check`
  5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: reviewed P10-C01 plan only.
- Intended commit: `fix(transport): bound and report malformed MCP input`

### P10-C01-T02. Align the dashboard method contract

- Files/area: `src/coordination/dashboard.rs`, `README.md`,
  `docs/dashboard.md`, `skills/coordination/SKILL.md`, and existing source-contract
  assertions.
- Intended outcome: retain the existing read-only `GET`/`HEAD` behavior and make
  tests and every shipped guidance surface state it consistently.
- RED evidence: change the source-contract assertion to require the `GET`/`HEAD`
  claim and show it fails against current guidance before correcting the three
  sources. Add `head_matches_get_headers_without_body` as baseline
  characterization of the chosen behavior.
- Acceptance criteria:
  - a real loopback GET/HEAD pair has equal status, content type, content length,
    cache/security headers, and `Allow: GET, HEAD`, with a normal GET body and an
    empty HEAD body;
  - unsupported methods remain non-mutating and fail closed;
  - README, dashboard documentation, and bundled coordination guidance contain
    the tested `GET`/`HEAD` contract and no GET-only claim;
  - routes, queries, projections, UI behavior, and mutation authority do not
    change.
- Exact commands:
  1. `cargo test --offline --locked --lib coordination::dashboard::tests -- --nocapture`
  2. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  3. `checks/plugin-validation`
  4. `! rg -n 'GET-only' README.md docs/dashboard.md skills/coordination/SKILL.md`
  5. `cargo fmt --check`
  6. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P10-C01-T01 task-clean because both tasks update
  `tests/coordination_runtime_contract.rs`.
- Intended commit: `fix(dashboard): align GET and HEAD contract`

## Completion and handoff

Cycle acceptance requires both task ranges task-clean, this plan marked
`complete` in its separate status commit, a clean holistic review over
`69d07f507a466ab3aca8af6cd953d1bfc849e25a..cycle_head`, and a clean worktree
after these commands:

1. `cargo fmt --check`
2. `cargo test --offline --locked --all-targets`
3. `checks/conformance-comprehensive`
4. `checks/conformance-stress`
5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
6. `cargo build --offline --locked --release --bin surgeist-agent-mcp`
7. `checks/node-tests`
8. `checks/plugin-validation`
9. `git diff --check`
10. `sh -c 'files=$( { git ls-files "*.rs"; git ls-files --others --exclude-standard "*.rs"; } | sort -u); test -n "$files"; ! rg -n --pcre2 '\''#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\'' $files'`
11. `git status --short --branch`

The completed leaf candidate requires the standard local-main landing,
authority-remote publication/readback, and leaf handoff. A required dependency,
migration, public route/tool change, root/sibling edit, external installation,
or Surgeist-owned `unsafe` is a blocker rather than an expansion of this cycle.
