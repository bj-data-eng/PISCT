# P04 C01 Atomic Hierarchy Cutover

## 1. Header

- Cycle ID: `C01`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `f63c8810082f34f41566e780d6f7c89bbb2cfcd1`
- Reviewed specification:
  `plans/specs/p04-server-owned-hierarchy.md`
- Specification revision:
  `8f8a328650435298ee41d0e3c3a327e5cac918e30dd849696b171465e2febd74`
- Specification commit:
  `fe035b8af5ec9db0a41e85bbf4c69771c1b114ca`
- Applicable specification sections: 5-12, 15-16, 18, acceptance 1-3, 6-13,
  and 15-16, and the v5 implementation portion of acceptance 25.
- Reviewed sequence:
  `plans/sequences/p04-server-owned-hierarchy.md`
- Sequence revision:
  `7b5318f4a14d010d6b8a693d2cbaa9bd6066e18a4dfd58788d9fca04520bd0e5`
- Sequence commit:
  `f0c7c3c8d6de74e7f3fe420dbd215c78828beb90`
- Sequence entry: `C01 Atomic Hierarchy Cutover`
- Bounded outcome: one coherent v5 storage, replayable execution authority,
  import, lifecycle, MCP, read, dashboard, generated-plan, and instruction
  contract for normal first-response operation.

## 2. Boundary

Current source still has schema identity v4, a combined core/role cursor,
truncated workspace-key authority, globally unique revision paths, incomplete
parent replay validation, caller-authored ordinary creation, generated-plan
manifest v1, bootstrap review stranding, and deferred task review. The cycle base
above is authoritative; later planning commits change no baseline behavior.

Stash object `0e8682ebeb967c01c989b9041b39b3e68324ac55` remains preserved pre-cycle
reference material, not accepted evidence or a cleanup target.

Final holistic review found T08's direct projection rewrite nonconstructible and
nonreplayable; the revised spec closes binding, incarnation, purge, and checkout.

All implementation and fixes use a fresh `surgeist-worker`; every completed task
range receives an immediate fresh `surgeist-task-reviewer` before the next
dependent task starts. The coordinator writes no implementation code. Work
stays in this repository, preserves unrelated changes, uses only already-present
offline tooling, and introduces no `unsafe`.

This cycle does not:

- build the C02 declarative scenario language or catalogs;
- claim exact-retry recovery, uncertain acknowledgement, lost response,
  restart, replay-failure, interruption, or concurrent-writer evidence;
- run or expand comprehensive or stress semantics owned by C03-C04;
- perform C05 performance, final usability, sprawl, release-version, or
  publication closure;
- install, update, start, or test an installed plugin or coordination database;
- add compatibility schema, aliases, migration, cloud behavior, dependency, CI,
  hook, root integration, or sibling-crate work; or
- modify the immutable legacy P03/P04 planning trees.

## 3. Impacts

| Area | C01 classification |
| --- | --- |
| Public API | incompatible pre-1.0 MCP cutover: one new `coordinator_create`, closed owner-selected `coordinator_start`, removal of ordinary explicit-path creation, final 23-tool inventory |
| Dependencies and features | unchanged; no acquisition and no feature change |
| Persistence | incompatible local Turso v5 only; no migration or fallback |
| Generated artifacts | generated-plan manifest v2 changes with renderer/import fixtures; no root-owned product API artifact |
| Dashboard and assets | selectors and workspace identity align with full provenance; final visual/usability closure remains C05 |
| Docs, examples, skills, profiles | update only owned source needed to describe C01's final public contract; repository profiles remain under `agent-profiles/` |
| MSRV | unchanged at Rust 1.97 |
| Root follow-up | none in this cycle |
| Safety | all Surgeist-owned code remains free of `unsafe`; no suppression may weaken the configured gate |

## 4. Tasks

### T01 V5 Allocation Ledger And Valid Replay

