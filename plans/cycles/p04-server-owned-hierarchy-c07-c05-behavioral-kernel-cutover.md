# P04 C07 C05 Behavioral Kernel Cutover

## 1. Header

- Cycle ID: `C07`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `c45ad7144de032b874af23427143c4500094631d`
- Reviewed specification: `plans/specs/p04-server-owned-hierarchy.md` at
  normalized SHA-256
  `0c9fbbd9ec9e5cfe382392f0af6ffb8c6c23bc83fcbc5fdd39dc513727ef8d64`,
  commit `a1f7d597d1d4d2f85329f6a6b240ab5768b47758`, Sections 13.9-16 and
  acceptance 29-31, 33, and 35.
- Reviewed sequence: `plans/sequences/p04-server-owned-hierarchy.md` at
  normalized SHA-256
  `108ffb3d3ab152d761824f36b1bb418c2996d3cc55d61a47f5376894573129f3`,
  commit `ee2943e994e5275a8a52ebdf9a753c293aa727b7`, entry `C07 C05
  Behavioral Kernel Cutover`.
- Bounded outcome: the 28 C05 product cases execute through the sealed kernel,
  produce equivalent cleanup-closed receipts and one stable 28-case report,
  while `COV-01..04` and the duplicate C05 execution, receipt, coverage, and
  semantic-routing authorities are retired.

## 2. Boundary

C06 is clean, published, and remotely verified at the cycle base. Its private
case lifecycle, consuming phase order, sealed provider/driver boundaries,
receipt schema, coverage admission, and external-consumer boundary are fixed
inputs. C07 may add a read-only view over minted receipt evidence needed by a
suite report, but it may not add a receipt constructor, alternate lifecycle,
driver-owned comparison or credit, or change the kernel's phase vocabulary.

The immutable C05 TSV remains byte-for-byte historical characterization only.
No compiled test includes, parses, hashes, or derives a case, program,
expectation, registry entry, report row, tier result, or coverage claim from any
file under `plans/`. One test-owned typed product catalog under
`tests/conformance/` carries exactly the 28 active semantic definitions
(`TOP-01..10`, `NEG-01..14`, `RPL-01..03`, and `RES-03`) and contains no `COV`
entry. It is the sole join point for each case's independently owned expectation
and program/driver binding; no case-ID mirror, per-case semantic enum, or runner
inventory is introduced.

Twenty-seven cases are ordinary declarative programs. `RES-03` alone uses an
exceptional driver with capability `PrivateInterruption` because its cataloged
before-commit failure artifact is outside the closed declarative language. That
driver returns actual interruption and public-readback evidence only; it cannot
compare, clean up, mint a receipt, render the report, or award coverage.

Every C05 driver normalizes its actual public result into `RawDriverResult` as
one compact JSON object with exact key order `operations`, `target`, `class`.
`operations` is the actual ordered array of public tool-name strings; `target`
is the normalized public target string; `class` is an object whose first key is
`kind` with exact value `success`, `coordination_rejected`,
`stale_generation`, or `retryable_backend_failure`. Only stale generation adds
numeric keys `expected` then `observed`. No expected value or matrix label
enters this encoding; it comes from the captured transport result and is
compared with the independently prepared expectation before receipt minting.

The legacy C05 runner and report may execute only as fresh characterization
during equivalence work. Their receipts never enter `CoverageAudit`, never mix
with kernel receipts, and are removed after field-for-field equivalence is
green. The old report digest remains immutable historical text; the new report
has its own version and digest.

Every C07-created or materially changed test follows the current testing
guidance: one condition and observable outcome, an independent authority,
behavior through the real owning boundary, and no source spelling, plan state,
registration count, or test count as a proxy. Touched `p04_c05_t*` names,
planning-state tests, and source-substring assertions are removed or renamed to
their behavioral condition/outcome; no replacement scanner is permitted.

