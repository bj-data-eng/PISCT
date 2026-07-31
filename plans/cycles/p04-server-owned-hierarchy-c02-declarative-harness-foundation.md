# P04 C02 Declarative Harness Foundation

## 1. Header

- Cycle ID: `C02`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `624f4a8f8bd89914a84dea5c63b78d411b3ac0e1`
- Reviewed specification:
  `plans/specs/p04-server-owned-hierarchy.md`
- Specification revision:
  `8f8a328650435298ee41d0e3c3a327e5cac918e30dd849696b171465e2febd74`
- Specification commit:
  `fe035b8af5ec9db0a41e85bbf4c69771c1b114ca`
- Applicable specification sections: 7, 12-13.7, 15-16, and acceptance 26.
- Reviewed sequence:
  `plans/sequences/p04-server-owned-hierarchy.md`
- Sequence revision:
  `7b5318f4a14d010d6b8a693d2cbaa9bd6066e18a4dfd58788d9fca04520bd0e5`
- Sequence commit:
  `f0c7c3c8d6de74e7f3fe420dbd215c78828beb90`
- Sequence entry: `C02 Declarative Harness Foundation`
- Bounded outcome: drive the production stdio boundary through one closed,
  deterministic schema-v1 scenario language whose independent catalogs make
  every admitted public operation and private mutation variant mechanically
  classifiable.

## 2. Boundary

C01 is published at the exact cycle base and fixes the 23-tool, one-resource,
wire-schema, annotation, help, stable-error, state, and runtime contracts that
C02 consumes. The current Rust harness already owns a raw stdio client, isolated
Turso and Git fixtures, lifecycle helpers, bounded process handling, and
imperative fast/comprehensive/stress cases. It has no checked-in scenario JSON,
strict scenario parser, generic capture/reference/assertion engine, independent
coverage registry, operation catalog, mutation procedure wrapper, or
interruption catalog. Write transactions are still opened directly across
`store.rs`, `lifecycle.rs`, `git_store.rs`, `git_operation.rs`, and
`git_publication.rs`.

The scenario model, catalogs, oracle-free expected results, and fixture controls
are test-owned. They consume raw production wire data but do not import
production tool inventory, lifecycle reducers, expected transitions, or
database state. Production changes in this cycle are limited to private finite
decision classification and private transaction/interruption structure required
to make those boundaries exhaustive. No test hook appears in the public Rust or
MCP surface.

All implementation and fixes use a fresh `surgeist-worker`; every completed
task range receives an immediate fresh `surgeist-task-reviewer` before the next
dependent task starts. The coordinator writes no implementation code. Work
stays in this repository, preserves unrelated state and the protected pre-cycle
stash, uses only already-present offline tooling, and introduces no `unsafe`.

This cycle does not:

- implement C03's lifecycle oracle, generated or pairwise semantic matrix, or
  complete document, Git, verification, administration, and publication matrix;
- claim C04 exact-retry, restart, interruption, lost-response, replay-failure,
  leader-loss, topology, process-contention, or multi-writer outcomes;
- perform C05 performance budgets, compact-output closure, final dashboard or
  agent usability, planning reconciliation, sprawl review, or version closure;
- remove overlapping imperative or Node evidence before strict-scenario parity
  is proven;
- install a dependency, plugin, service, or other external software;
- add compatibility behavior, cloud support, authentication, CI, hooks, root
  integration, sibling work, or an additional production operation; or
- modify the immutable legacy P03/P04 planning trees.

## 3. Impacts

| Area | C02 classification |
| --- | --- |
| Public API | unchanged; the C01 23-tool and one-resource MCP contract is consumed as raw wire data |
| Private production model | additive private decision IDs, mutation procedures, interruption points, and transaction wrapper; no production-visible test control |
| Dependencies and features | unchanged; existing `serde`, `serde_json`, Git, Turso, and standard library only |
| Persistence | schema v5 and event semantics unchanged; transaction entry is centralized without changing atomic boundaries |
| Test artifacts | new strict JSON cases, fixture packets, independent catalogs, registry, reports, and runner modules under `tests/conformance/` |
| Docs and commands | conformance documentation and tier wiring updated only for the accepted foundation |
| MSRV | unchanged at Rust 1.97 |
| Root follow-up | none |
| Safety | every owned Rust target remains free of `unsafe`; no lint suppression weakens the configured gates |

