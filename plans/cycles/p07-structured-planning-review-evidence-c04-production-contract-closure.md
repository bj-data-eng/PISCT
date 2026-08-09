# P07-C04 Production Contract Closure and Leaf Handoff

## Header
- Cycle ID: P07-C04
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `fce332910342396ad705934a968d0330117a236c`
- Reviewed specification:
  `plans/specs/p07-structured-planning-review-evidence.md`
- Specification revision: commit
  `44c5d40bb97cc345278951c29dee67a1b5932fc1`, normalized SHA-256
  `3ea522041632a43b49719f6cf491536fcf68d9937bca85fe36161d7f39188096`
- Specification sections: P07-S01 and P07-S02 initiative boundary; P07-S03
  public compatibility; P07-S08 result/retry contract; P07-S10 and P07-S11
  public reads; P07-S12; P07-S14.5; P07-S15; P07-S16 documentation/root
  handoff; P07-S18.
- Reviewed sequence:
  `plans/sequences/p07-structured-planning-review-evidence.md`
- Sequence revision: commit
  `1fb074dbd09c0ac28d6f67120294029eeb7d4b6d`, normalized SHA-256
  `5734060e8379ec9b8dce1e6964bffbe488089ec12d2d401ba214b106ce45da56`
- Sequence entry: P07-C04, Production contract closure and leaf handoff.
- Bounded outcome: real MCP stdio and compiled discovery expose the exact closed
  report, receipt, page, compact-count, and structured-error contracts;
  repository and bundled agent-facing guidance describe their authority and
  limits; the published leaf candidate is ready for a separately authorized
  root gitlink/API-artifact refresh.

## Boundary
### Current evidence

- P07-C03 is published and remotely verified at this cycle base. Local `main`,
  `origin/main`, and observed remote `main` agree. User-owned untracked `tmp/`
  remains outside the cycle.
- Exact schema identity remains `surgeist-agent:coordination:v6`, digest
  `sha256:ecd732b7f72f120dd1ca11204f87a90635ff11211be9e93cc7098516c46ca490`.
  C01 owns migration/association storage, C02 owns bounded readback, and C03 owns
  the complete report model, write/retry/replay, administrative recovery, and
  dashboard consumption. C04 changes none of those production implementations.
- Direct service tests already prove clean and changes-requested decisions,
  normalized-order IDs, exact and changed retry, invalid input, rollback/rebuild,
  C02 pages, compact counts, administrative recovery, and dashboard projection.
  Raw stdio has not yet demonstrated those report-specific request/result/error
  relations as one public transport contract.
- The conformance harness already starts the real `serve` binary, records exact
  JSON-RPC frames, checks structured content/error envelopes, validates every
  fully inlined `tools/list` descriptor and compact-help fingerprint, and proves
  JSON `tool_help` equals discovery. It needs one product-semantic fast scenario,
  not a second harness or a planning-ID registry.
- C03 updated source-derived submit/status fingerprints and generic lifecycle
  fixtures where its stricter boundary required them. C04 expects no production
  descriptor change; static fingerprints change only if a compiled source
  contract intentionally changes.
- `README.md` and `docs/mcp-reference.md` describe C02 pages/counts but omit the
  final authored report/receipt/retry and report-free recovery contract; the MCP
  reference still states the pre-C03 clean-scope limitation.
- `.codex-plugin/plugin.json` and `skills/coordination/SKILL.md` still advertise
  v5. The coordination skill's submit flow does not instruct callers to supply
  the closed planning-review report or recover an exact committed receipt.
  Repository-local agent profiles contain no stale product contract and need no
  change.
- `docs/conformance.md` still presents nonexistent historical catalog files,
  planning/coverage inventories, frozen counts, and host timing observations as
  current harness guidance. Those are not current source facts and cannot become
  product/test authority under P07.

### Resolved decisions, constraints, and non-goals

- Add one stable product-semantic imperative scenario to the fast tier. Its ID
  describes structured planning-review transport behavior and contains no P07,
  C04, plan, task, or coverage identifier.
- The scenario uses only the real stdio client and public lifecycle/tool calls.
  It may extend focused harness helpers for an authored returned report, exact
  raw retry, and page requests, but it cannot query Turso, seed rows, call private
  service APIs, inspect source, or receive credit from a test-name inventory.
- Build public state through ordinary hierarchy/document/planning flows. Through
  raw `tools/call`, prove one clean accepted report with empty finding IDs, one
  changes-requested returned report with normalized IDs/authored fields, an
  exact byte-equivalent retry, a changed retry conflict, one invalid report, and
  a cursor-pinned page read.
