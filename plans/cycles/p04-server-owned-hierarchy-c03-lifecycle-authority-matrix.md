# P04 C03 Lifecycle And Authority Matrix

## 1. Header

- Cycle ID: `C03`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `5f70414b33c713830cfa83eb2d2e1152423b6671`
- Reviewed specification:
  `plans/specs/p04-server-owned-hierarchy.md`
- Specification revision:
  `8f8a328650435298ee41d0e3c3a327e5cac918e30dd849696b171465e2febd74`
- Specification commit:
  `fe035b8af5ec9db0a41e85bbf4c69771c1b114ca`
- Applicable specification sections: 7-8, 10-14, 15-16; acceptance 7-16
  and 18; the non-recovery lifecycle and operation evidence in acceptance 17
  and 26.
- Reviewed sequence:
  `plans/sequences/p04-server-owned-hierarchy.md`
- Sequence revision:
  `7b5318f4a14d010d6b8a693d2cbaa9bd6066e18a4dfd58788d9fca04520bd0e5`
- Sequence commit:
  `f0c7c3c8d6de74e7f3fe420dbd215c78828beb90`
- Sequence entry: `C03 Lifecycle And Authority Matrix`
- Bounded outcome: use an independent test-owned lifecycle oracle and the
  published C02 scenario language and catalogs to prove every ordinary and
  invalid non-recovery lifecycle, authority, document, Git, verification,
  administration, and publication row through the production stdio boundary.

## 2. Boundary

C02 is published at the exact cycle base. It freezes the schema-v1 scenario
language, 41 public-operation rows for 23 tools and one resource, coverage-key
grammar, 11-entry tier registry, test-owned lifecycle-state vocabulary, 27
mutation procedures, and 84 interruption rows. Those are inputs to C03, not
production semantic authority.

The fixture-owned C03 oracle models normalized public stage, lifecycle revision,
eligible action, readiness, implementation/review, reservation/invalidation,
cursor effects, result, and stable error. Its assignment-generation ledger key
is fixture workspace, normalized target path, and normalized action kind. The
first key allocation is `1`; only a new or reseeded assignment at that key
advances it; return and reservation retain it; independent keys, including the
same path in different workspaces, may concurrently hold `1`. Lifecycle revision
advances separately. The oracle imports no production enum, reducer, selector,
allocation helper, decision ID, catalog result, error, or transition helper.

Closed private fixture enums and constructors prevent invalid oracle states. A
test-owned intent layer lowers actual tool, normalized arguments, and pre-oracle
state to a semantic action or stable rejection; scenario/step IDs, catalog rows,
and observed production state cannot select expectations. Execution parses raw
MCP results and explicit public readbacks, compares them, and only then commits
the oracle successor. A mutation requiring readback owns one typed pending
expectation that must close before another mutation. Generated and pairwise
cases use the same validated schema-v1 model and runner as checked-in cases.

Deterministic generation uses no new dependency. Seed set, operation alphabet,
state and step budgets, pairwise axes, ordering, prefix minimization, and
reproduction commands are fixed in source and validated by meta-tests. Every
generated case crosses production stdio; an in-memory oracle-only traversal is
useful for generator tests but cannot satisfy a coverage row.

Production changes are permitted only when the independent matrix exposes a
specification violation. Each correction stays in the owning C03 task, begins
with the failing black-box case, preserves the public 23-tool/one-resource
inventory and schema-v1 language, and receives fresh worker and task review.
No test hook or oracle type enters production Rust or MCP output.

This cycle does not:

- claim C04 exact-retry, restart, interruption, lost-response, replay-failure, process-contention, leader-loss, or multi-writer recovery outcomes;
- claim C05 performance, compact-output closure, final usability, planning reconciliation, sprawl removal, or version closure;
- add a production operation, alias, dependency, script, generator binary, CI rule, hook, cloud/auth surface, or plugin-runtime requirement;
- remove overlapping imperative or Node evidence before mechanically demonstrated strict-scenario parity;
- modify the immutable legacy P03/P04 planning trees; or
- introduce `unsafe`.

## 3. Impacts