## 4. Tasks

### T01 Freeze The Raw Production Contract

- Files/area: `tests/conformance/{client.rs,contract.rs,error.rs,fixture.rs,
  process.rs,protocol.rs,scenarios.rs}`, `tests/mcp_conformance.rs`, and focused
  contract fixtures.
- Outcome: give the declarative runner one independent raw-JSON contract
  baseline for initialization, concurrent request correlation, tools,
  resources, shutdown, transport bounds, all inlined request/result schemas,
  annotations, compact/JSON help, stable error shape, and process cleanup.
- RED evidence: add `p04_c02_t01_` tests that intentionally expose an
  undeclared tool/resource, unresolved or open schema shape, annotation drift,
  help/descriptor mismatch, malformed or non-JSON stdout, unknown call,
  oversized/malformed input, or leaked fixture; record the expected failure
  before closing the independent contract model.
- Acceptance: discovery is compared to test-owned data rather than production
  constants; every finalized tool has complete schema, annotation, help, and
  compact/JSON format evidence; protocol, tool, process-exit, and timeout
  failures stay distinct and bounded; no server/database internals are read.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c02_t01_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: reviewed C02 plan.
- Intended commit: `test(conformance): freeze production mcp contract`.

### T02 Admit Only Strict Scenario Documents

- Files/area: new bounded scenario model, loader, and validation modules under
  `tests/conformance/`; checked-in schema-v1 parser cases and repository-owned
  fixture packet declarations beneath `tests/conformance/`.
- Outcome: deserialize the exact Section 13.1 root, database, repository,
  client, step, file-change, expected-result, state-effect, coverage, and tier
  enums with denied unknown fields, hard bounds, normalized IDs/paths, sorted
  discovery, and complete preflight validation before any Git or server process
  starts.
- RED evidence: add `p04_c02_t02_` parser/meta-tests for every declared static
  rejection family: wrong schema, unknown fields/variants, invalid or duplicate
  IDs, empty coverage, invalid fixture paths, undeclared references, malformed
  pointers, unsupported platform, unmatched/nested parallel controls, missing
  expected class/effect, and exceeded bounds. Prove with fixture metrics that
  each rejection starts zero processes.
- Acceptance: one-MiB, 32-repository, 64-client, 1,024-step, and 4,096
  capture/assertion limits are checked; scenario data cannot choose executable,
  database path, network address, environment, command, shell, SQL, HTTP,
  arbitrary filesystem path/content outside declared writes, or sleep; generated
  cases can use the same in-memory validated model later without a second
  language.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c02_t02_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T01.
- Intended commit: `test(conformance): validate closed scenario documents`.

### T03 Execute Typed Scenarios Deterministically

- Files/area: new runner, capture/reference, assertion, normalization, and
  report modules under `tests/conformance/`; existing client, fixture, process,
  lifecycle-helper, metrics, and protocol modules only where consumed by the
  generic runner; representative checked-in scenarios.
- Outcome: execute every closed step variant through harness-owned controls,
  substitute only whole-value prior captures, apply every Section 13.2
  assertion, normalize only cataloged volatile classes, and emit deterministic
  bounded diagnostics with an exact single-scenario rerun command.
- RED evidence: add `p04_c02_t03_` tests for every control, capture source,
  assertion, normalization class, forward/incomplete-parallel reference,
  path-escape attempt, expected-result class, state effect, deliberately failing
  assertion, and cleanup path before implementing the executor.
- Acceptance: MCP calls cross production stdio with canonical raw Codex metadata;
  Git changes use runner-owned argument arrays and declared paths; restart,
  leader, parallel, barrier, and readback controls wait on observable bounded
  states; diagnostics contain the required scenario/source/step/client/repo/
  request/expected/observed/oracle-state/stderr/protocol/seed/rerun fields; all
  outputs and cleanup are deterministic.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c02_t03_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T02.