Shared task gate, in addition to each task's focused commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
git diff --check
```

Non-goals are C08 generated-lifecycle migration; C09 checked-in scenario,
remaining overlay, tier, and registry consolidation; C10 structured planning
review; the repository-wide legacy-test retrofit; production API or behavior;
dependency, feature, or schema changes; root integration; and any reusable
scanner, generator, CI rule, or external acquisition.

## 3. Impacts

| Area | C07 impact |
| --- | --- |
| Public API and compatibility | internal-only test-harness cutover; no library, binary, MCP, schema, or annotation change |
| Dependencies and features | unchanged; no lockfile, feature, dev-dependency, or external tool |
| Test artifacts | add one test-owned 28-case product catalog and C05 kernel adapter/report surface; retire the plan-backed parser plus legacy receipt, coverage, semantic-routing, and executable `COV` authority after equivalence |
| Generated artifacts | none; historical TSV and old digest remain unmodified, unconsumed planning evidence |
| Docs and examples | update the C05 comprehensive rerun/result text to the kernel-backed 28-case report; no public product example change |
| MSRV | remains Cargo's exact Rust 1.97 authority |
| Root follow-up | none |
| Unsafe | all owned code remains free of `unsafe` |

## 4. Tasks

### T01 Minted Receipt Evidence View

- Files/area: `tests/conformance/case_kernel.rs` and its private tests.
- Outcome: add one immutable, borrow-only receipt view exposing the already
  frozen case key, family, actual operation trace/result, normalized pre/post
  public evidence, required-readback binding, ordinary/exceptional binding, and
  cleanup closure. Only `AuthoritativeCaseReceipt` creates the view; it neither
  reconstructs a receipt nor bypasses `CoverageAudit`.
- RED evidence: first add the view signature with incomplete semantic fields,
  then record assertion failures for
  `minted_receipt_view_retains_actual_execution_and_cleanup_evidence` and
  `pre_cleanup_or_forged_values_cannot_create_receipt_view`.
- Acceptance: a view exists only after compare and zero-residue cleanup; every
  field is borrowed from receipt evidence; diagnostic labels, claims, and raw
  driver results cannot create it; all C06 non-skippability tests remain green.
- Focused commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::minted_receipt_view_retains_actual_execution_and_cleanup_evidence' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::case_kernel::tests::pre_cleanup_or_forged_values_cannot_create_receipt_view' -- --exact --nocapture`
- Dependencies: clean published C06.
- Intended commit: `test(kernel): expose minted receipt evidence view`

### T02 Register The 28 Product Cases

- Files/area: new `tests/conformance/dependency_topology_kernel.rs`, its focused
  test module, `tests/conformance/mod.rs`, one test-owned typed 28-case product
  catalog under `tests/conformance/`, and every compiled C05 program, runner,
  kernel, focused-test, scenario, and fresh legacy-characterization consumer.
- Outcome: build one `CaseRegistry` for scenario
  `replanning-dependency-topology`; bind 28 unique test-owned definitions and
  independent providers, 27 ordinary programs, and one justified `RES-03`
  exceptional driver. Metadata and obligations are derived once from each
  registration. Before T03 begins, replace every compiled include, parse, hash,
  or semantic derivation from the historical TSV with the test-owned catalog;
  the four coordination rows remain historical and inert.
- RED/characterization evidence: at the cycle base, add the three
  condition/outcome tests below and record their intended failures before the
  C05 product catalog and bindings exist. The later movement of already-green
  product definitions from a planning artifact to the test-owned catalog is a
  behavior-preserving authority correction and receives existing focused
  behavior characterization rather than a manufactured second RED.
- Acceptance: stable registry order is TOP, NEG, RPL, RES; all 28 product keys
  have exactly one independent provider and driver; ordinary programs are not
  enumerated in a second match; `RES-03` records the exact exceptional
  capability and justification; `COV-01..04` cannot register or become a claim.
  Kernel execution and fresh legacy characterization consume separate typed
  views of the same test-owned product catalog; no active test reads a planning
  artifact, and expected values remain unavailable to every driver.
- Focused commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::duplicate_or_missing_product_binding_is_rejected_before_transport' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::res03_requires_private_interruption_without_driver_owned_evidence' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::ordinary_driver_divergence_cannot_change_prepared_product_expectation' -- --exact --nocapture`
- Dependencies: T01.
- Intended commit: `test(conformance): register C05 product cases`

### T03 Execute Valid Topology Through The Kernel

