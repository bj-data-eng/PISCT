# P04 C03 Independent Oracle And Canonical Lifecycle

## 1. Header

- Cycle ID: `C03`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `5f70414b33c713830cfa83eb2d2e1152423b6671`
- Reviewed specification:
  `plans/specs/p04-server-owned-hierarchy.md`
- Specification revision:
  `339432270b412df42c35e1b925825dd7d52ffafd0ec9b66c9f188e3e60e234b3`
- Specification commit:
  `718252893277b2e799f22e9ec3bf9dc474d48344`
- Applicable specification sections: 7-8, 10-13.6, 15-16, and the ordinary
  lifecycle portions of acceptance 7-13, 17, and 26.
- Reviewed sequence:
  `plans/sequences/p04-server-owned-hierarchy.md`
- Sequence revision:
  `eb5c089bb15a583bc3ca713f7a512a8ddf249b3ab3f2211ca7a7365197348805`
- Sequence commit:
  `c5e8883f3887164cf1f8ec1eae44a7cd96636e0c`
- Sequence entry: `C03 Independent Oracle And Canonical Lifecycle`
- Bounded outcome: establish one independent test-owned lifecycle oracle that
  derives expectations before execution and closes the named canonical
  lifecycle through normalized production stdio results and public readbacks.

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
and observed production state cannot select expectations. Execution prepares
that intent before transport, parses raw MCP results and explicit public
readbacks, compares them, and only then commits the oracle successor. An absent
prepared intent is an adapter error. A mutation requiring readback owns one typed
pending expectation that must close before another mutation, including modeled
administrative correction.

Production changes are permitted only when this independent canonical lifecycle
exposes a specification violation. Each correction stays in its owning task,
begins with the failing black-box case, preserves the public 23-tool/one-resource
inventory and schema-v1 language, and receives fresh worker and task review. No
test hook or oracle type enters production Rust or MCP output.

The oracle must enumerate the complete closed lifecycle action alphabet now so
later cycles consume one expectation authority instead of inventing domain-local
reducers. T01 proves that alphabet and its transitions at the test-model level.
T02 links only the named canonical lifecycle, its public role paths, and the
listed critical divergence mutations to production stdio. Modeling an edit,
import, purge, correction, generation, attestation, or publication action in T01
does not claim the exhaustive operation variants, path kinds, authority modes,
rejections, or cross-domain matrices assigned to later cycles. Executing one of
those actions as part of the T02 canonical lifecycle establishes only that named
transition and readback closure.

This cycle does not:

- claim exhaustive generated lifecycle compatibility, covering, receipt, or
  minimization evidence assigned to C04;
- claim exhaustive dependency topology, replanning, document/revision,
  generation/drift, workspace/target, administration/import/purge, Git,
  verification, publication/attestation, catalog-closure, recovery, concurrency,
  or consolidation matrices assigned to C05-C15;
- add a production operation, alias, dependency, script, generator binary, CI
  rule, hook, cloud/auth surface, or plugin-runtime requirement;
- remove overlapping imperative or Node evidence;
- modify the immutable legacy P03/P04 planning trees; or
- introduce `unsafe`.

## 3. Impacts

| Area | C03 classification |
| --- | --- |
| Public API | unchanged unless an existing canonical result violates the reviewed specification; no new operation or schema variant |
| Test model | additive independent fixture-phase oracle, request-derived intent, normalized public observation, and typed pending-expectation closure |
| Scenario corpus | additive named canonical lifecycle and focused mutation cases using schema v1 |
| Catalogs | existing critical lifecycle rows and coverage keys gain exact oracle-backed evidence; no later-matrix inventory is claimed |
| Production internals | localized defect correction only, with no test control or oracle import |
| Dependencies and features | unchanged; existing Rust, Serde/JSON, Git, Turso, and standard library only |
| Persistence | schema v5 and event semantics remain authoritative; canonical checks state through public reads |
| Docs and commands | reviewed planning status and exact C04 handoff only |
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
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture`;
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

## 5. Completion

C03 is accepted only when T01 and T02 are task-clean in order, the plan status is
`complete`, the independent oracle prepares every expectation before execution,
all required raw results and normalized public readbacks close before successor
commit, and the C03 sequence exit is met without claiming C04-C15 outcomes.

The coordinator runs this exact final command set from the repository root:

```sh
cargo fmt --check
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

After those commands pass, execute the installed standalone skill's canonical
holistic-review, landing, publication, remote-readback, cleanup, and blocker
contracts for the exact C03 cycle range. The handoff freezes the reviewed oracle
and canonical-lifecycle evidence consumed by C04. No C04 cycle plan is written
before that handoff completes.