- Intended commit: `test(conformance): execute typed mcp scenarios`.

### T04 Link Coverage And Public Operations

- Files/area: new coverage-registry and operation-catalog modules, checked-in
  catalog data, strict fast scenario corpus, and catalog meta-tests under
  `tests/conformance/`; `tests/mcp_conformance.rs`.
- Outcome: define the independent `CoverageKey` registry and one finite catalog
  row per current public operation variant, then link every row
  bidirectionally to strict scenarios and discovered production schemas.
- RED evidence: add `p04_c02_t04_` drift/meta-tests for tool/resource asymmetry,
  unknown or uncovered keys, stable errors/invariants/edges without scenarios,
  unlinked scenarios, missing success/rejection/help/schema/annotation/format
  evidence, unknown schema discriminator, bad platform/tier membership, and
  dangling scenario IDs.
- Acceptance: every one of the 23 tools has applicable fast success, rejection,
  help, annotation, input/output schema, and compact/JSON evidence; the one
  resource has discovery/read/rejection evidence; every stable error and C02
  critical invariant has a key; catalog order and reports are stable; no
  production inventory or expected transition reducer is imported.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c02_t04_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T03.
- Intended commit: `test(conformance): link public operation coverage`.

### T05 Classify Every Stateful Boundary

- Files/area: private state-selection boundaries in
  `src/coordination/{command_boundary.rs,lifecycle.rs,role.rs,mcp.rs,
  git_operation.rs,git_publication.rs,verification.rs}` and their owning unit
  tests; operation-catalog consistency tests under `tests/conformance/`.
- Outcome: make each state-dependent MCP boundary select one finite private
  decision before mutation and exhaustively map every decision variant to a
  frozen operation-catalog ID under `#[cfg(test)]`, without changing wire or
  lifecycle behavior.
- RED evidence: add `p04_c02_t05_` source/unit and catalog tests that fail for
  the current unclassified branches and for a test-only unclassified decision
  variant; establish characterization assertions for every observable result
  the structural refactor could affect.
- Acceptance: no wildcard or prose-derived mapping hides a state branch; every
  tagged request discriminator and finite private decision maps to exactly one
  existing catalog row with linked success and rejection scenarios; adding a
  decision variant fails compilation or deterministic catalog validation; no
  catalog ID enters a production response or public Rust API.
- Commands:
  `cargo test --offline --locked --all-targets p04_c02_t05_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance p04_c02_t05_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T04.
- Intended commit: `refactor(mcp): classify stateful operation decisions`.

### T06 Centralize Write Transactions

- Files/area: new private transaction-boundary module plus
  `src/coordination/{store.rs,lifecycle.rs,git_store.rs,git_operation.rs,
  git_publication.rs,mod.rs}` and focused owning tests. Read-only deferred
  transactions remain explicitly classified and outside mutation procedures.
- Outcome: route every store-owned write transaction through one private wrapper
  requiring a closed `MutationProcedure`, preserving each existing atomic
  boundary, error mapping, receipt behavior, and replay result.
- RED evidence: add `p04_c02_t06_` characterization and source-contract tests
  that first identify every direct immediate/write transaction opening, reject
  any opening outside the wrapper, and expose any missing procedure
  classification without changing production behavior.
- Acceptance: the wrapper is the sole write-transaction constructor; every
  caller supplies one semantic procedure; no public operation is combined or
  split into a different atomic unit; deferred read transactions are not
  mislabeled as writes; all prior state, rollback, replay, and concurrency tests
  remain green.
- Commands:
  `cargo test --offline --locked --all-targets p04_c02_t06_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T05.
- Intended commit: `refactor(store): centralize mutation transactions`.

### T07 Exhaust The Private Interruption Catalog

- Files/area: private transaction wrapper and owning coordination modules;
  new test-only interruption catalog, failpoint controls, catalog data, and
  focused tests. No scenario field, environment variable, MCP tool, or public
  crate hook can activate a failpoint.
