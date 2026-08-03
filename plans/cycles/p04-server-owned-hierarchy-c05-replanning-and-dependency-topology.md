# P04 C05 Replanning And Dependency Topology

## 1. Header

- Cycle ID: `C05`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `e6f8f4851717615f40efd8254289a152df97f078`
- Reviewed specification: `plans/specs/p04-server-owned-hierarchy.md`
- Specification revision: `32fc3f86bc647bcbc97e4ab4c4680b1e39d806cd524738769ff91898a2903f9b`
- Specification commit: `5d8fdeb415e9b5645309cab5d53f7478e38ac4f7`
- Applicable specification sections: 8, 10-14, 15-16, and dependency,
  replanning, lifecycle, restart, and catalog evidence in acceptance 7-13, 17,
  and 26. Structured planning-review reports in Section 11.1 and acceptance 27
  are excluded and owned by C06.
- Reviewed sequence: `plans/sequences/p04-server-owned-hierarchy.md`
- Sequence revision: `d3d0beafd5f964459a7d9deffd8e13d47598d04ca5b6bf27656f9ccbe41b465a`
- Sequence commit: `f4f560b1a5c2e66d9f1d167503e632ba1824be0e`
- Sequence entry: `C05 Replanning And Dependency Topology`
- Bounded outcome: execute the closed dependency graph and active-replanning
  matrix through real public edits, normalized public readbacks, and a
  test-owned oracle; reject invalid graphs without effect; and prove promotion
  preserves, invalidates, releases, and reseeds exactly the derived closure.

## 2. Boundary

C04 is published and remotely verified at the cycle base. Its reviewed oracle,
schema-v1 scenario language, ordinary stdio runner, executed-receipt authority,
and label-independent readback rules are immutable inputs. C05 does not add a
dependency axis to generated lifecycle cases and does not reinterpret C04
receipts.

C05 owns only dependency topology and active replanning:

```text
AuthoredTopologyRow -> ValidatedTopologyCase -> OracleDependencyGraph
  -> PublicTopologyProgram -> ExecutedTopologyReceipt
  -> ObservedTopologyClosure

AcceptedPlanningBasis -> CandidatePlanningBasis -> PlanningReviewDecision
  -> DerivedReconciliation -> ObservedReplanningClosure
```

The test-owned graph/oracle defines expected edges, readiness, eligible action,
candidate basis, invalidation closure, preservation set, released reservation,
replacement generation, and no-effect state before transport. Production
results and status output are observations only. An expectation is prepared
before the request executes; observation rejects an absent prepared intent.

The following remain outside C05:

- structured planning-review reports, findings/evidence, and `REC-09` owned by
  C06;
- document revision/search/snapshot matrices owned by C07 and generated-plan
  and drift behavior owned by C08;
- workspace/target, administration, Git, verification, publication-recovery,
  performance, and concurrency matrices owned by C09-C15;
- schema-v1 grammar expansion, operation inventory changes, or a second runner;
- root facade, adapters, API artifacts, gitlinks, and sibling repositories; and
- detailed C06 planning before C05 publication and remote readback.

Existing focused production tests are supporting evidence, not substitutes for
independent public execution. Direct Turso mutation may construct a bounded
failure injection only in private interruption tests; it cannot create topology
or certify a public effect.

## 3. Impacts And Fixed Decisions

- Public API: no signature, tool/resource inventory, schema, or annotation
  change. Correcting a divergent dependency error mapping or graph validation is
  an internal behavioral fix to the existing `coordinator_edit` contract.
- Error contract: self, cyclic, unknown, non-task, cross-project, ineligible-
  state, and candidate-frozen dependency edits return
  `coordination_rejected`, not `corrupt_ledger`; stale generation returns
  retryable `stale_generation` with exact expected/observed values. Every
  rejection has a full normalized no-effect readback.
- Duplicate contract: duplicate/repeated add and absent remove are successful
  set operations. Stored/read edges are unique and canonical; lifecycle and
  allocation state advance only as already specified by the accepted operation.
- Graph contract: an edge `target -> prerequisite` is valid only between two
  distinct current implementation tasks in the same project and only when the
  resulting graph is acyclic. Validation uses the complete proposed batch and
  current graph before one event is appended.
- Readiness contract: a dependent becomes eligible only after every prerequisite
  implementation and immediate task review are accepted. Multiple eligible
  actions use existing lifecycle precedence and numeric path order.
- Replanning contract: one candidate freezes mutable accepted work until its
  review returns or accepts. Rejection preserves the accepted basis and returns
  deterministic authoring. Acceptance derives one atomic preservation,
  invalidation, reservation-release, and reseeding set. C05 neither creates nor
  claims findings or review evidence.