- Files/area: C05 kernel adapter, `dependency_topology_runner.rs`, topology
  expectation/program helpers, and behavior tests for `TOP-01..10`.
- Outcome: lower the existing public stdio topology programs to raw driver
  evidence and execute all ten cases through preparation, transport, explicit
  public readback, comparison, cleanup, receipt minting, and coverage admission.
- RED evidence: record failures for
  `ten_topology_cases_close_through_kernel_with_zero_residue`,
  `topology_transport_before_preparation_produces_no_receipt`, and
  `topology_result_or_readback_divergence_blocks_kernel_credit` before cutover.
- Acceptance: ten unique kernel receipts preserve exact public requests,
  successful results, dependency/readiness transitions, normalized readbacks,
  operation traces, and zero residue; old receipts remain characterization only;
  neither labels nor runner membership can earn credit.
- Focused commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::ten_topology_cases_close_through_kernel_with_zero_residue' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::topology_transport_before_preparation_produces_no_receipt' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::topology_result_or_readback_divergence_blocks_kernel_credit' -- --exact --nocapture`
- Dependencies: T02.
- Intended commit: `test(conformance): execute topology through kernel`

### T04 Execute Invalid Graph Cases Through The Kernel

- Files/area: C05 kernel adapter, dependency runner/normalization helpers, and
  behavior tests for `NEG-01..14`.
- Outcome: execute all fourteen invalid-graph/set-semantics cases as ordinary
  prepared programs; accepted set operations retain their exact effect, while
  every rejection/stale outcome requires the matching public no-effect readback
  before comparison and receipt minting.
- RED evidence: record failures for
  `fourteen_invalid_graph_cases_close_with_exact_result_and_readback`,
  `rejected_dependency_edit_without_no_effect_readback_produces_no_receipt`,
  and `partial_batch_effect_cannot_earn_kernel_credit`.
- Acceptance: fourteen unique kernel receipts preserve result/error envelopes,
  graph/document atomicity, lifecycle and allocation state, readback owner, and
  cleanup; mutations of result, edge, generation, cursor, or post-state reject;
  public production behavior remains unchanged.
- Focused commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::fourteen_invalid_graph_cases_close_with_exact_result_and_readback' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::rejected_dependency_edit_without_no_effect_readback_produces_no_receipt' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::partial_batch_effect_cannot_earn_kernel_credit' -- --exact --nocapture`
- Dependencies: T03.
- Intended commit: `test(conformance): close graph rejections through kernel`

### T05 Execute Replanning And Interruption Cases

- Files/area: C05 kernel adapter, replanning runner/expectation helpers, the
  `RES-03` private interruption driver, and focused behavior tests.
- Outcome: execute `RPL-01..03` as ordinary cases and `RES-03` through the one
  exceptional driver, while the shared kernel alone prepares intent, compares
  the fresh readback, proves cleanup, mints receipts, and admits coverage.
- RED evidence: record failures for
  `replanning_cases_require_prepared_successor_readback_before_receipt`,
  `private_interruption_driver_cannot_mint_or_credit_res03`, and
  `res03_rollback_and_retry_close_with_zero_live_processes`.
- Acceptance: four unique receipts preserve candidate proposal/freeze/nesting,
  the retryable before-commit interruption class, exact unchanged public and
  durable state, one clean retry, and zero live process/reaper/fixture residue;
  administrative mutation cannot advance expectation without readback.
- Focused commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::replanning_cases_require_prepared_successor_readback_before_receipt' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::private_interruption_driver_cannot_mint_or_credit_res03' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::res03_rollback_and_retry_close_with_zero_live_processes' -- --exact --nocapture`
- Dependencies: T04.
- Intended commit: `test(conformance): close replanning and interruption through kernel`

### T06 Prove Equivalence And Render The 28-Case Report

- Files/area: C05 kernel adapter/report, a fresh legacy-characterization bridge,
  focused equivalence/report tests, and `test_digest.rs` only as the independent
  SHA-256 utility.
