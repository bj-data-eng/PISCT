# P04 C06 Case-Lifecycle Kernel Foundation

## 1. Header

- Cycle ID: `C06`
- Owning repository: `surgeist-agent`
- Status: `draft`
- Cycle base: `af18e963b2ad7f1773251acc8978f71eb3f25d3e`
- Reviewed specification: `plans/specs/p04-server-owned-hierarchy.md` at
  normalized SHA-256
  `0c9fbbd9ec9e5cfe382392f0af6ffb8c6c23bc83fcbc5fdd39dc513727ef8d64`,
  commit `a1f7d597d1d4d2f85329f6a6b240ab5768b47758`, Sections 13.9-16 and
  acceptance 28-30 and 33-34.
- Reviewed sequence: `plans/sequences/p04-server-owned-hierarchy.md` at
  normalized SHA-256
  `fd1ff97297f13865137791c147f10933aee0884d4f26a7dcb537b48b286db504`,
  commit `1016919184a5c2693057a801e144393b1e72e76a`, entry `C06 Case-Lifecycle
  Kernel Foundation`.
- Bounded outcome: one sealed test-only lifecycle owns case registration,
  pre-transport expectation preparation, execution admission, comparison,
  cleanup closure, authoritative receipt construction, and coverage admission;
  the shared integration target uses only external-consumer surfaces.

## 2. Boundary

C05 is complete and published at the cycle base. Its 28 product-behavior cases,
four ineligible coordination/audit rows, generated lifecycle machinery, and
remaining scenario paths are characterization inputs only. C06 builds the
generic lifecycle and corrects the boundary on which later migration depends; it
does not cut C05, generated lifecycle, checked-in scenarios, overlays, or tier
runners over to the kernel.

The current conformance module compiles private `schema.rs`, `sha256.rs`, and
`transaction_boundary.rs` through `#[path]`. It also seeds generated planning
findings by opening the product database and issuing private SQL. Those are not
external-consumer integration evidence. C06 removes those paths. Digest logic
needed for independent test artifacts becomes test-owned and is checked against
published SHA-256 vectors. Schema assertions continue through public MCP
discovery. Private transaction behavior remains in its owning crate-private unit
tests. Generated tuples whose only setup is direct finding insertion remain
authored and deterministically classified for the public structured-report
cycle, but do not execute, mint receipts, or earn coverage in C06.

The existing observation adapter already rejects observation without prepared
intent and requires explicit normalized `admin_correct` readback before oracle
advance. C06 preserves those public-behavior regressions as characterization;
the new kernel must make the same properties intrinsic rather than deriving an
expectation from actual transport output.

Private fields, consuming phase types, sealed harness traits, and narrow module
visibility encode construction order. Tests exercise semantic inputs and
observable transitions; they do not scan Rust source, count registrations, or
assert planning state. Every new or materially changed test has a
condition/outcome name. No compatibility receipt, parallel coverage authority,
reusable source scanner, or permanent enforcement script is permitted.

Non-goals are C05's 28-case cutover and new report (`C07`), generated lifecycle
cutover (`C08`), remaining registry/tier consolidation and deferred-test
inventory (`C09`), structured planning-review behavior (`C10`), production API
changes, dependency acquisition, plugin installation, root integration, and the
unrelated legacy-test rename/source-proxy retrofit.

## 3. Impacts

| Area | C06 impact |
| --- | --- |
| Public API and compatibility | none; all kernel types and boundaries remain private to `tests/conformance` |
| Dependencies and features | unchanged; no new crate, dev-dependency, feature, or external tool |
| Test artifacts | add `tests/conformance/case_kernel.rs` and a test-owned digest helper; remove private production-module inclusion and direct database seeding from the integration target |
| Generated artifacts | none; generated case definitions remain authored but are not migrated in C06 |
| Docs and examples | planning-status reconciliation only; no product documentation change |
| MSRV | remains Cargo's exact Rust 1.97 authority |
| Root follow-up | none |
| Unsafe | all owned code remains free of `unsafe` |

## 4. Tasks

### T01 External-Consumer Conformance Boundary

- Files/area: `tests/conformance/mod.rs`, `tests/conformance/contract.rs`,
  `tests/conformance/scenario_runner.rs`,
  a new test-owned digest helper under `tests/conformance/`, affected generated
  compatibility/runner tests, and owning crate-private transaction tests only
  where existing behavior lacks a valid home.
- Outcome: the integration target no longer includes private production modules,
  calls private SQL wrappers, or mutates the product database directly. Public
  schema discovery remains authoritative, independent digest consumers use the
  test-owned helper, and private-seeded generated finding tuples are retained as
  deterministic deferred definitions without execution or credit. The existing
  source-substring proxy for this boundary is removed without replacement.
- RED evidence: this is a boundary correction, not new product behavior, so do
  not manufacture a product RED. Record the green baseline for affected public
  scenarios, then add known-vector tests for the new independent digest helper
  before its implementation. Preserve the characterized public behavior while
  replacing the invalid private bridges and classifying deferred cases.
