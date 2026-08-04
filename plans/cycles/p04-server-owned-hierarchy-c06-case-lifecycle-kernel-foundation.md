# P04 C06 Case-Lifecycle Kernel Foundation

## 1. Header

- Cycle ID: `C06`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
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
  definitions in `generated_lifecycle_model.rs`, compatibility in
  `generated_lifecycle_compatibility.rs` and its tests, runner callsites in
  `generated_lifecycle_runner.rs` and `generated_lifecycle_templates_tests.rs`,
  C05 planning proxies in `dependency_topology_coverage.rs`,
  `dependency_topology_coverage_tests.rs`, and
  `generated_lifecycle_coverage_tests.rs`, and owning crate-private transaction
  tests only where existing behavior lacks a valid home.
- Outcome: the integration target no longer includes private production modules,
  calls private SQL wrappers, or mutates the product database directly. Public
  schema discovery remains authoritative, independent digest consumers use the
  test-owned helper, and private-seeded generated finding tuples are retained as
  deterministic deferred definitions without execution or credit. The existing
  source-substring proxy for this boundary is removed without replacement.
- Disposition: remove `validate_c06_handoff_sources`, its
  `validate_current_p04_c05_planning_authority` helpers/tests, the COV-04
  planning-state execution path, and the source-substring fixture test. Preserve
  the reviewed C05 matrix bytes and frozen old digest only as historical Git and
  planning evidence; do not alter the remaining 28 C05 executor or perform the
  C07 report cutover. Remove the three open-finding runner entrypoints and their
  direct seed helper. `generated_lifecycle_model.rs` owns a typed
  `PublicSetupAvailability` on each authored capability; every prefix containing
  `request-correction-call` is `DeferredPlanningFinding` until C10 supplies a
  public setup. Compatibility and covering exclude those definitions from the
  executed set while retaining their authored identity and deterministic reason.
- RED evidence: do not manufacture product RED for deletion of the invalid
  boundary and planning proxy. Record the green public characterization first.
  For new test-owned behavior, establish a compilable helper/classification seam
  with deliberately incomplete return values, then record assertion failures for
  `known_sha256_vectors_produce_standard_digests`,
  `request_correction_without_public_finding_setup_is_deferred_without_receipt`,
  and `deferred_public_setup_cases_remain_authored_but_unexecuted` before making
  them green.
- Acceptance: no `#[path]` private production inclusion remains under
  `tests/conformance`; no integration code opens Turso or issues SQL; public
  discovery still validates tool schemas; standard empty and `abc` SHA-256
  vectors pass; generated finding cases without public setup are visibly
  ineligible and cannot appear in executed receipts or coverage. Exact-range
  review, not a replacement source scan, confirms removal of the invalid paths.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::test_digest::tests::known_sha256_vectors_produce_standard_digests' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::generated_lifecycle_compatibility_tests::request_correction_without_public_finding_setup_is_deferred_without_receipt' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::generated_lifecycle_compatibility_tests::deferred_public_setup_cases_remain_authored_but_unexecuted' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance -- --list`
- Execution proof: each exact command must report `running 1 test` in RED and
  GREEN records; the list output confirms final condition/outcome identities.
- Dependencies: none.
- Intended commit: `test(conformance): restore external consumer boundary`

### T02 Registered And Prepared Case Authority

- Files/area: new `tests/conformance/case_kernel.rs` and
  `tests/conformance/mod.rs`.
- Outcome: semantic `ScenarioId`, `CaseId`, and `CaseKey` newtypes, metadata,
  sealed expectation/driver bindings, and one validating registry create
  `RegisteredCase` values; only independent preparation creates an opaque
  `PreparedCase` and one consumed execution permit.
- RED evidence: first add the private types and method signatures needed for a
  compilable test seam with placeholder semantic results. Then record
  assertion-level failures for
  `duplicate_case_keys_are_rejected_before_registration`,
  `ordinary_case_without_one_expectation_and_program_is_rejected`,
  `exceptional_case_without_capability_justification_is_rejected`, and
  `execution_is_not_admitted_until_expectation_is_prepared`. Additional focused
  condition/outcome tests cover invalid IDs, unknown obligations, duplicate
  provider/driver bindings, expectation reuse, and late preparation.
