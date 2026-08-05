# P05/C01 Behavioral Test Evidence

## 1. Header

- Cycle ID: `P05/C01`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `1b4f2d1056f8414acb6e02128373ccc24247a31e`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `713801100d40a47167e1e0b1e76f2f25dc6e0e50b538a73ab9e427621714589b`
- Specification sections: QR-1, QR-2, QR-4, QR-8, QR-11, QR-13.1 through
  QR-13.3, QR-13.9, and QR-13.11
- Reviewed sequence: `plans/sequences/p05-quality-remediation.md`
- Sequence revision:
  `1fd0f09ee3f94bd6e4bdbd8339a0a5c733bc8f7e62e3fd9c01deffed94cbb84d`
- Sequence entry: `P05/C01 Behavioral Test Evidence`
- Bounded outcome: retained tests exercise product behavior or permitted non-plan
  product artifacts; forbidden proxy tests and historical plan identifiers are
  absent; Node tests use the current workspace release binary; and all three Rust
  conformance tiers are explicit required checks.

## 2. Boundary

### 2.1 Included current evidence

- Rust unit and integration tests inspect raw Rust source and documentation to
  assert module layout, symbol inventory, source tokens, registrations, or test
  coverage rather than product outcomes.
- Generated conformance meta-tests inspect generated Rust source; these do not
  execute the generated behavior they claim to protect.
- Historical `pNN_cNN_tNN_` prefixes bind hundreds of tests and helpers to former
  planning identities.
- Comprehensive and stress conformance entry points are ignored by the ordinary
  all-target suite and have no dedicated entries in `.surgeist/checks.json`.
- Node fixtures resolve `target/release/surgeist-agent-mcp` implicitly, allowing a
  missing or stale build to alter test evidence.
- The Unix lifecycle fixture tests real signal/process-group cleanup; the Windows
  owning path has no equivalent behavioral fixture.

### 2.2 Constraints and resolved decisions

- A test that parses a plan, TSV file, or raw source, or asserts plan/cycle/task/
  test/review/publication completion, is deleted or replaced without exception.
- A permitted exact-artifact test exercises a non-plan product manifest, JSON
  schema, generated product artifact, or protocol descriptor through its
  consumer and asserts a product result.
- Deleting redundant proxy evidence does not require a replacement when an
  existing behavioral test already proves the contract.
- A replacement test first demonstrates RED only when deletion exposes a real
  product behavior gap. Test-only removal or renaming records the failing
  before-state inventory rather than manufacturing a product failure.
- Node binary selection uses one required absolute environment variable; no test
  has an implicit fallback.
- Windows execution is provisionally deferred exactly as authorized in QR-8.4;
  local checks do not claim a Windows pass.
- Existing untracked `tmp/` remains user-owned and untouched.

### 2.3 Non-goals

- No production behavior, MCP operation, persistence model, public Rust API,
  dashboard behavior, or Git/process implementation changes.
- No general task runner, check-schema extension, CI workflow, dependency, or
  downloaded tool.
- No detailed work from P05/C02 or later cycles.

## 3. Impacts

- Public API: unchanged.
- Dependencies/features: unchanged.
- Generated artifacts: generated Rust test implementations may remain, but tests
  may not parse their source; no product generator output is changed by hand.
- Docs/examples: README verification commands may be updated only to reflect the
  hermetic Node prerequisite and dedicated conformance checks.
- MSRV: unchanged at Rust 1.97.
- Root follow-up: none for this cycle.
- Unsafe: all owned Rust remains free of `unsafe`.

## 4. Tasks

### P05/C01/T01 Retain Only Product-Behavior Test Evidence

- Files/area: `tests/coordination_runtime_contract.rs`, source-inspecting tests in
  `src/coordination/`, source/plan/TSV/meta tests under `tests/conformance/`, and
  Node tests that read implementation assets or source, including
  `tests/widget_bridge.test.mjs` and `tests/dashboard-ui.test.cjs`.