- For every success, verify protocol `isError` is absent/false, structured content
  is closed and exact, and required receipt/page fields are non-null. For invalid
  and changed requests, verify `isError`, `ToolFailure` code/retryability, and no
  mutation through public readback.
- The page evidence proves report attribution, authored detail, role cursor,
  totals, and independent cursors. Compact status proves current finding and
  clean/changes-requested evidence counts plus truncation without authored detail.
- The same scenario exercises existing compiled discovery/help validators, then
  makes targeted semantic assertions for `coordinator_submit` report/receipt and
  `coordinator_status` review-page/result fields. Do not duplicate the router
  schema generator or maintain a second descriptor catalog.
- Keep the scenario and helper logic in focused conformance modules. Do not grow
  the already broad `tests/conformance/scenarios.rs` or create a completion-
  inventory gate; minimal registry wiring is delegation only.
- Reconcile `README.md` and `docs/mcp-reference.md` to the final source contract:
  accepted-clean, returned-changes-requested, null summary, normalized IDs,
  exact/changed retry, structured failures, JSON page/cursor restart, compact
  count/detail limits, administrative recovery separation, and dashboard
  non-authority.
- Update `.codex-plugin/plugin.json` and `skills/coordination/SKILL.md` from v5 to
  exact v6 and add operational report/retry/page guidance. The bundled skill must
  tell agents to obtain immutable revision/section targets from the frozen
  planning snapshot and never invent IDs or use the dashboard as review truth.
- Reduce `docs/conformance.md` to current executable harness facts and exact rerun
  controls. Remove nonexistent catalog references, historical plan/coverage
  inventories, copied counts/digests, and dated host timings. Scenario registry
  membership may be described from live source, but planning identifiers and
  authored coverage counts are never acceptance authority.
- Add `checks/guidance-validation` as the single deterministic writing check for
  this cycle's non-plan guidance. Given the immutable T02 assignment base, it
  validates the exact changed-artifact allowlist, UTF-8/LF/trailing-whitespace/
  one-final-newline rules, unresolved placeholders, local Markdown links,
  documented repository paths and executable check commands, plugin JSON, and
  exact authority anchors against current `Cargo.toml`, compiled MCP discovery/
  help, and the v6 storage-contract test. It reports each predicate and fails
  closed; it does not score prose, enumerate test coverage, or contain planning
  identifiers.
- Do not modify repository-local agent profiles unless a concrete source contract
  mismatch is found; generic dispatch prose is not a reason to churn them.
- Do not modify `src/coordination`, schema/migration, dependencies/features,
  package/MSRV, dashboard routes/views, root repository, gitlinks, or root-owned
  generated API artifacts. Root integration begins only after C04 is clean,
  published, remotely verified, and separately authorized.
- Preserve and never inspect/edit/stage/publish `tmp/`. Use installed locked/
  offline tooling. Surgeist-owned Rust remains free of `unsafe` everywhere.

## Impacts

- Public API: no new operation or source contract; raw stdio and documentation
  close the additive `coordinator_submit.review_report`,
  `OperationResult.review_report`, `coordinator_status.review_page`, structured
  errors, and compact counts already implemented by C01-C03.
- Dependencies/features/package/MSRV: unchanged (`surgeist-agent` 0.8.0, Rust
  1.97, edition 2024).
- Schema/migrations/serialization: unchanged exact v6 and private v5 migration;
  no new event or projection shape.
- Generated artifacts: no leaf-generated artifact. Compiled discovery is tested
  from source; root owns product API generation/audit artifacts.
- Documentation/guidance: README, MCP/conformance docs, plugin description, and
  bundled coordination skill become source-accurate. Agent profiles remain
  unchanged absent an evidenced mismatch.
- Root follow-up: hand off the exact published leaf SHA, additive MCP effects,
  v6 identity/digest, and required root gitlink/API-artifact refresh without
  mutating root.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks

### P07-C04-T01. Prove structured review behavior through raw stdio

- Files/area: focused new module(s) under `tests/conformance/`; minimal lifecycle
  helper and scenario registration/delegation; existing discovery/help contract
  validators; no production source.
- Intended behavior/outcome: one public-only fast stdio scenario proves report
  request decoding, structured receipt/page content, exact/changed retry,
  structured invalid-input failure, compact counts, and compiled submit/status
  discovery/help parity.
- RED evidence:
  - `structured-planning-review-transport` cannot run because no imperative
    scenario is registered;
  - clean/returned raw assertions fail because the harness exposes only a generic
    accepted-clean convenience and no authored returned-report helper;
  - exact/changed retry and invalid-report wire assertions fail because no
    scenario records their response envelopes and no-effect readback;
  - targeted raw descriptor/page/compact assertions are absent.