- Dependencies/features/MSRV: no new dependency, feature, build target, external
  software, network acquisition, lockfile change, or MSRV change.
- Generated artifacts: none. The companion TSV is reviewed authored planning
  data, not generated source or a reusable workflow gate.
- Safety: no Surgeist-owned unsafe and no weakening lint attribute.

## 4. Companion Matrix Authority

The cycle-owned organizational supplement is
`plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv`,
SHA-256
`00ebd4cf6977e49c6b9c3c08ce18dc9884b476c824d384538e08879b2d6cbfa0`.
It contains one header plus 48 case rows: T03 owns 10, T04 owns 14, T05 owns 7,
T06 owns 8, T07 owns 5, and T08 owns 4. T01 and T02 build their shared authority.

The Markdown cycle plan remains the sole task, command, review, landing, and
handoff authority. The TSV owns only exact case IDs and their task/family,
graph-or-transition, request, precondition, expected result, and required
readback mapping. Its parser must require:

1. exact UTF-8/LF bytes, one header, eight nonempty columns, and one final
   newline;
2. unique case IDs in canonical task/family block order `TOP-01..TOP-10`,
   `NEG-01..NEG-14`, `RPL-01..RPL-07`, `REC-01..REC-08`, `RES-01..RES-05`,
   then `COV-01..COV-04`, with ascending numeric suffixes inside each block;
3. an owner in T03-T08 and the exact per-task counts above;
4. closed result tokens `success`, `coordination_rejected`,
   `stale_generation`, `authorization_denied`, or `retryable backend failure`;
5. no undeclared row, narrative-only witness, wildcard, fallback, skipped case,
   or implementation-derived expectation; and
6. exact matrix digest agreement in the planning-index meta-test.

Any semantic TSV edit requires a plan digest update and fresh cycle-plan review.
A production test report may link a row to executed receipts; it cannot rewrite
or dynamically widen the row.

## 5. Tasks

Every T01-T08 task runs its task-specific commands plus this exact task gate:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
git diff --check
git fsck --full
```

### T01 Freeze The Typed Matrix And Independent Graph Oracle

- Task ID: `P04-I01-S02-C05-T01`
- Files/area: companion TSV;
  `tests/conformance/dependency_replanning_matrix.rs` and focused tests;
  `tests/conformance/mod.rs` only for module registration.
- Outcome: parse the fixed matrix into closed case/family/result types and add a
  test-owned `OracleDependencyGraph` with task identities, canonical edges,
  implementation/review states, readiness, eligible ordering, and fallible
  proposed-batch validation. Expected results and successors are derived from
  the authored row plus oracle pre-state before any production call.
- RED evidence: focused tests fail for the absent parser/oracle; header, column,
  order, duplicate ID, owner/count, result token, missing family, self/cycle,
  unknown/non-task/cross-project, duplicate-set, and source-order mutations each
  fail closed.
- Acceptance: all 48 rows parse once; the six owning-task counts and five result
  tokens are exact; graph equality is order-independent; batch validation is
  atomic; readiness requires accepted immediate reviews; the model imports no
  production lifecycle semantics and starts no process.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t01_ -- --nocapture`.
- Dependency: reviewed C05 plan and companion digest.
- Intended commit: `test(conformance): freeze dependency replanning matrix`.

### T02 Build Public Programs And Prepared Observation Closure

- Task ID: `P04-I01-S02-C05-T02`
- Files/area: new test-owned dependency/replanning program, receipt, observation,
  and focused-test modules; schema-v1 scenario fixtures only when existing
  declared steps can express the exact program; no grammar expansion.
- Outcome: lower each matrix case into a fresh bounded fixture using only
  existing public calls (`coordinator_edit`, publish, next/prompt/verify/submit,
  correction, status, and administration only where the row owns it). Capture
  exact task paths, generations, context keys, snapshots, assignments, and
  public pre-state. `prepare` installs one typed pending expectation before
  transport; `observe` rejects absence, mismatch, reuse, or a second commit.
- RED evidence: missing capability, operation, capture, full status readback,
  prepared intent, exact client/target, result envelope, or cleanup fails before
  receipt credit. Calling observation without preparation is a named regression.