- Intended outcome: delete redundant forbidden tests and replace only uncovered
  product contracts through crate-private behavior or the public Rust,
  MCP/HTTP/CLI front door. No retained test reads a plan, TSV, or Rust source or
  proves workflow/test completion.
- RED evidence: record the exact pre-change forbidden-test inventory. For each
  behavior replacement, run the smallest new test before correction and require
  failure for the missing observable behavior; do not create RED for pure
  deletions.
- Acceptance criteria:
  - every changed or deleted proxy assertion has a recorded behavioral
    counterpart or a recorded existing behavioral test that makes it redundant;
  - no retained test parses raw Rust, plans, or TSV files;
  - generated test code is exercised as compiled behavior rather than parsed as
    text; and
  - Node UI/widget tests execute imported behavior or an observable runtime
    boundary rather than reading or regex-parsing HTML, JavaScript, or other raw
    implementation assets; and
  - no production-visible helper is added for testing.
- Commands:
  - `cargo test --offline --locked --lib`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo build --offline --locked --release --bin surgeist-agent-mcp`
  - `SURGEIST_AGENT_MCP_BINARY="$PWD/target/release/surgeist-agent-mcp" node --test tests/*.test.cjs tests/*.test.mjs`
  - `sh -c 'rg -n "include_str!\\([^)]*\\.rs|include_bytes!\\([^)]*\\.rs|plans/.*include|\\.tsv" src tests; test "$?" -eq 1'`
- Dependencies: none.
- Intended commit: `test(evidence): replace proxy assertions with product behavior`

### P05/C01/T02 Name Tests By Condition And Outcome

- Files/area: Rust test functions and test-only helpers under `src/` and `tests/`.
- Intended outcome: remove every historical `pNN_cNN_tNN_` token from Rust test
  and test-only-helper identifiers, including tokens following helper verbs, and
  rename each affected item for its condition and observable product outcome
  without changing its body or oracle.
- RED evidence: not applicable to production behavior; the before-state inventory
  of `pNN_cNN_tNN_` test/helper names is the failing naming predicate.
- Acceptance criteria:
  - no Rust identifier in a test module or integration-test tree contains a
    historical planning token, whether as a prefix or after a helper verb;
  - names describe condition and product outcome; and
  - the same tests execute before and after the mechanical rename.
- Commands:
  - `sh -c 'rg -n "[A-Za-z_][A-Za-z0-9_]*p[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*|\\bp[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*" src tests; test "$?" -eq 1'`
  - `cargo test --offline --locked --lib`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
- Dependencies: P05/C01/T01.
- Intended commit: `test(names): describe conditions and outcomes`

### P05/C01/T03 Bind Node Tests To The Current Workspace Binary

- Files/area: `checks/node-tests`, Node fixture modules and Node tests under
  `tests/`, plus README command documentation.
- Intended behavior: the Node harness requires one explicit absolute MCP binary
  path; the existing Node check performs an offline locked release build, verifies
  that exact current-workspace executable, exports the path, and then runs tests.
- RED evidence: add focused harness tests showing that a missing variable and an
  invalid/non-executable path are rejected; both fail against the implicit-path
  baseline for the expected reason.
- Acceptance criteria:
  - no fixture contains an implicit `target/release` fallback;
  - missing and invalid paths produce direct bounded diagnostics;
  - `checks/node-tests` builds before executing Node and succeeds from the current
    workspace; and
  - Node tests remain isolated and clean up their processes and temporary state.
- Commands:
  - `cargo build --offline --locked --release --bin surgeist-agent-mcp`
  - `SURGEIST_AGENT_MCP_BINARY="$PWD/target/release/surgeist-agent-mcp" node --test tests/mcp-binary-path.test.mjs`
  - `checks/node-tests`
- Dependencies: P05/C01/T01.
- Intended commit: `test(node): bind fixtures to the current binary`

### P05/C01/T04 Make Every Conformance Tier A Required Check

- Files/area: `.surgeist/checks.json`, new narrow executables
  `checks/conformance-comprehensive` and `checks/conformance-stress`, and README
  verification documentation.
- Intended behavior: holistic and publication verification expose separately
  named fast/all-target, comprehensive, and stress results using the exact
  commands, timeouts, and output limits in QR-8.2.
- RED evidence: the pre-change accepted check inventory omits the two ignored
  tiers; execute each new fixed check directly before registering it to prove the
  intended test runs rather than merely compiles.
- Acceptance criteria:
  - each new executable accepts no arguments and runs only its fixed locked
    offline command;
  - `.surgeist/checks.json` registers both exact check identities for reviewer and
    coordinator holistic/publication stages with specified bounds;
  - comprehensive and stress each execute their intended ignored test exactly;
    and
  - no general runner or check-policy schema expansion is introduced.
- Commands:
  - `checks/conformance-comprehensive`
  - `checks/conformance-stress`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C01/T01 and P05/C01/T03.
- Intended commit: `test(checks): require every conformance tier`

### P05/C01/T05 Define Windows Lifecycle Cleanup Behavior

- Files/area: platform-specific process lifecycle implementation tests and Node
  lifecycle fixtures under `tests/`.
- Intended behavior: on Windows, termination of the service fixture observes
  child shutdown and handle/resource cleanup without Unix signals or process
  groups. On non-Windows hosts the Windows path is not represented as passed.
- RED evidence: the Windows-specific test is absent at cycle base. The current
  host records only implementation/review evidence; actual RED/GREEN execution is
  deferred to the exact owning-platform command.
- Acceptance criteria:
  - the test applies a real Windows stimulus and asserts owned child termination
    and cleanup effects;
  - it does not parse source, plans, TSVs, or workflow state;
  - Unix lifecycle behavior remains covered by its real fixture; and
  - the handoff records the exact Windows command and final commit and states that
    a later failure reopens the finding.
- Commands:
  - `checks/node-tests`
  - Windows handoff: `powershell.exe -NoProfile -Command "cargo build --offline --locked --release --bin surgeist-agent-mcp; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; $env:SURGEIST_AGENT_MCP_BINARY = (Resolve-Path 'target/release/surgeist-agent-mcp.exe').Path; node --test tests/dashboard-fixture-lifecycle.test.mjs"`
- Dependencies: P05/C01/T03.
- Intended commit: `test(windows): exercise lifecycle cleanup behavior`

## 5. Completion

### 5.1 Cycle acceptance

- All five task outcomes and focused evidence are complete and task-clean.
- The forbidden-test inventory is empty under both automated search and complete
  changed-test review.
- Fast, comprehensive, stress, and Node checks execute from explicit current
  inputs and pass on the local host.
- The Windows behavior test is implemented and reviewed, provisionally handed
  off without a local-pass claim, and reopens on later Windows failure.
- No product behavior or production-visible test surface was added.

### 5.2 Final commands

- `cargo fmt --check`
- `cargo test --offline --locked --all-targets`
- `checks/conformance-comprehensive`
- `checks/conformance-stress`
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- `RUSTFLAGS='-Funsafe-code' cargo check --offline --locked --all-targets`
- `sh -c 'pattern='\''#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'\''; export pattern; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'`
- `cargo build --offline --locked --release --bin surgeist-agent-mcp`
- `checks/node-tests`
- `checks/plugin-validation`
- `git fsck --no-progress`
- `sh -c 'rg -n "[A-Za-z_][A-Za-z0-9_]*p[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*|\\bp[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*" src tests; test "$?" -eq 1'`
- `sh -c 'rg -n "include_str!\\([^)]*\\.rs|include_bytes!\\([^)]*\\.rs|plans/.*include|\\.tsv" src tests; test "$?" -eq 1'`

### 5.3 Handoff and blockers

Publish P05/C01 and hand its verified test foundation to P05/C02. The handoff
also records the provisional Windows command and final commit. Missing already-
installed offline Rust, Node, or plugin-validation tooling is a blocker; software
is not acquired. No other unresolved blocker is known.