- Outcome: compare fresh legacy characterization and independent kernel runs for
  all 28 product cases, then render a successor report only from admitted kernel
  receipts. The byte grammar is UTF-8/LF: exact header
  `c05_kernel_report=v1\n`, followed by 28 JSON-lines and no other bytes. Rows
  are ordered `TOP-01..10`, `NEG-01..14`, `RPL-01..03`, `RES-03`; each ends
  `\n` and is one compact JSON object with keys emitted in this exact order:
  `case_key`, `family`, `result_class`, `operations`, `pre_readback`,
  `post_readback`, `required_readback`, `interruption`, `binding`, `cleanup`.
  Strings use `serde_json` compact escaping; arrays preserve receipt trace
  order; no map is serialized. `case_key` is
  `replanning-dependency-topology/<case-id>`; `pre_readback` and
  `post_readback` are the exact normalized receipt strings;
  `family` is the receipt literal `topology`, `invalid-topology`, `replanning`,
  or `resumption`; `result_class` is the verbatim actual `class.kind` from the
  receipt's normalized `RawDriverResult`; `operations` is the receipt trace as
  an ordered JSON string array; `required_readback` is the exact receipt
  `PublicReadbackRequest` string;
  `interruption` is `null` except for `RES-03`, whose object keys are exactly
  `classification` then `point`; `binding` is `declarative` or
  `private-interruption`; and `cleanup` has exact keys `closed_resources`,
  `residual_resources`, `retained_diagnostic_fixture`, with resource arrays
  sorted lexically.
- RED evidence: record failures for
  `kernel_receipts_match_fresh_legacy_characterization_for_28_product_cases`,
  `equal_kernel_receipts_render_byte_identical_28_case_report`, and
  `mutated_actual_evidence_changes_or_rejects_kernel_report` before the complete
  projection and independent comparison exist.
- Acceptance: equivalence covers request, raw result, normalized pre/post
  readback, required-readback binding, interruption, and cleanup for every case;
  the report has exactly 28 unique receipt-backed rows and no `COV` row; equal
  evidence is byte-stable under input reorder; the new digest is frozen only
  after semantic row validation and is never used as the behavioral oracle.
  The digest is SHA-256 over the complete report bytes, spelled `sha256:` plus
  64 lowercase hexadecimal digits, and frozen at exact artifact
  `dependency_topology_kernel.rs::P04_C07_C05_KERNEL_REPORT_SHA256`. The worker
  freezes that constant only after independent semantic row validation; task
  review verifies its exact value and report grammar for the C08 handoff without
  editing either.
- Focused commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::kernel_receipts_match_fresh_legacy_characterization_for_28_product_cases' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::equal_kernel_receipts_render_byte_identical_28_case_report' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::mutated_actual_evidence_changes_or_rejects_kernel_report' -- --exact --nocapture`
- Dependencies: T05.
- Intended commit: `test(conformance): render C05 kernel report`

### T07 Retire Duplicate C05 Authorities

- Files/area: `dependency_replanning_observation.rs`,
  `dependency_replanning_receipt.rs`, `dependency_topology_coverage.rs`, their
  tests/callers, `dependency_replanning_matrix.rs`, every compiled include or
  parser for the historical TSV, the per-case `CaseSemantic` and runner
  inventories, and touched C05 program/runner tests.
- Outcome: remove the legacy receipt constructor, committed-observation state,
  operational/meta coverage authority, `COV-01..04` executable machinery,
  per-case semantic routing, planning/index closeout tests, and source-shape
  proxies. After T06 equivalence, delete the now-unused plan-backed matrix parser,
  its historical digest assertions, and obsolete matrix-only types. Retain only
  domain normalization and raw execution helpers consumed by kernel
  providers/drivers.
- RED evidence: use the green T06 equivalence/report as replacement evidence;
  deletion itself does not manufacture product RED. Add behavioral regressions
  `coordination_rows_cannot_register_mint_report_or_earn_credit` and
  `legacy_and_kernel_receipts_cannot_be_combined` before removing the obsolete
  paths, and prove they fail on the still-active duplicate authorities.
- Acceptance: only kernel phases can mint C05 evidence or award credit; no
  `AuthoritativeTestReceipt`, `PreparedObservationClosure`, `C05CoverageReport`,
  `Cov*Proof`, 32-case semantic enum, independent runner ID set, or executable
  coordination row remains; no runtime consumer is rewired in T07 because T02
  already severed every plan input; every materially touched retained test has a
  condition/outcome name and behavioral or declared-artifact authority; exact
  range inspection and a coordinator gate, not a permanent source-scanning test,
  confirm that compiled tests no longer consume the historical TSV.