- Acceptance: every row has one validated public program and normalized
  readback owner; no program uses direct store edits or labels as authority;
  success and rejection receipts commit the oracle only after exact result and
  effect/no-effect readback; no program creates or claims findings/review
  evidence; fixtures leave no process or database residue.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t02_ -- --nocapture`.
- Dependency: task-clean T01.
- Intended commit: `test(conformance): build dependency replanning programs`.

### T03 Execute Valid Topology And Readiness Cases

- Task ID: `P04-I01-S02-C05-T03`
- Files/area: dependency/replanning runner and focused tests; existing scenario
  executor/fixture helpers only for narrow reusable execution support.
- Outcome: execute TOP-01 through TOP-10 over fresh real stdio stores. Prove
  no-dependency, chain, transitive chain, fan-in, fan-out, independent branches,
  add/remove, dependency ordering, and eligible-action ordering with exact
  public status after every edit and accepted immediate review.
- RED evidence: each row first fails on absent execution evidence; mutations of
  an edge, task review, ordering, generation, cursor, or readiness readback fail
  the oracle comparison; a result-only success cannot close a row.
- Acceptance: all ten rows produce one authoritative receipt; every edge and
  readiness transition matches the prepared oracle; dependents remain blocked
  through implementation completion until immediate review acceptance; numeric
  selection and sorted dependency readback are byte-stable.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t03_ -- --nocapture`;
  `SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`.
- Dependency: task-clean T02.
- Intended commit: `test(conformance): execute dependency topology matrix`.

### T04 Reject Invalid Graphs And Close Error Mapping

- Task ID: `P04-I01-S02-C05-T04`
- Files/area: NEG-01 through NEG-14 tests and public programs;
  `src/coordination/lifecycle.rs`, `command_boundary.rs`, `mcp.rs`, or owned
  semantic error types only when RED proves current production divergence.
- Outcome: preserve successful set semantics for duplicate/repeated add and
  absent remove; validate the complete resulting graph before mutation; reject
  self, short/long cycle, unknown, non-task, cross-project, stale-generation,
  ineligible-state, and candidate-frozen edits with the exact Section 3 error
  classes and normalized no-effect readback.
- RED evidence: independent public cases reproduce missing target/cycle checks,
  any `corrupt_ledger` classification of authored input, missing stale generation
  fields, partial batch write in either document/dependency failure ordering,
  duplicate edge, or effect on a rejected request.
- Acceptance: all fourteen rows close; graph validation is source-order invariant
  and bounded by current task/edge inventories; one `coordinator_edit` request is
  atomic across document and dependency mutations. Valid-document/invalid-edge
  and invalid-document/valid-edge batches both reject with unchanged document,
  graph, readiness, lifecycle revision, and allocation cursor. Replay accepts
  successful events and rejects corrupted persisted graphs; no public schema or
  tool inventory changes.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t04_ -- --nocapture`;
  `SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`.
- Dependency: task-clean T03.
- Intended commit: `fix(coordination): validate dependency graph edits`.

### T05 Close Proposal Review Rejection And Return

- Task ID: `P04-I01-S02-C05-T05`
- Files/area: RPL-01 through RPL-07 programs, oracle transitions, receipts, and
  focused tests; production lifecycle code only for a proven divergence.
- Outcome: publish one replacement snapshot during implementation, freeze
  accepted mutations, reject nesting, exercise planning-review rejection,
  return/reseed the replacement author and reviewer, then publish and reserve a
  corrected candidate. Preserve the accepted basis until acceptance.
- RED evidence: each missing transition or readback fails; mutations that leave
  residue during candidate freeze, rejection that changes accepted basis, stale
  retry that advances incorrectly, or nested publication that replaces the
  active candidate are detected.
- Acceptance: seven rows close through public stdio; candidate basis, interrupted
  stage, review/author assignment, generation, context key, lifecycle revision,
  accepted basis, and allocation cursor match the oracle after every result;
  returned and restarted planning select deterministically.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t05_ -- --nocapture`;
  `SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`.
- Dependency: task-clean T04.
- Intended commit: `test(conformance): close active replanning returns`.

### T06 Prove Atomic Promotion Reconciliation

- Task ID: `P04-I01-S02-C05-T06`
- Files/area: REC-01 through REC-08 oracle/reconciliation programs, receipt and
  observation tests; narrow lifecycle fixes only for demonstrated divergence.
- Outcome: accept corrected candidates and independently derive preserved,
  invalidated, released, removed, added, and replacement sets from old/new
  snapshots plus graph closure. Exercise direct, ancestor, and transitive
  dependency changes with active and accepted work.
- RED evidence: omitted/extra closure member, over-invalidation of an independent
  branch, retained superseded assignment, lost reservation, copied generation,
  noncanonical order, or old-key acceptance fails before credit.