- Acceptance criteria:
  - a fresh real-server fixture creates immutable planning revisions and reaches
    planning review without SQL, private service calls, seeded report rows,
    source parsing, sleeps, or plan identifiers;
  - raw clean acceptance returns exact disposition/evidence/snapshot fields and
    empty finding IDs; raw changes-requested return normalizes wire order and
    returns matching IDs whose page rows retain every authored field/binding;
  - replaying the semantic request with reordered findings returns byte-equivalent
    structured content and original cursor/IDs; changed severity/text/outcome for
    the occupied retry key is non-retryable `coordination_rejected` without a new
    event/report row;
  - an invalid report yields protocol `isError: true`, non-retryable
    `invalid_input`, a closed bounded `ToolFailure`, and unchanged status;
  - JSON page read proves review cursor, independent page totals/next cursors,
    report association, and complete detail; compact status proves counts and
    truncation while excluding authored summary/detail;
  - real `tools/list`, compact help, and JSON help validate the complete existing
    contract and targeted submit/status nested shapes; fingerprints remain
    unchanged unless compiled source intentionally differs;
  - scenario ID is stable product vocabulary, fast-tier selection and exact
    filter work, diagnostics/cleanup remain bounded, and no catalog/coverage/
    completion inventory is introduced;
  - no production, schema, migration, dependency, feature, docs/guidance, root,
    dashboard, public Rust, or unsafe change lands.