- Focused commands:
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::coordination_rows_cannot_register_mint_report_or_earn_credit' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance 'conformance::dependency_topology_kernel_tests::legacy_and_kernel_receipts_cannot_be_combined' -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance -- --list`
- Dependencies: T06.
- Intended commit: `test(conformance): retire duplicate C05 authorities`

### T08 Cut Over The Comprehensive Overlay

- Files/area: `tests/conformance/scenarios.rs`, scenario-tier consumers only for
  the existing comprehensive selector, C05 kernel report callers, the final
  test-owned product-catalog consumers, `README.md`, `docs/conformance.md`, and
  focused integration tests.
- Outcome: keep the stable selector `replanning-dependency-topology` and its
  comprehensive tier, but execute only the 28 kernel registrations and print the
  new report/digest. Historical 32-row bytes/digest remain documented as inert
  C05 evidence, are never read by compiled tests, and cannot satisfy current
  coverage.
- RED evidence: record failures for
  `comprehensive_selector_executes_28_kernel_receipts_and_prints_successor_report`
  and `unregistered_coordination_claim_cannot_change_tier_or_report` before
  dispatch cutover. Documentation is checked by the selected comprehensive
  command and `git diff --check`, not an artificial byte assertion.
- Acceptance: the exact selector produces 28 compared cleanup-closed receipts,
  one stable successor report, zero `COV` rows, and zero residue; mandatory fast
  evidence remains independent; no parallel C05 dispatch/credit authority or
  stale 32-row current-result claim remains; no selected path reads a plan file;
  C08 inputs are the published kernel registry and receipt/report vocabulary.
- Focused commands:
  - `SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
- Dependencies: T07.
- Intended commit: `test(conformance): cut C05 overlay to kernel`

## 5. Completion

C07 is complete when all 28 C05 product cases execute through the kernel with
independent pre-transport expectations, explicit result/readback comparison,
zero-residue cleanup, authoritative receipts, and receipt-only coverage; the
fresh legacy equivalence gate and stable 28-case report are green; `COV-01..04`
produce no executable case, receipt, row, or credit; and all duplicate C05
construction, routing, inventory, coverage, and planning-state authorities are
absent; and no compiled test consumes the historical TSV or another planning
artifact as case or expectation authority. C08 generated migration remains
untouched.

Final commands:

```sh
cargo fmt --check
SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
! rg -n 'p04-server-owned-hierarchy-c05-topology-replanning-matrix\.tsv' src tests
manifest_path=/tmp/surgeist-agent-p04-c07-owned-rust.txt
git ls-files '*.rs' > "$manifest_path"
git ls-files --others --exclude-standard -- '*.rs' | rg -v '^tmp/' >> "$manifest_path" || true
LC_ALL=C sort -u -o "$manifest_path" "$manifest_path"
test -s "$manifest_path"
! xargs rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{' < "$manifest_path"
git diff --check c45ad7144de032b874af23427143c4500094631d..HEAD
git log --oneline c45ad7144de032b874af23427143c4500094631d..HEAD
git diff --stat c45ad7144de032b874af23427143c4500094631d..HEAD
test -z "$(git status --porcelain=v1 --untracked-files=no)"
git status --short --branch
```

Each tier command must report `running 1 test` and pass; the selected C05 command
must additionally report 28 kernel receipts and no `COV` row. The manifest must
be nonempty and the unsafe scan must return no match; the exact-range checks must
report only C07 work; the tracked-status assertion must be empty while
preserving the user-owned untracked `tmp/`. After all eight task reviews, final
checks, and holistic review are clean, publish and remotely read back C07 on
authority `main`. The handoff freezes the 28-case registry, ordinary and
exceptional C05 adapters, receipt view, coverage obligations, successor report
format/digest, and exact comprehensive selector for C08. A genuine blocker is
limited to a requirement conflict, unowned state, forbidden `unsafe`, missing
already-authorized tooling, or publication failure under the canonical
workflow.