| Area | C03 classification |
| --- | --- |
| Public API | unchanged unless an existing result violates the reviewed specification; no new operation or schema variant |
| Test model | additive independent fixture-phase oracle, normalized public observation, deterministic generator, pairwise axes, and prefix minimizer |
| Scenario corpus | additive canonical, negative, generated, authority, document, Git, verification, administration, and publication cases using schema v1 |
| Catalogs | existing rows and coverage keys gain exact semantic evidence; missing non-recovery rows may be added only when required by the frozen public inventory |
| Production internals | localized defect correction only, with no test control or oracle import |
| Dependencies and features | unchanged; existing Rust, Serde/JSON, Git, Turso, and standard library only |
| Persistence | schema v5 and event semantics remain authoritative; ordinary matrix checks state through public reads |
| Docs and commands | conformance reproduction and frozen C04 handoff only |
| MSRV | unchanged at Rust 1.97 |
| Root follow-up | none |
| Safety | all owned Rust remains free of `unsafe`; strict Clippy retains `-F unsafe-code -D warnings` |

## 4. Tasks

### T01 Build The Independent Lifecycle Oracle

- Files/area: oracle, unit tests, and request/observation adapter seam under `tests/conformance/`; no production module.
- Outcome: encode the closed fixture lifecycle revision and per-target/action
  assignment generations, normalized MCP intents/actions, public observations,
  legal transitions, stable rejections, readiness, invalidation, reservation,
  and cursor effects, while the stdio adapter consumes that authority without
  importing production semantics or creating a second oracle.
- RED evidence: add `p04_c03_t01_` mutation/meta-tests that intentionally alter
  one expected stage, intent/action lowering, dependency release, invalidation
  closure, error, or cursor effect and first fail against the absent oracle;
  prove production lifecycle types and reducers cannot be named from the oracle
  module.
- Acceptance: initial/terminal state, every action, legal/illegal adjacency,
  duplicates, stale generations, role returns, immediate task review,
  dependency readiness, correction, holistic closure, and publication
  eligibility have one exhaustive result; invalid states reject. The inventory
  covers create; seven edit branches; start/next/prompt/verify; four submit, two
  generate, and six publish branches; worker/reviewer prompt/verify; four
  corrections; import; and purge. Its assignment key is fixture workspace,
  normalized target path, and normalized action kind: first allocation is `1`;
  only new/reseed at the same key advances it; return/reservation retains it;
  independent keys, including same paths across workspaces, may both be `1`.
  Lifecycle revision advances separately. Every request/pre-state pair lowers
  from submitted arguments and test-owned state without ID/catalog/observation
  authority. Raw results compare only afterward and never rewrite requests. The
  adapter consumes every post-holistic assignment; the full suite passes without
  filtering oracle action or weakening later T02 comparison.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t01_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: reviewed C03 plan.
- Intended commit: `test(conformance): model independent lifecycle oracle`.

### T02 Drive Canonical Lifecycle Through The Oracle

- Files/area: scenario runner/adapter/assertions, canonical lifecycle cases, registry/catalog evidence, and replaced imperative cases under `tests/conformance/`.
- Outcome: lower each ordinary call to one test-owned intent before execution,
  compare raw result and public readback, then advance the oracle; prove author-
  review-implement-immediate-task-review-holistic ordering through stdio.
- RED evidence: add `p04_c03_t02_` black-box cases for missing immediate review,
  premature dependency release, illegal role/stage action, stale prompt,
  correction return, premature holistic/publication eligibility, raw selected
  generation `2`/`1` and `7`/`1` divergence, same-key retry/reseed, same-path
  cross-workspace allocation, mismatched readback, and premature completion;
  rename/reorder step IDs and inject oracle mismatches to prove request-derived
  selection and deterministic diagnostics before wiring the adapter.
- Acceptance: readable checked-in cases cover initial authoring, planning
  review, task checkout/completion/review, findings and correction, dependency
  release, holistic closure, generation, publication eligibility, every public
  role prompt/verify path, and their ordinary invalid adjacent transitions;
  each mutation lowers its unmodified request and oracle pre-state before
  execution; raw `coordinator_next` envelopes and public readback compare exact
  assignment generation for both known divergence pairs, same-key retry/reseed,
  and same-path cross-workspace keys; exact success/rejection and normalized
  post-state compare before committing the successor. An
  explicit public readback must close any typed pending expectation before the
  next mutation; no expectation depends on scenario/step ID, catalog data, or
  observed state; comparison continues through generation, publication, and
  final completion; diagnostics contain prior oracle state, expected/observed
  public state, exact step, and rerun filter; critical lifecycle evidence
  remains in `fast`.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t02_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T01.