- Files/area: `src/coordination/{domain.rs,path.rs,schema.rs,store.rs,planning_store.rs,document.rs,lifecycle.rs,command_boundary.rs,mcp.rs,tests.rs,document_tests.rs,bootstrap_tests.rs,renderer_tests.rs}` and `tests/coordination_runtime_contract.rs`. Changes in `lifecycle.rs`, `command_boundary.rs`, and `mcp.rs` are limited to direct SQL call sites and raw-SQL test fixtures made invalid by the exact v5 catalog, including removal of `workspace_key` and required project `owner_key`. Changes in `bootstrap_tests.rs`, `renderer_tests.rs`, and `coordination_runtime_contract.rs` are limited to hermetic repository-owned fixture enumeration and correction of the stale historical packet path; they do not change manifest, import, rendering, or runtime semantics.
- Outcome: implement `SCHEMA_V5` and its exact catalog contract, the bounded
  allocation cursor, owner-scoped immutable history, allocation/create/import
  receipt storage models, monotonic checked paths, workspace-scoped revision
  identity, and valid-ledger projection rebuilding that preserves both textual
  and internal parent identity. Remove direct runtime-table use of the deleted
  v4 column without an alias, view, generated column, or query-rewriting layer.
- RED evidence: add focused tests with the common prefix `p04_c01_t01_` for the
  exact v5 catalog/storage model, parent-scoped non-reuse, allocation-only cursor
  movement, equal revision paths in distinct workspaces, and valid
  parent-identity round trips, including exact-catalog runtime queries and valid
  v5 project-row fixtures. The full-suite RED also records non-hermetic
  committed-packet fixtures that admit ignored host files and the stale
  historical packet path, plus source-tree inventory that admits ignored host
  files. Run the prefix command below before implementation and record the
  expected v4, missing-model, removed-column, or required-column failures for
  every new focused test.
- Acceptance: Section 5, Section 9.1, the DDL and `SchemaContract` storage
  portion of Section 9.3, and Section 10 storage invariants are encoded without
  a legacy decoder; normal create/import effects use one cursor value across
  event, projection, history, and receipt; all non-allocation events leave that
  cursor unchanged; valid replay preserves both parent identities. No database-
  family startup classification, corrupt replay, lost response, exact-retry
  recovery, restart, concurrency, public authority redesign, or dashboard
  presentation claim is made. T03 and T07 retain those later semantics, while
  T01 leaves no SQL call site or fixture that requires a compatibility
  `workspace_key` catalog object or omits a required v5 storage column. Its
  committed-packet tests are deterministic from repository-owned inputs and
  reference the existing historical packet; source-tree inventory ignores
  ambient ignored files while still rejecting obsolete owned modules. T04 still
  owns all manifest, import, and renderer behavior.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t01_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: reviewed C01 plan.
- Intended commit: `feat(store): enforce v5 hierarchy allocation`.

### T02 Fail-Closed V5 Database Family

- Files/area: `src/coordination/{schema.rs,database_family.rs,store.rs,runtime.rs,shared_runtime.rs,mod.rs,tests.rs}`, `src/{main.rs,lib.rs}`, and focused test fixtures owned by those modules. `database_family.rs` is a new closed classifier module.
- Outcome: classify the configured primary, WAL, and SHM family before any
  write-capable open; initialize only `family_absent`; open only `exact_v5`;
  reject every other Section 9.3 state with its exact bounded diagnostic,
  status, and recovery; require complete read-only typed ledger validation
  before returning `exact_v5`; route invalid ledger content through the existing
  `corrupt_ledger` startup error rather than a twelfth family state; and retain
  `print-path` as a non-opening operation.
- RED evidence: add focused tests with the common prefix `p04_c01_t02_` for all
  eleven classifier states, changed column/index/trigger and metadata
  mismatches, exact diagnostics, byte-preserving rejection with no service or
  shared-runtime artifact, and stopped-server v4-family deletion followed by
  clean exact-v5 recreation. Add representative malformed event payload and
  textual/internal parent mismatch cases proving typed validation precedes
  `exact_v5`. Run the prefix command below before implementation and record
  every expected v4/open-first or incomplete-replay failure.