- Outcome: define finite `InterruptionPoint` and private normalized mutation
  classifications, then exhaustively bind every procedure/point row to an
  expected rollback-or-commit predicate, focused test ID, and replay-equivalence
  predicate.
- RED evidence: add `p04_c02_t07_` tests that fail for any unclassified
  procedure, point, normalized command/lifecycle/planning/Git/publication
  variant, missing focused test, or omitted rollback/commit, replay, or cleanup
  predicate; first demonstrate pre-commit and committed-but-unacknowledged
  failures through test-only activation and require every mutating procedure's
  focused evidence to cover those interruption boundaries plus replay and
  cleanup.
- Acceptance: adding a mutation or failpoint variant cannot compile or pass
  meta-tests until classified; every existing row has the Section 13.6
  in-process focused evidence, with exhaustive per-procedure coverage at
  pre-commit, committed-but-unacknowledged, replay, and cleanup boundaries;
  activation is impossible in production builds; C04 retains
  production-process restart, crash, lost-response, replay-failure, and
  contention coverage.
- Commands:
  `cargo test --offline --locked --all-targets p04_c02_t07_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T06.
- Intended commit: `test(store): classify mutation interruption points`.

### T08 Bind Tiers And Freeze The Foundation

- Files/area: `tests/mcp_conformance.rs`, `tests/conformance/`, retained
  overlapping harness code, `docs/conformance.md`, `README.md`, and only
  directly affected checked guidance.
- Outcome: make sorted strict scenarios and all catalog/meta-tests the
  authoritative fast foundation, bind comprehensive and stress membership to
  the same validated model, retain imperative/Node cases without duplicate
  authority until parity, and document exact reproduction and cleanup behavior.
- RED and characterization evidence: add `p04_c02_t08_` tests for an omitted or
  duplicate scenario, expensive-only mandatory row, unsorted discovery/report,
  catalog bypass by a named runner, and stale command/documentation text before
  replacing tier wiring. Retain invalid-minimum-tier rejection as strict-parser
  characterization when that behavior is already present at the task base; do
  not claim pre-existing rejection as new RED evidence.
- Acceptance: default all-targets runs every fast scenario; comprehensive adds
  fast plus comprehensive; stress first runs catalog consistency and then only
  stress membership; each runner can select one scenario by stable ID and prints
  its exact filter; all public operations remain fast-covered; frozen catalog,
  coverage, scenario, and lifecycle-state IDs are documented for the C03
  handoff; no overlapping evidence is removed without demonstrated parity.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c02_t08_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture`;
  `cargo build --offline --locked --release --bin surgeist-agent-mcp`;
  `node --test tests/*.test.cjs tests/*.test.mjs`;
  `checks/plugin-validation`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T07.
- Intended commit: `test(conformance): bind deterministic scenario tiers`.

## 5. Completion

C02 is accepted only when T01-T08 are task-clean in order, the plan status is
`complete`, strict parser and catalog drift fixtures prove the required RED
families, and the C02 sequence exit is met without claiming C03-C05 outcomes.

The coordinator runs this exact final command set from the repository root:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
node --test tests/*.test.cjs tests/*.test.mjs
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
checks/plugin-validation
git diff --check
git fsck --full
```

Build and scan the complete owned-Rust manifest:

```sh
owned_rust="$(git ls-files '*.rs'; git ls-files --others --exclude-standard '*.rs')"
test -n "$owned_rust"
! printf '%s\n' "$owned_rust" | xargs rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'
```

Record the owned-file manifest, scan result, and classification of every textual
match. Comments or policy declarations are not executable unsafe; any executable
match blocks completion.

After those commands pass, execute the installed standalone skill's canonical
holistic-review, landing, publication, remote-readback, cleanup, and blocker
contracts for the exact C02 cycle range. The handoff freezes the catalog IDs,
coverage keys, strict scenario IDs, and test-owned lifecycle-state vocabulary
consumed by C03. No C03 cycle plan is written before that handoff completes.
