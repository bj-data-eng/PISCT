# P04 C04 Generated Lifecycle Model Cases

## 1. Header

- Cycle ID: `C04`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `f859a97a0cc90278a7b3aca9780653f1635a2d47`
- Reviewed specification:
  `plans/specs/p04-server-owned-hierarchy.md`
- Specification revision:
  `339432270b412df42c35e1b925825dd7d52ffafd0ec9b66c9f188e3e60e234b3`
- Specification commit:
  `718252893277b2e799f22e9ec3bf9dc474d48344`
- Applicable specification sections: 7-8, 10-13.8, 15-16, and generated
  lifecycle evidence in acceptance 17 and 26.
- Reviewed sequence:
  `plans/sequences/p04-server-owned-hierarchy.md`
- Sequence revision:
  `eb5c089bb15a583bc3ca713f7a512a8ddf249b3ab3f2211ca7a7365197348805`
- Sequence commit:
  `c5e8883f3887164cf1f8ec1eae44a7cd96636e0c`
- Sequence entry: `C04 Generated Lifecycle Model Cases`
- Bounded outcome: derive a deterministic covering set from compatible reachable
  lifecycle tuples, execute every selected case through production stdio, and
  credit pairs and transitions only from label-independent observed receipts.

## 2. Boundary

C03 is published and remotely verified at the exact cycle base. Its test-owned
oracle, request-before-transport intent preparation, typed pending expectation,
normalized public readback, and named canonical templates are sole semantic
inputs. C04 supplements that named evidence; it does not redefine the oracle,
production lifecycle, schema-v1 grammar, operation catalog, or tier authority.

C04 uses six distinct test-owned phases and conversions:

```text
GeneratedLifecycleAxes -> AuthoredLifecycleTuple
  -> Result<CompatibleLifecycleCase, Incompatibility>
  -> ValidatedScenario -> ExecutedLifecycleReceipt
  -> Result<ObservedLifecycleTuple, ReceiptMismatch>
  -> DerivedCoverage
```

No conversion is infallible, and no later representation aliases an earlier
one. Only `ObservedLifecycleTuple` plus its authoritative receipt inputs may
credit coverage. Seed, ordinal, scenario/case/step ID, summary, template family,
expected fingerprint, and diagnostic text are reproduction metadata only.

The one accepted frozen seed is lowercase hexadecimal `5040342d47454e31`.
Full execution uses no filter. Exact reproduction sets all three variables:

```sh
SURGEIST_CONFORMANCE_SCENARIO=generated-lifecycle-model \
SURGEIST_CONFORMANCE_GENERATED_SEED=5040342d47454e31 \
SURGEIST_CONFORMANCE_GENERATED_PREFIX=<positive-in-bound-decimal> \
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

The generated seed and prefix variables are either both absent or both present.
Non-Unicode, unknown, partial, zero, signed, padded, malformed, overflowed, and
over-bound values reject after registry/foundation validation but before any
fixture or process starts. The seed is a reproduction identifier and never
changes lexicographic tie-breaking or semantic evidence.

The semantic digest is test-owned SHA-256 over canonical compact JSON containing
only the normalized actual request, client workspace, target, public pre-state,
oracle revision and transition, raw result, public post-state/no-effect readback,
closed assignment-ledger facts, and derived observed tuple in that key order.
Diagnostics and authored metadata contribute no byte. The test implementation
has independent empty and `abc` known-vector tests and adds no dependency.

Production correction is permitted only when a generated black-box prefix or an
executed receipt exposes a reviewed-specification violation. Before T05 receipt
construction exists, the failing T02 ordinary-stdio prefix plus its exact raw
result and public readback is the required exposure; from T05 onward the receipt
is required. The correction remains in the task that exposed it, preserves the
public 23-tool and one-resource inventory, and receives full task-range review.
No generated-model type, seed, filter, template, receipt, or test control enters
production output.

This cycle does not:

- generate, label, or claim dependency topology or replanning behavior assigned
  to C05;
- claim exhaustive document, generation/drift, workspace/target,
  administration/import/purge, Git, verification, publication, recovery,
  concurrency, catalog-closure, or consolidation matrices assigned to C06-C15;
- treat the one imported-candidate setup, correction setup, cross-workspace
  setup, or publication setup as exhaustive evidence for those later matrices;
- add a public operation, schema variant, production dependency, feature, script,
  binary, CI rule, hook, cloud/auth surface, or plugin-runtime requirement;
- replace named fast evidence with generated comprehensive evidence;
- modify immutable legacy planning trees; or
- introduce `unsafe`.

## 3. Impacts

| Area | C04 classification |
| --- | --- |
| Public API | unchanged unless a generated black-box receipt exposes an existing specification defect; no new operation or schema variant |
| Test model | additive closed generated axes, authored/compatible/executed/observed phases, typed incompatibilities, covering array, receipts, digest, filter, and minimizer |
| Scenario corpus | additive comprehensive generated lifecycle registry entry and six test-owned public template families using schema v1 |
| Catalogs | generated lifecycle coverage keys and executed evidence only; dependency and later-domain rows remain open |
| Production internals | localized defect correction only; no generated control or test authority enters production |
| Dependencies and features | unchanged; standard library and existing test/runtime dependencies only |
| Persistence | exact-v5 fixtures are disposable; every selected case uses public mutation/readback and bounded cleanup |
| Docs and commands | generated report, exact seed/prefix rerun, and C05 handoff |
| MSRV | unchanged at Rust 1.97 |
| Root follow-up | none |
| Safety | all owned Rust remains free of `unsafe`; strict Clippy retains `-F unsafe-code -D warnings` |

## 4. Tasks

### T01 Freeze Generated Vocabulary And Phase Types

- Files/area: new generated-model module and focused tests under
  `tests/conformance/`; module registration only in the conformance harness.
- Outcome: encode the six closed axes, six template families, frozen seed,
  authored tuple, compatibility result, and private construction boundaries
  without importing production lifecycle types or permitting label authority.
- RED evidence: add `p04_c04_t01_` tests that first fail for absent axes, altered
  value order, unknown/padded seed, phase aliasing, public receipt constructors,
  within-axis pairs, scenario-ID authority, and production-semantic imports.
- Acceptance: exact Section 13.8 values and order are exhaustive; cross-axis
  pairs have canonical lower-axis/lower-value ordering; `FrozenSeed` accepts only
  `5040342d47454e31`; `AuthoredLifecycleTuple`, `CompatibleLifecycleCase`,
  `ExecutedLifecycleReceipt`, and `ObservedLifecycleTuple` are distinct and
  privately constructed; `Incompatibility` owns stable categories
  `UnreachablePreState`, `ActionMismatch`, `RoleMismatch`, `TargetUnavailable`,
  `AuthorityUnconstructible`, `ResultMismatch`, and `MissingReadbackClosure` in
  predicate order; summaries and IDs cannot construct or mutate semantic types.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t01_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: reviewed C04 plan.
- Intended commit: `test(conformance): freeze generated lifecycle vocabulary`.

### T02 Build The Six Executable Template Families

- Files/area: generated-template builders, scenario validation seam, fixtures,
  and focused tests under `tests/conformance/`; a localized production correction
  only when the required failing ordinary-stdio prefix exposes the violation.
- Outcome: construct one validated schema-v1 public program for each fixed family
  with exact reachable pre-state, action, authority input, and closing readback.
- RED evidence: add `p04_c04_t02_` cases for missing family, missing required
  step/readback, wrong role/client/path, imported start forced into fresh setup,
  canonical fallback, dropped operation, reordered prefix, narrative witness,
  `filter_map`, dependency-shape content, and wrong stale-generation classification.
- Acceptance: fresh lifecycle, imported candidate, reservation/return,
  correction/invalidation, post-holistic publication, and cross-workspace
  authority each validate through the ordinary schema-v1 parser; every family
  owns stable typed capability cells and ordered prefixes; every executable
  prefix contains the actual public call and exact effect/no-effect readback;
  missing capability is a typed generation error before startup; no fallback,
  substitution, silent omission, prose probe, or dependency operation exists;
  each closed stage, path kind, and result class has an exact executable witness;
  per-template maximum steps derive from validated documents and remain within
  `MAX_STEPS`; any exposed production correction has a focused library regression.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t02_ -- --nocapture`;
  `cargo test --offline --locked --lib p04_c04_t02_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T01.
- Intended commit: `test(conformance): build generated lifecycle templates`.

### T03 Derive Compatibility And Pair Inventories

- Files/area: generated compatibility evaluator, oracle/template adapters, pair
  inventory, reports, and focused meta-tests under `tests/conformance/`.
- Outcome: derive compatible cases from reachable oracle cells and exact template
  capabilities, and classify every cross-axis pair without executing a process.
- RED evidence: add `p04_c04_t03_` tests for unconstrained Cartesian authority,
  unreachable tuple admission, changed request/action, role/stage mismatch,
  unavailable target, rewritten authority, result mismatch, missing closure,
  omitted axis value, unclassified pair, double classification, and unstable
  exclusion reason.
- Acceptance: authored tuples enumerate only closed values; fallible lowering
  evaluates predicates 1-7 in order against the unmodified request and oracle
  pre-state; compatible cases name one exact family/prefix; required pairs are
  exactly those with at least one compatible tuple. For each excluded pair,
  static classification evaluates every closed completion without admitting it
  to the compatible inventory, records the lowest first-failed predicate/category
  with lexicographic-tuple tie-break, and proves no completion is compatible; every axis
  value has a compatible witness; required and excluded inventories are sorted,
  disjoint, exhaustive, byte-stable, and free of copied cardinality literals.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t03_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T02.
- Intended commit: `test(conformance): derive compatible lifecycle pairs`.

### T04 Generate Deterministic Covering And Bounds

- Files/area: generated covering selector, bound derivation, deterministic report,
  and focused meta-tests under `tests/conformance/`.
- Outcome: select a deterministic greedy witness set over required compatible pairs and
  derive all execution bounds from the closed inventories and validated programs.
- RED evidence: add `p04_c04_t04_` cases for uncovered pair, excluded-pair credit,
  unstable candidate order, non-greedy selection, changed tie break, duplicated
  case, copied bound, seed-dependent semantics, and source-order drift.
- Acceptance: candidates sort by normalized six-axis tuple; each iteration picks
  maximum uncovered-pair gain and lexicographically first tie; selection stops
  only at empty uncovered set; every selected case contributes at least one new
  pair; case bound equals compatible-case count, step bound equals case bound
  times validated maximum template length, and minimization-evaluation bound
  equals selected-case count; bounds are checked before startup; equal source and
  frozen seed produce byte-identical cases and reports; seed is diagnostic only.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t04_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T03.
- Intended commit: `test(conformance): cover compatible lifecycle pairs`.

### T05 Capture Post-Closure Execution Receipts

- Files/area: scenario runner/observation adapter, generated receipt module,
  normalized result/readback projections, and focused tests under
  `tests/conformance/`.
- Outcome: construct an executed receipt only after real transport, raw-result,
  explicit-readback, oracle, assertion, capture, and pending-expectation closure.
- RED evidence: add `p04_c04_t05_` cases for pre-execution construction, absent
  prepared intent, raw-result divergence, omitted/no-op readback, pending oracle
  expectation, failed assertion/capture, substituted workspace/target, diagnostic
  label mutation, and generator-authored fingerprint injection.
- Acceptance: a private runner capability constructs receipts after the last
  required closure; the receipt records every authoritative Section 13.8 input
  exactly and keeps seed/ordinal/family/case/step as separate diagnostics; no
  authored tuple or expected digest enters semantic fields; failed/rejected calls
  retain exact stable raw errors and public no-effect proof; missing or divergent
  closure yields no receipt; ordinary checked-in scenarios remain behaviorally
  unchanged and need not emit generated receipts.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t05_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance p04_c03_t01_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance p04_c03_t02_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T04.
- Intended commit: `test(conformance): capture executed lifecycle receipts`.

### T06 Derive Observed Tuples And Semantic Evidence

- Files/area: observed-tuple derivation, receipt audit, test-owned SHA-256,
  coverage projection, and focused mutation tests under `tests/conformance/`.
- Outcome: derive all six observed axes from authoritative receipt inputs, reject
  ambiguity/mismatch, and credit pairs only from the derived tuple and closure.
- RED evidence: add `p04_c04_t06_` mutations for every authoritative request,
  role, stage, target position, authority-precedence, result, readback, ledger,
  oracle-revision/transition, and closure field; add label-only, family/step-ID,
  expected-fingerprint, unknown-result, ambiguous-role, contradictory-stage,
  duplicate-task-position, and tuple-mismatch cases.
- Acceptance: `ObservedLifecycleTuple::try_from` applies Section 13.8 rules 1-7
  in order; authority precedence is wrong workspace, wrong key, stale generation,
  authorized; exact raw result maps to one closed class; first/second task derive
  from normalized public order; any unknown, missing, multiple, contradictory, or
  case-mismatched value rejects; required-pair and transition credit consumes only
  the observed tuple; canonical-JSON SHA-256 uses only authoritative fields and
  passes known vectors; diagnostic mutations preserve the digest and semantic
  mutations change it or reject.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t06_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T05.
- Intended commit: `test(conformance): derive observed lifecycle evidence`.

### T07 Execute Reproduce And Minimize The Matrix

- Files/area: generated comprehensive runner, registry dispatch, filter parser,
  fresh-prefix executor/minimizer, failure diagnostics, and focused/integration
  tests under `tests/conformance/` and `tests/mcp_conformance.rs`.
- Outcome: execute the selected cases through the ordinary validated stdio runner,
  reproduce exact prefixes, and minimize a real failing ordered prefix safely.
- RED evidence: add `p04_c04_t07_` tests for oracle-only credit, zero process
  receipts, partial/unknown/zero/signed/padded/overflow/over-bound filters,
  startup before validation, stale fixture reuse, recursive minimization,
  nonminimal output, passing predecessor omitted, corrupted production
  observation, and nondeterministic rerun text.
- Acceptance: `generated-lifecycle-model` is one comprehensive registry entry;
  unfiltered execution runs every selected case in order through schema-v1 and
  production stdio with fresh bounded fixtures; filtered execution runs exactly
  the first positive in-bound count with the exact frozen seed; invalid filters
  start no process; failure minimization reruns fresh prefixes through the same
  runner, selects the shortest failing prefix, proves its predecessor passes or
  first case fails, stays within the derived evaluation bound, and disables
  recursive minimization; diagnostics print seed, original length, minimal
  prefix, failing case/step, receipt mismatch, and the exact rerun command.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t07_ -- --nocapture`;
  `SURGEIST_CONFORMANCE_SCENARIO=generated-lifecycle-model cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T06.
- Intended commit: `test(conformance): execute generated lifecycle matrix`.

### T08 Close Generated Coverage And C05 Handoff

- Files/area: generated reports, coverage registry/catalog evidence, scenario
  tiers, focused meta-tests, `docs/conformance.md`, `README.md`, and
  `plans/README.md`.
- Outcome: prove bidirectional generated lifecycle evidence, retain tier and
  named-case authority, remove stale abandoned-T03 concepts, and freeze C05 input.
- RED evidence: add `p04_c04_t08_` cases for uncovered required pair/transition,
  credited excluded pair, receipt-free witness, label-derived digest, missing
  axis mutation, generated evidence satisfying fast-only rows, stale 1,013 count,
  dependency-shape axis, undocumented filter, and stale planning index.
- Acceptance: every required pair and generated transition has at least one
  executed observed receipt; every excluded pair has none; every selected case
  closes its oracle expectation and cleanup; coverage reports are sorted and
  byte-stable; generated comprehensive evidence supplements but cannot replace
  named fast rows; catalogs, scenario registry, docs, plan index, seed/filter,
  derived bounds, and rerun examples agree; no dependency label, narrative probe,
  generator fingerprint, canonical fallback, `filter_map` omission, or abandoned
  T03 code path remains; the handoff freezes exact generated types, pair report,
  template capabilities, receipt schema, filters, and still-open C05 topology rows.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c04_t08_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T07.
- Intended commit: `test(conformance): close generated lifecycle coverage`.

## 5. Completion

C04 is accepted only when T01-T08 are task-clean in order, the plan status is
`complete`, every required compatible pair and generated transition is credited
by an executed observed receipt, every excluded pair is uncredited, exact
reproduction/minimization is bounded and deterministic, and the sequence exit is
met without dependency topology or C05-C15 claims.

The coordinator runs this exact final command set from the repository root:

```sh
cargo fmt --check
cargo test --offline --locked --test mcp_conformance p04_c04_ -- --nocapture
cargo test --offline --locked --test mcp_conformance p04_c03_t01_ -- --nocapture
cargo test --offline --locked --test mcp_conformance p04_c03_t02_ -- --nocapture
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture
cargo test --offline --locked --all-targets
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

After the final commands pass, execute the installed standalone skill's
task-clean, holistic-review, landing, publication, remote-readback, cleanup, and
blocker contracts for the exact C04 range. The handoff freezes the generated
lifecycle model and its exact open C05 dependency/replanning rows. No C05 cycle
plan is written before C04 is published, remotely verified, and handed off.