- Acceptance: the classifier, initialization, and startup boundary implement
  the v5 portion of Section 9.3 and acceptance 25 with focused source/store
  evidence; absent and exact families are the only successful states; all
  rejection families remain byte-for-byte unchanged and open no listener,
  runtime record, or MCP service; ledger corruption also opens no service and is
  not reclassified as a database-family mismatch. The two replay cases establish
  only the typed `exact_v5` precondition. C04 retains the exhaustive declarative
  production-boundary, restart, interruption, lost-response, retry,
  replay-failure, and contention matrix.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t02_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `cargo build --offline --locked --release --bin surgeist-agent-mcp`;
  `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`;
  `git diff --check`.
- Dependency: task-clean T01.
- Intended commit: `feat(store): fail closed on non-v5 database families`.

### T03 Canonical Repository Authority

- Files/area: `src/coordination/{domain.rs,request_workspace.rs,lifecycle.rs,role.rs,store.rs,command_boundary.rs,mcp.rs,mcp_support.rs,read_output.rs,tool_registry.rs,role_tests.rs,tests.rs,mod.rs}` and `src/lib.rs`.
- Outcome: derive full `WorkspaceProvenanceKey` authority from canonical Git
  common-directory identity, retain display labels as non-authoritative text,
  resolve actor and target incarnations exactly, bind cross-workspace authoring
  to one frozen coordinator assignment, and expose live allocation context
  through the public `coordinator_prompt` and unscoped status models, handlers,
  compact/JSON reads, and reexports.
- RED evidence: add focused tests with the common prefix `p04_c01_t03_` for
  same-repository worktrees, distinct repositories, provenance collision,
  ambiguous callers, stale assignments, cross-workspace targets, and public
  wrapped-prompt/status cursor output across compact text, JSON, inline schema,
  and help. Run the prefix command below before implementation and record every
  current truncated-key, missing-context, or incomplete-wrapper failure.
- Acceptance: caller error classes and field presence match Sections 7-8;
  workspace bootstrap and active mapping are deterministic; same-workspace and
  authorized cross-workspace creation resolve distinct private identities and
  correct public provenance; `coordinator_prompt` and unscoped status expose the
  only live cursor refresh paths without mutating state, and their public
  request/result/reexport, compact/JSON, inline-schema, and help contracts are
  complete before this task is reviewed.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t03_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T02.
- Intended commit: `fix(authority): bind canonical workspace provenance`.

### T04 Strict Manifest V2 Import

- Files/area: `src/coordination/{bootstrap.rs,bootstrap_tests.rs,renderer.rs,renderer_tests.rs,planning_store.rs,store.rs,command_boundary.rs,role.rs,mcp.rs,mcp_support.rs,tool_registry.rs,mod.rs}` and `src/lib.rs`.
- Outcome: render and parse only generated-plan manifest v2, represent retired
  allocations explicitly, prove contiguous history per immediate owner, and
  apply missing- or active-workspace import through one receipt-backed
  `BootstrapImported` transaction through the final closed public
  `admin_import` request/result/error contract and reexports.
- RED evidence: add focused tests with the common prefix `p04_c01_t04_` for v1
  rejection, fresh P04 gaps, retired-history continuity, missing-workspace
  rollback, candidate-without-actions behavior, and the exact public
  `admin_import` schema/handler/result. Run the prefix command below before
  implementation and record every current failure.
- Acceptance: strict import is the only explicit-path surface; packet
  normalization is read-only; every validation or pre-commit failure leaves no
  workspace or partial state; valid import advances the allocation cursor once,
  writes V01 revisions and a candidate snapshot without lifecycle actions, and
  preserves immutable existing state. The public import model, handler, tool
  schema/help, errors, and reexports are complete before this task is reviewed.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t04_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T03.
- Intended commit: `feat(import): apply strict manifest v2 packets`.

### T05 Planning And Immediate Review Eligibility

- Files/area: `src/coordination/{lifecycle.rs,role.rs,command_boundary.rs,role_tests.rs,mcp.rs}`.
- Outcome: keep new or revised planning ineligible until clean promotion, seed
  imported initial planning review without a redundant author action, and
  require immediate task review before any dependent task becomes eligible.