- Exact commands:
  - `SURGEIST_CONFORMANCE_SCENARIO=structured-planning-review-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: published P07-C03 candidate at the cycle base; no C04 task
  precedes T01.
- Intended commit: `test(mcp): cover structured review transport`

### P07-C04-T02. Reconcile agent-facing contract and leaf handoff guidance

- Files/area: `README.md`, `docs/mcp-reference.md`, `docs/conformance.md`,
  `.codex-plugin/plugin.json`, `skills/coordination/SKILL.md`, and
  `checks/guidance-validation`; agent profiles only if an exact stale contract
  is demonstrated.
- Intended behavior/outcome: repository and bundled product guidance state the
  exact v6 report/receipt/retry/page/error contract, current conformance truth,
  dashboard limit, and separate root-handoff boundary without historical
  planning inventories.
- RED evidence:
  - plugin and coordination-skill validation fails a focused v6 contract
    assertion because both still advertise v5;
  - MCP documentation assertion fails because authored decisions/retry/admin
    recovery are missing and clean descendant scope is described as future;
  - conformance documentation assertion fails because it references nonexistent
    catalog files and copied historical coverage/count authority.
  - deterministic guidance validation is absent, so the complete changed-file
    inventory, byte-level writing rules, links, commands, paths, and authority
    anchors cannot be checked as one reproducible predicate set.
- Acceptance criteria:
  - README and MCP reference agree with compiled request/result/page/error shapes,
    validation/outcome matrix, normalization and ID ownership, exact/changed
    retry, cursor restart, compact/detail separation, and report-free recovery;
  - both state that dashboard is a bounded current-finding consumer, not report
    history, review cleanliness, paging, or mutation authority;
  - plugin manifest and coordination skill name exact v6 and operationally guide
    planning reviewers through clean/changes reports, frozen revision/section
    targets, exact retry, and JSON readback without exposing internal IDs;
  - conformance guide names only current files, runner tiers, filters, bounded
    diagnostics, cleanup, and public transport behavior; nonexistent catalogs,
    frozen planning/coverage inventories, copied digests/counts, and dated timing
    observations are absent;
  - bundled skill validation and repository docs checks are behavioral/content
    checks, not source-text coverage bookkeeping or plan-identifier gates;
  - `checks/guidance-validation <T02-assignment-base>` accepts exactly
    `README.md`, `docs/mcp-reference.md`, `docs/conformance.md`,
    `.codex-plugin/plugin.json`, `skills/coordination/SKILL.md`, and itself as
    the T02 changed-artifact inventory, rejecting a missing or extra path;
  - for every allowed text artifact the validator proves valid UTF-8, LF-only
    endings, no trailing whitespace, exactly one final newline, and no unresolved
    `TODO`, `TBD`, `FIXME`, `???`, template bracket, missing-link, or example-as-
    fact marker; every repository-relative Markdown link resolves;
  - every documented repository path exists at validation time, every named
    `checks/*` command is executable, `.codex-plugin/plugin.json` parses, and
    documented package/MSRV, v6 identity/digest, MCP request/result/help facts,
    ownership boundary, and command inventory agree with `Cargo.toml`, the exact
    v6 storage-contract test, compiled discovery/help, and executable commands;
  - the validator prints the artifact inventory and a named PASS predicate for
    formatting, placeholders, links, paths/commands, plugin JSON, and authority
    comparisons so final evidence is auditable without inferring success;
  - no production/source schema, event, persistence, dependency, feature,
    package/MSRV, agent-profile churn without evidence, root artifact, or unsafe
    change lands.
- Exact commands:
  - `checks/guidance-validation <T02-assignment-base-full-SHA>`
  - `checks/plugin-validation`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  - `cargo doc --offline --locked --no-deps`
- Dependencies: P07-C04-T01.
- Intended commit: `docs(mcp): close structured review contract`

## Completion
### Observable cycle acceptance

- Raw stdio proves clean, changes-requested, exact retry, changed conflict,
  invalid input, paged read, compact counts, structured envelopes, and compiled
  discovery/help parity through the real server with no private row seeding.
- Source, README, MCP/conformance docs, plugin metadata, and bundled coordination
  skill agree on exact v6 authority, report/receipt/retry/page semantics,
  administrative recovery, and dashboard limits.
- No planning IDs, coverage inventories, source parsing, private SQL, or test-name
  lists become product/test authority. No C01-C03 production behavior, schema,
  dependency, feature, public Rust surface, agent profile, root repository, or
  unsafe allowance changes.

### Final command list

```text
cargo fmt --check
SURGEIST_CONFORMANCE_SCENARIO=structured-planning-review-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/plugin-validation
checks/guidance-validation <P07-C04-T02-assignment-base-full-SHA>
git fsck --no-dangling
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

First prove there is no nonignored untracked owned Rust outside the explicitly
excluded user-owned `tmp/`, then run this complete tracked owned-Rust scan from
the repository root. The wrapper converts ripgrep's no-match exit 1 to success;
any textual match or tool error fails the command. Its attribute branch spans
lines and covers direct or `cfg_attr`-nested unsafe attributes, legacy unsafe
attributes, and unsafe-enabling lint allowances.

```sh
test -z "$(git ls-files --others --exclude-standard -- '*.rs' ':(exclude)tmp/**')"
git ls-files -z -- '*.rs' | xargs -0 sh -c '
pattern='"'"'#\s*!?\s*\[[^]]*(?:unsafe\s*\(|no_mangle\b|export_name\b|link_section\b|naked\b|(?:allow|expect)\s*\([^)]*\b(?:unsafe_code|unsafe_op_in_unsafe_fn)\b|allow_internal_(?:unsafe|unstable)\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'"'"'
if rg -n -U --pcre2 "$pattern" "$@"; then
  exit 1
else
  scan_exit=$?
  test "$scan_exit" -eq 1 || exit "$scan_exit"
fi
' sh
```

Final evidence also includes the exact cycle-range diff/inventory, the named
PASS predicates from `checks/guidance-validation`, this no-match unsafe scan,
clean task reviews, one clean holistic review, and a complete post-review command
rerun at the unchanged candidate.

### Handoff

After automated landing, push, remote readback, and temporary-resource cleanup,
return the canonical `SURGEIST_HANDOFF: CRATE_CANDIDATE` with
`status: READY_FOR_ROOT`. It must record:

- repository identity/absolute path, crate, configured authority remote and URL,
  `main`, immutable cycle base/head, remote tip accepted by push, and observed
  readback tip, proving the candidate equals or is an ancestor of that readback;
- every candidate commit, objective result, absolute reviewed specification,
  sequence, and C04 plan paths with their reviewed revisions/section or cycle
  entry, plus each ordered T01/T02 implementation and later-fix range;
- behavior evidence preserving the material RED and GREEN relation for each
  task, then every exact final command and outcome, including guidance PASS
  predicates and the owned-Rust no-match scan;
- CLEAN specification, sequence, C04 plan, each task, and exact-range holistic
  review results; additive submit/status entry points, unchanged dependencies/
  features/public Rust, no leaf-generated artifact, documentation effects, and
  no Surgeist-owned unsafe;
- publication proof that the working tree is clean except the explicitly excluded
  user-owned `tmp/`, local `main` equals the authority tracking ref and observed
  remote main, the candidate ancestry holds, and every per-cycle temporary-
  resource-ledger entry is safely removed;
- root actions required: promote the leaf gitlink to the immutable candidate and
  regenerate/verify root-owned API audit artifacts and affected root integration
  evidence. Root mutation is not authorized by this handoff.

If any required field or proof is unavailable, return `BLOCKER`, not a partial
candidate report.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe` or modify C01-C03
  production behavior/schema to make transport evidence pass.
- Required locked/offline tooling or cached dependencies are unavailable and no
  installed equivalent supplies the evidence.
- User-owned state overlaps an owned C04 path and cannot be isolated safely.
- The real stdio harness cannot expose the already-implemented structured
  request/result/error/page contract without a new dependency or product API.