- Acceptance: all eight rows close; promotion is one atomic public effect;
  preserved actions keep identity/generation, replacements receive the next
  generation, invalidated assignments are unusable, reservations release only
  inside the closure, and added/removed tasks seed or disappear exactly once.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t06_ -- --nocapture`;
  `SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`.
- Dependency: task-clean T05.
- Intended commit: `test(conformance): prove replanning reconciliation`.

### T07 Close Replay Rollback And Process Resumption

- Task ID: `P04-I01-S02-C05-T07`
- Files/area: RES-01 through RES-05; private interruption tests, stdio restart
  programs, projection rebuild assertions, and cleanup checks.
- Outcome: rebuild returned and accepted planning states byte-for-byte; prove
  proposal and promotion pre-commit failures roll back without residue; restart
  a retained store and continue the same returned/corrected candidate through
  public stdio with identical next action and readback.
- RED evidence: tampered event closure, partial reservation release, candidate
  residue after forced failure, changed post-rebuild bytes, fresh
  generation after restart, leaked process, or retained fixture fails.
- Acceptance: all five rows close; interruption uses existing cataloged mutation
  procedures and bounded fixture-owned failure injection; rebuild never consults
  live Git for semantic authority; restarted execution matches uninterrupted
  oracle state and cleanup reports zero live processes.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t07_ -- --nocapture`;
  `SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`.
- Dependency: task-clean T06.
- Intended commit: `test(conformance): close replanning resumption`.

### T08 Close Coverage Registry Documentation And C06 Handoff

- Task ID: `P04-I01-S02-C05-T08`
- Files/area: COV-01 through COV-04, coverage/operation/scenario registries,
  stable reports, `README.md`, `docs/conformance.md`, and `plans/README.md`.
- Outcome: link all 48 rows to executed receipt or exact negative/no-effect
  evidence, register one comprehensive imperative overlay without replacing
  mandatory fast rows, document the exact row/rerun contract, remove stale C05
  planning language, and freeze C06 inputs without creating its detailed plan.
- RED evidence: duplicate/missing/unowned/unexecuted row, report ordering drift,
  receipt-free credit, comprehensive evidence satisfying fast-only rows, stale
  matrix digest/count, undocumented rerun, or premature C06 plan fails.
- Acceptance: coverage is bidirectional and byte-stable; every row has one owner
  and evidence link; registry/tier/catalog/docs/index agree; the report states
  topology and replanning closure without claiming later matrices; C06 handoff
  freezes public scenario, graph, snapshot, reconciliation, and receipt types
  while naming the structured report writer and `REC-09` as deferred C06 work.
- Commands:
  `cargo test --offline --locked --test mcp_conformance p04_c05_t08_ -- --nocapture`;
  `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`;
  `cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture`;
  `cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture`.
- Dependency: task-clean T07.
- Intended commit: `test(conformance): close dependency replanning coverage`.

## 6. Execution And Review Order

1. The coordinator makes only planning/status commits and keeps canonical
   `main`; no task branch or worktree is created.
2. T01-T05 are implemented. Reopen T01 for an append-only correction proving the
   new digest, 48-row total, and T06 count of eight; then reopen T02 for an
   append-only correction removing `REC-09` and finding/evidence obligations.
   Each uses a fresh zero-history worker, reruns acceptance, and receives a fresh
   task review over its complete original-plus-correction ordered range.
3. The coordinator independently checks the committed span and acceptance.
4. A different fresh zero-history `surgeist-task-reviewer` reviews the complete
   ordered task range. Findings return to a fresh worker and append a fix span.
5. T03-T05 retain their clean verdicts because their contracts are unchanged.
   T06 starts only after both correction ranges are clean; T06-T08 then execute
   strictly. Status changes are separate coordinator commits outside task ranges.
6. After all tasks are clean, set this plan `complete`, run final commands, obtain
   one fresh exact-range holistic review, rerun final main gates, publish by
   proven fast-forward CAS, and read back remote main before C06 planning.

Workers must inspect current source before RED, preserve unrelated changes, use
`apply_patch`, keep Cargo offline/locked, acquire nothing externally, introduce
no unsafe, and commit only their owned logical change. Reviewers remain
read-only and use current planning revisions plus exact ordered ranges.

## 7. Completion

C05 is complete only when all 48 matrix rows are closed through independent
prepared expectations, real public execution, exact normalized result and
readback, and stable receipt/coverage evidence; every T01-T08 review and the exact
cycle holistic review are clean; no active fixture/process/resource remains;
and the immutable candidate is published and remotely read back on `main`.

Run this exact final command set:

```sh
cargo fmt --check
cargo test --offline --locked --test mcp_conformance p04_c05_ -- --nocapture
cargo test --offline --locked --test mcp_conformance p04_c04_ -- --nocapture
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

Record the exact owned-file manifest, scan result, and classification of every
textual match. Any executable match blocks completion.

The handoff freezes the matrix digest and case IDs, typed graph/oracle and public
program vocabulary, exact dependency error/readiness semantics, accepted versus
candidate basis, reconciliation receipt/report shapes, rerun command, task and
holistic verdicts, candidate SHA, remote readback SHA, and C06's structured
review-report writer plus deferred `REC-09`. No C06 cycle plan is written before
this handoff is complete.