- RED evidence: add focused tests with the common prefix `p04_c01_t05_` for
  imported-candidate start, rejected planning, newly allocated candidate
  children, completed-but-unreviewed tasks, and dependency unlock. Run the
  prefix command below before implementation and record every current stranded
  or prematurely eligible state.
- Acceptance: Section 11 transitions are deterministic across normal first-
  response operation; task review follows each implementation immediately;
  dependent work cannot cascade from an unreviewed task; accepted/rejected
  planning preserves allocation history and invalidates only the required
  dependency closure.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t05_ -- --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T04.
- Intended commit: `fix(lifecycle): require immediate task review`.

### T06 Canonical MCP Creation Cutover

- Files/area:
  `src/coordination/{domain.rs,document.rs,planning_store.rs,store.rs,lifecycle.rs,command_boundary.rs,mcp.rs,mcp_support.rs,tool_registry.rs,role.rs,read_output.rs,mod.rs,dashboard.rs}`,
  `src/lib.rs`, `tests/coordination_runtime_contract.rs`,
  `tests/coordination-dashboard-fixture.mjs`,
  `tests/shared-runtime.test.mjs`,
  `tests/conformance/{contract.rs,lifecycle.rs,scenarios.rs}`,
  `docs/{mcp-reference.md,conformance.md}`, `skills/coordination/SKILL.md`, and
  unit tests in those modules. Changes in `dashboard.rs` are limited to direct
  test consumers; changes in the documentation, skill, and Node fixture are
  limited to the no-alias creation cutover. T07 retains their broader dashboard
  and guidance alignment.
- Outcome: expose the exact closed `coordinator_create` request/result/error
  contract and 23-tool inventory; remove edit-create, start-title,
  `ensure_project`, every ordinary caller-authored path/code branch, and every
  test-only direct-creation model or replay escape; align compact/JSON help,
  inlined schemas, annotations, reads, role permissions, checked documentation,
  skill instructions, and direct Node/Rust contract consumers.
- RED evidence: add focused tests with the common prefix `p04_c01_t06_` for the
  exact router, inventory, request/result schemas, stable errors, role access,
  complete absence of removed production and test-only aliases, symmetric error
  fields, and exact checked documentation/fixture inventory. Run the prefix
  command below before implementation and record the missing tool,
  surviving-alias, stale-contract, and stale-guidance failures.