- Intended commit: `test(conformance): verify canonical lifecycle oracle`.

### T03 Generate Pairwise And Bounded Model Cases

- Files/area: test-owned generator, pairwise-axis, seed, minimizer, report, and
  meta-test modules; generated in-memory `ValidatedScenario` cases; registry
  evidence under `tests/conformance/`.
- Outcome: deterministically exercise the closed lifecycle action alphabet,
  dependency shapes, roles, stages, path kinds, authority modes, and result
  classes through the same runner, retaining seed and minimized failing prefix.
- RED evidence: add `p04_c03_t03_` tests for unstable generation, uncovered
  pair, unreachable required edge, invalid generated document, missing seed,
  nonminimal prefix, over-budget state/step count, generator/oracle agreement
  without server execution, and deliberately corrupted server observation.
- Acceptance: fixed source-owned bounds are derived from the frozen axis and
  transition cardinalities and enforced before execution; no-dependency,
  chain, fan-in, fan-out, independent-branch, add/remove, duplicate, self,
  cycle, unknown, and ordering shapes are represented; every required pair and
  ordinary positive/negative edge has a production execution receipt; identical
  seed and source produce byte-identical ordering and report; a failure prints
  seed, original length, minimized prefix, and exact rerun command.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t03_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T02.
- Intended commit: `test(conformance): generate bounded lifecycle matrix`.

### T04 Exhaust Replanning And Dependency Authority

- Files/area: replanning, dependency, correction, and invalidation scenarios;
  oracle transitions; coverage/catalog rows and directly affected harness
  helpers under `tests/conformance/`.
- Outcome: prove proposal, review, acceptance, rejection, interruption-free
  resumption, seeding, selective invalidation, and dependency closure for every
  ordinary assignment state through public MCP behavior.
- RED evidence: add `p04_c03_t04_` cases for candidate implementation
  eligibility, duplicate proposal/review, rejected candidate mutation,
  imprecise pending/reserved/checked-out/completed/reviewed invalidation,
  superseded submission, stale context, changed and unchanged dependency
  branches, and missing review seeding.
- Acceptance: rejected planning leaves accepted execution unchanged; accepted
  planning invalidates exactly changed assignments and recursive dependents;
  unchanged independent branches remain valid; superseded assignments cannot
  submit; imported candidates seed only planning review; every dependency-shape
  rejection is deterministic and no-effect; all rows compare to the oracle and
  public readback.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t04_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T03.
- Intended commit: `test(conformance): exhaust replanning authority matrix`.

### T05 Prove Documents Revisions And Generation

- Files/area: strict document, revision, search, snapshot, generation, drift,
  and read-format scenarios; fixed repository packets; assertion and catalog
  evidence under `tests/conformance/`; directly affected conformance docs.
- Outcome: prove document authority and immutable deterministic generated plans
  across every non-recovery operation and boundary using public reads and
  filesystem evidence owned by the fixture.
- RED evidence: add `p04_c03_t05_` cases for invalid insert/replace/move/
  archive/restore, dependency edits, ISO numbering and ordering drift, paging
  drift, mutable revision/snapshot, stale generation, edited/missing/extra/
  orphaned output, manifest-v2 mismatch, and compact/JSON semantic mismatch.