- Acceptance: no `#[path]` private production inclusion remains under
  `tests/conformance`; no integration code opens Turso or issues SQL; public
  discovery still validates tool schemas; standard empty and `abc` SHA-256
  vectors pass; generated finding cases without public setup are visibly
  ineligible and cannot appear in executed receipts or coverage.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance digest -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance generated_lifecycle -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance contract -- --nocapture`
- Dependencies: none.
- Intended commit: `test(conformance): restore external consumer boundary`

### T02 Registered And Prepared Case Authority

- Files/area: new `tests/conformance/case_kernel.rs` and
  `tests/conformance/mod.rs`.
- Outcome: semantic `ScenarioId`, `CaseId`, and `CaseKey` newtypes, metadata,
  sealed expectation/driver bindings, and one validating registry create
  `RegisteredCase` values; only independent preparation creates an opaque
  `PreparedCase` and one consumed execution permit.
- RED evidence: add focused condition/outcome tests first for invalid IDs,
  duplicate keys, unknown coverage obligations, missing/duplicate provider or
  driver bindings, an exceptional driver without capability justification,
  driver execution before expectation preparation, expectation reuse, and
  preparation attempted after transport admission; run the focused filter and
  retain the expected failures before implementation.
- Acceptance: registry validation proves the key bijection and stable order;
  ordinary cases bind exactly one independent provider and declarative program;
  exceptional cases replace only that program and record one bounded capability;
  expectation values are opaque to drivers; no matrix row, label, result, or
  report can create a prepared phase or execution permit.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance case_kernel_registration -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance case_kernel_preparation -- --nocapture`
- Dependencies: T01.
- Intended commit: `test(kernel): seal registration and preparation`

### T03 Execution Comparison And Readback Closure

- Files/area: `tests/conformance/case_kernel.rs` and focused adapter
  characterization in `tests/conformance/scenario_observation.rs` only if needed
  to express the shared prepared-intent/readback contract without source proxy.
- Outcome: consuming transitions admit one driver execution, retain the actual
  trace and raw result, obtain the expectation-selected fresh public readback,
  compare against the pre-execution expectation, and advance to `ComparedCase`
  only after exact result/readback or no-effect closure.
- RED evidence: add focused failures before implementation for missing intent,
  mismatched request/key, second execution, absent required readback, divergent
  result/readback, reused observation, post-execution intent, and administrative
  successor advancement without explicit readback.
- Acceptance: expectation preparation precedes every driver call; the driver
  cannot access or advance oracle state; `admin_correct` and every other
  administrative mutation require normalized successor/no-effect readback;
  failed comparison preserves diagnostics and resource ownership without
  yielding a compared case.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance case_kernel_execution -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance case_kernel_readback -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance observation_without_pre_execution_prepare_fails_closed -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance admin_correct_requires_exact_post_state_readback_before_commit -- --nocapture`
- Dependencies: T02.
- Intended commit: `test(kernel): require comparison and public readback`

### T04 Cleanup Receipts And Coverage Admission

- Files/area: `tests/conformance/case_kernel.rs` and its focused tests in the
  same test-only module.
- Outcome: cleanup consumes compared executions, closes every registered
  resource, and alone permits one authoritative receipt; coverage audit accepts
  only unique receipts whose actual evidence satisfies registered obligations.
- RED evidence: add focused failures before implementation for skipped compare,
  skipped cleanup, retained diagnostics, nonzero residue, forged/duplicate/
  unknown receipts, label-only credit, unexecuted obligations, mismatched actual
  family/result/operations/readbacks, and exceptional-driver self-certification.
- Acceptance: a cleanup guard retains ownership on every failed transition;
  diagnostic retention cannot count as closure; receipts reconstruct actual
  key, trace, result, readbacks, binding, and cleanup; registry rows, reports,
  digests, labels, and counts cannot earn credit; ordinary and exceptional paths
  share the same receipt and audit lifecycle.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance case_kernel_cleanup -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance case_kernel_coverage -- --nocapture`
- Dependencies: T03.
- Intended commit: `test(kernel): admit only cleanup closed receipts`

## 5. Completion

C06 is complete when T01-T04 are task-clean; the shared integration target uses
only external-consumer surfaces; the sealed kernel rejects every preparation,
execution, readback, comparison, cleanup, receipt, and credit bypass named above;
all C06-created or materially changed tests comply with Section 13.10; and C05,
generated, scenario, and tier cutover remain exclusively assigned to C07-C09.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
```

After task reviews, final checks, and holistic review are clean, publish and
remotely read back the C06 candidate on authority `main`. Handoff freezes the
kernel phase types, sealed provider/driver contracts, public integration
boundary, error diagnostics, receipt schema, and coverage-admission behavior for
C07. A genuine blocker is limited to a requirement conflict, unowned state,
forbidden `unsafe`, unavailable required existing tooling, or publication
failure under the canonical workflow; routine implementation choices do not
widen C06.