- Acceptance: Sections 6-8 and 12 have one public interpretation; normal
  parentless and authorized child creation return the exact five-field result;
  malformed versus denied authorization is distinct; no removed input or alias
  remains in production source, test-only source, replay, receipts, help,
  schema, example, checked documentation, skill instructions, Node fixture,
  router, or role inventory; generation fields appear only as a complete pair;
  and no lint suppression masks stale expectations. This task consumes rather
  than postpones the already task-clean authority and import public contracts
  from T03-T04.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t06_ -- --nocapture`;
  `cargo build --offline --locked --release --bin surgeist-agent-mcp`;
  `node --test tests/*.test.cjs tests/*.test.mjs`;
  `checks/plugin-validation`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`;
  `git diff --check`.
- Dependency: task-clean T05.
- Intended commit: `feat(mcp): expose canonical hierarchy creation`.

### T07 Dashboard And Guidance Alignment

- Files/area: `src/coordination/dashboard.rs`, `assets/`, dashboard/widget Node
  tests, `README.md`, `docs/`, `skills/`, `agent-profiles/`, `.mcp.json`, and
  `.codex-plugin/plugin.json`, excluding the exact no-alias consumers already
  made canonical by T06.
- Outcome: use full provenance in dashboard selectors and state, eliminate
  ambiguous workspace/project rendering, describe v5/import/create/cursor/task-
  review behavior consistently beyond T06's public creation cutover, and keep
  MCP-facing profiles in `agent-profiles/` without creating Codex-discovered
  local profiles.
- RED evidence: add focused Rust/source-consistency tests with the common prefix
  `p04_c01_t07_` plus dashboard Node cases for equal project paths in distinct
  workspaces and current workspace/project selection. Run the prefix and full
  Node commands below before implementation and record every ambiguous selector,
  rendering, or stale-wording failure.
- Acceptance: dashboard routes select one full workspace plus project; normal
  hierarchy labels do not overlap or use display labels as authority; widget
  protocol remains valid; all C01-owned docs, skills, profiles, examples,
  manifests, and assets describe the same final public contract without plugin
  installation or runtime instructions.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t07_ -- --nocapture`;
  `cargo build --offline --locked --release --bin surgeist-agent-mcp`;
  `node --test tests/*.test.cjs tests/*.test.mjs`;
  `checks/plugin-validation`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `git diff --check`.
- Dependency: task-clean T06.
- Intended commit: `feat(dashboard): align server-owned hierarchy views`.

### T08 Normal Production-Boundary Conformance

- Files/area: `src/coordination/{schema.rs,planning_store.rs,lifecycle.rs,role.rs,
  mcp.rs,mcp_support.rs,tool_registry.rs,git_store.rs,store.rs,tests.rs}`,
  `src/lib.rs`, `tests/{mcp_conformance.rs,conformance/}`,
  `docs/{mcp-reference.md,conformance.md}`, and `skills/coordination/SKILL.md`.
- Outcome: expose owner-selected execution workspace on `coordinator_start`;
  atomically persist its workspace/incarnation/repository identity in
  `ProjectStarted`; defer policy, worktree registration, and Git-basis freeze to
  executor checkout; and prove normal C01 behavior only through production MCP.
- RED evidence: extend `p04_c01_t08_` before production changes for exact start
  schema/errors, owner/executor precedence, zero/one/many and stale foreign
  resolution, replay/reopen, executor purge/rebootstrap, and a source guard that
  rejects direct Turso projection mutation. Record the expected missing-field,
  non-replayable-binding, stale-incarnation, and forbidden-fixture failures.
- Acceptance: the v5 catalog stores frozen execution workspace ID, incarnation,
  provenance, and repository link; start is owner-only, atomic, idempotent only
  for the exact active identity, and Git-inert; path resolution fails closed
  before local fallback or checkout for stale/ambiguous bindings. Fast
  conformance constructs cross-workspace authority through MCP, survives reopen,
  proves purge staleness and exact error fields, and leaves no process/database
  residue. Help, schema, exports, skill, and docs agree. No C02 catalog language
  or C04 retry/restart/interruption/replay-failure/contention semantics are added.
- Commands:
  `cargo test --offline --locked --all-targets p04_c01_t08_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance p04_c01_t08_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo fmt --check`;
  `cargo test --offline --locked --all-targets`;
  `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`;
  `cargo build --offline --locked --release --bin surgeist-agent-mcp`;
  `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`;
  `checks/plugin-validation`;
  `git diff --check`.
- Dependency: task-clean T07.
- Intended commit: `fix(authority): persist replayable execution binding`.

## 5. Completion

C01 is accepted only when T01-T08 are each task-clean in order, the plan status
is `complete`, and the final source satisfies the C01 sequence exit without
claiming later recovery or concurrency evidence.

The coordinator runs this exact final command set from the repository root:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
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

Build and scan the complete owned-Rust manifest using the canonical executable
`unsafe` pattern:

```sh
owned_rust="$(git ls-files '*.rs'; git ls-files --others --exclude-standard '*.rs')"
test -n "$owned_rust"
! printf '%s\n' "$owned_rust" | xargs rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'
```

Inspect and classify every textual match if the no-match predicate fails;
comments or policy declarations are not executable unsafe. Any executable match
blocks completion. Record the owned-file manifest, scan result, and match
classification with the final command evidence.

After those commands pass, execute the installed standalone skill's canonical
holistic-review, landing, publication, remote-readback, cleanup, and blocker
contracts for the exact cycle range. The C01 handoff records the reviewed
candidate SHA, task ranges and verdicts, command evidence, public/API/artifact
effects, and authority-remote readback. No C02 cycle plan is written before that
handoff is complete.