- Acceptance: registry validation proves the key bijection and stable order;
  ordinary cases bind exactly one independent provider and declarative program;
  exceptional cases replace only that program and record one bounded capability;
  expectation values are opaque to drivers; no matrix row, label, result, or
  report can create a prepared phase or execution permit.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::duplicate_case_keys_are_rejected_before_registration' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::ordinary_case_without_one_expectation_and_program_is_rejected' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::exceptional_case_without_capability_justification_is_rejected' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::execution_is_not_admitted_until_expectation_is_prepared' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance -- --list`
- Execution proof: each named exact test reports `running 1 test` for recorded RED
  and GREEN; the list output contains no plan/cycle/task-prefixed kernel test.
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
- RED evidence: extend the compilable kernel seam with placeholder transitions,
  then record assertion-level failures for
  `execution_without_prepared_expectation_is_rejected_before_driver_call`,
  `mismatched_case_key_does_not_consume_prepared_intent`,
  `administrative_success_without_fresh_readback_does_not_advance_expectation`,
  and `divergent_result_or_readback_does_not_create_compared_case`. Additional
  focused tests cover second execution, reused observation, and late intent.
- Acceptance: expectation preparation precedes every driver call; the driver
  cannot access or advance oracle state; `admin_correct` and every other
  administrative mutation require normalized successor/no-effect readback;
  failed comparison preserves diagnostics and resource ownership without
  yielding a compared case.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::execution_without_prepared_expectation_is_rejected_before_driver_call' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::mismatched_case_key_does_not_consume_prepared_intent' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::administrative_success_without_fresh_readback_does_not_advance_expectation' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::divergent_result_or_readback_does_not_create_compared_case' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::scenario_observation::tests::p04_c03_t01_observation_without_pre_execution_prepare_fails_closed' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::scenario_observation::tests::p04_c03_t01_admin_correct_requires_exact_post_state_readback_before_commit' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance -- --list`
- Execution proof: every kernel exact test reports `running 1 test` in RED and
  GREEN; each unchanged characterization command reports `running 1 test` green.
- Dependencies: T02.
- Intended commit: `test(kernel): require comparison and public readback`

### T04 Cleanup Receipts And Coverage Admission

- Files/area: `tests/conformance/case_kernel.rs` and its focused tests in the
  same test-only module.
- Outcome: cleanup consumes compared executions, closes every registered
  resource, and alone permits one authoritative receipt; coverage audit accepts
  only unique receipts whose actual evidence satisfies registered obligations.
- RED evidence: extend the compilable kernel seam with placeholder cleanup and
  audit results, then record assertion-level failures for
  `receipt_is_unavailable_until_comparison_and_cleanup_close`,
  `retained_or_residual_fixture_cannot_mint_receipt`,
  `duplicate_forged_or_unknown_receipts_receive_no_coverage_credit`, and
  `exceptional_driver_cannot_certify_its_own_coverage`. Additional focused tests
  cover label-only credit, unexecuted obligations, and mismatched actual
  family/result/operation/readback evidence.
- Acceptance: a cleanup guard retains ownership on every failed transition;
  diagnostic retention cannot count as closure; receipts reconstruct actual
  key, trace, result, readbacks, binding, and cleanup; registry rows, reports,
  digests, labels, and counts cannot earn credit; ordinary and exceptional paths
  share the same receipt and audit lifecycle.
- Commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::receipt_is_unavailable_until_comparison_and_cleanup_close' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::retained_or_residual_fixture_cannot_mint_receipt' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::duplicate_forged_or_unknown_receipts_receive_no_coverage_credit' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::exceptional_driver_cannot_certify_its_own_coverage' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance -- --list`
- Execution proof: each exact test reports `running 1 test` for recorded RED and
  GREEN; the list output confirms final condition/outcome identities.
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