- Acceptance: every document edit variant has success and exact rejection;
  revisions and snapshots are immutable and workspace-scoped; search and paging
  are deterministic; preview/apply/verify bytes, paths, headings, sections,
  manifest, and digest match the accepted snapshot; drift and orphaned output
  fail precisely; summary and JSON reads are semantically equal without claiming
  C05's final size or performance budgets.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t05_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo test --offline --locked document -- --nocapture`;
  `cargo test --offline --locked renderer -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T04.
- Intended commit: `test(conformance): prove document generation matrix`.

### T06 Prove Workspace And Administration Authority

- Files/area: workspace-metadata, cross-workspace, path-kind, import, purge,
  dashboard-selector, and administration scenarios; fixture packets; oracle and
  catalog evidence under `tests/conformance/`.
- Outcome: prove canonical caller authority, owner-selected execution binding,
  workspace isolation, import, purge, and modeled correction through exact
  public results and no-effect rejections.
- RED evidence: add `p04_c03_t06_` cases for missing/empty/ambiguous/malformed/
  untrusted metadata, linked/non-Git/bare/detached/missing-HEAD paths,
  same-code/path ambiguity, inactive/replaced execution workspace, unauthorized
  cross-workspace action, allocation/import gap or collision, stale purge, and
  each correction variant.
- Acceptance: canonical repository identity and full provenance alone establish
  authority; display labels never select state; owner/executor identities and
  zero/one/many foreign binding precedence are exact; equal paths and revisions
  remain isolated; every admin correction has success or a documented
  inapplicable-success reason plus exact rejection/readback; invalid import and
  purge have no partial effect; second-project import preserves repository
  ownership.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t06_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T05.
- Intended commit: `test(conformance): prove workspace administration matrix`.

### T07 Prove Git Attribution And Verification

- Files/area: Git-evidence and verification scenarios; fixed repository and
  accepted-policy fixtures; platform applicability data; catalog evidence and
  directly replaced imperative cases under `tests/conformance/`.
- Outcome: prove direct/recursive Git attribution, topology, immutable accepted
  verification policy, every provider outcome, and required-versus-Advisory gate
  semantics through the public boundary.
- RED evidence: add `p04_c03_t07_` cases for wrong repository/object/ancestry/
  branch/worktree/path/timestamp ownership, branch movement and amendment,
  incomplete or stale evidence, mutable policy/executable, provider
  inapplicability, fail/timeout/truncation/missing/partial bundles, and Advisory
  misuse.
- Acceptance: direct and recursive task/cycle/sequence/initiative/project/
  workspace evidence contains exactly captured commits and bounded basis/span;
  author, committer, and source time remain distinct; wrong ownership fails
  deterministically; Cargo, Git, and repository-task providers use immutable
  accepted-tree policy and executable bytes; every applicable required check
  must pass, while Advisory results never satisfy or fail the required gate;
  Unix/non-Unix applicability is closed and no scenario supplies a command.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t07_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`;
  `git fsck --full`.
- Dependency: task-clean T06.
- Intended commit: `test(conformance): prove git verification matrix`.

### T08 Close Publication And The C04 Handoff

- Files/area: ordinary publication/attestation scenarios; oracle transitions;
  operation catalog, coverage registry, scenario tiers and reports;
  `docs/conformance.md`, `README.md`, and `plans/README.md`.
- Outcome: close every non-recovery publication row, prove bidirectional
  semantic evidence for the complete C03 matrix, retain correct tier authority,
  and freeze the exact uncovered recovery rows for C04.
- RED evidence: add `p04_c03_t08_` cases for invalid publication target, missing
  or stale evidence, unattested/unaccepted/already-used publication, duplicate
  ordinary transition, uncovered lifecycle/operation/error/invariant row,
  oracle-free receipt, higher-tier-only mandatory evidence, stale docs/index,
  and accidental C04 recovery claim.
- Acceptance: prepared, applied, attested, recorded, failed-before-effect, and
  already-used ordinary states have exact public evidence without claiming
  restart or lost-response recovery; every non-recovery lifecycle edge,
  operation variant, path kind, stable error, and critical invariant is linked
  bidirectionally to executed oracle-backed evidence; fast retains mandatory
  foundation and critical lifecycle, comprehensive owns the remaining C03
  matrix, stress remains C04-oriented; reports and docs freeze scenario IDs,
  seed/budget constants, oracle vocabulary, uncovered C04 recovery rows, and
  exact rerun commands; overlapping cases are removed only after parity.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c03_t08_ -- --nocapture`;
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
- Intended commit: `test(conformance): close lifecycle authority matrix`.

## 5. Completion

C03 is accepted only when T01-T08 are task-clean in order, the plan status is
`complete`, every ordinary and invalid non-recovery lifecycle and operation row
has oracle-backed production-boundary evidence, and the C03 sequence exit is met
without claiming C04 or C05 outcomes.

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
contracts for the exact C03 cycle range. The handoff freezes the independent
oracle vocabulary, deterministic seed and budget constants, pairwise axes,
scenario and coverage IDs, and exact open recovery rows consumed by C04. No C04
cycle plan is written before that handoff completes.
