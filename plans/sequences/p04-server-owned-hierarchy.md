# P04 Server-Owned Hierarchy Implementation Sequence

## 1. Source Integrity

- Specification:
  `plans/specs/p04-server-owned-hierarchy.md`
- Reviewed normalized SHA-256:
  `0c9fbbd9ec9e5cfe382392f0af6ffb8c6c23bc83fcbc5fdd39dc513727ef8d64`
- Specification commit:
  `a1f7d597d1d4d2f85329f6a6b240ab5768b47758`
- Design-owning and implementation-owning repository:
  `surgeist-agent`
- Initial cycle base:
  `f63c8810082f34f41566e780d6f7c89bbb2cfcd1`

The specification is the sole desired-state authority. The trees under
`plans/P03-coordination-core-correction/` and
`plans/P04-server-owned-hierarchy/` remain immutable legacy evidence and are
not implementation instructions.

## 2. Initiative Boundary

This sequence orders one leaf-repository initiative from the incompatible
storage and MCP cutover through complete conformance evidence. It adds no root
integration, sibling-crate work, plugin installation, compatibility layer,
external dependency, cloud behavior, authentication system, CI, or repository
hook.

The first cycle is intentionally integrated. Publishing a v5 allocation ledger
while retaining an ordinary caller-authored creation path would expose an
invalid intermediate product state. Later cycles may strengthen tests and fix
defects they reveal, but they do not reopen the public hierarchy design.

## 3. Ordered Cycles

### C01 Atomic Hierarchy Cutover

- Owner: `surgeist-agent`
- Specification sections: 5-12, 15-16, 18, acceptance 1-3, 6-13, and 15-16,
  and the v5 implementation portion of acceptance 25. C01 implements the
  receipt and parent-identity storage models required by Sections 6, 9, and 10
  but claims none of their recovery or replay-failure evidence.
- Outcome: one internally coherent v5 server in which canonical repository
  provenance, replayable owner-selected execution binding, allocation cursor,
  immutable history, receipts, strict import, valid-ledger rebuilding, planning
  eligibility, public MCP creation, reads, dashboard selection, and instructions
  all enforce the no-alias server-owned hierarchy.
- Prerequisites: clean reviewed specification revision above; the exact
  `f63c8810082f34f41566e780d6f7c89bbb2cfcd1` source baseline; no implementation
  from the superseded packet accepted without fresh worker evidence.
- Entry state: v4 source still exposes caller-authored ordinary creation and the
  known workspace, revision, parent-replay, bootstrap-review, and task-review
  defects.
- Exit evidence: the compiled v5 schema, exact-family classifier, transactions,
  and valid-ledger projection rebuild satisfy focused source/store tests;
  ordinary creation has one public operation and no explicit-path alias; normal
  first-response allocation, import, cursor, provenance, revision, parent,
  cross-workspace, owner/executor incarnation, purge-staleness, and immediate-
  review behavior passes focused evidence through public MCP without direct
  projection mutation; all C01-changed help, schemas, reads, dashboard behavior,
  profiles, skills, docs, and generated-plan manifest agree. Receipt recovery
  after uncertain acknowledgement, lost-response or exact-retry readback,
  corrupt-ledger and replay-failure cases, concurrent retries, and multi-writer
  evidence are exclusively C19 and are not claimed by C01.
- Handoff: publish the clean cycle candidate before C02 and freeze the final
  public operation and wire schemas as conformance inputs.

### C02 Declarative Harness Foundation

- Owner: `surgeist-agent`
- Specification sections: 7, 12-13.7, 15-16, and acceptance 26.
- Outcome: the production stdio boundary is driven by the closed declarative
  scenario language with typed captures, controls, assertions, deterministic
  diagnostics, independent coverage registry, operation catalog, and private
  interruption catalog.
- Prerequisites: clean published C01; final C01 tool/resource inventory,
  schemas, annotations, stable errors, state model, and runtime boundary.
- Entry state: existing black-box fixtures cover selected paths but do not
  enforce a closed scenario grammar or complete independent catalogs.
- Exit evidence: strict parser and static-analysis rejection families pass;
  historical catalog/schema/registry checks classify both directions but earn no
  credit without execution; every public
  operation has applicable fast success, rejection, help, annotation, and
  schema evidence; private mutation variants and failpoints cannot be added
  without exhaustive test classification.
- Handoff: publish the clean cycle candidate before C03 and freeze catalog IDs,
  coverage keys, scenario IDs, and the test-owned lifecycle state vocabulary.

### C03 Independent Oracle And Canonical Lifecycle

- Owner: `surgeist-agent`
- Specification sections: 7-8, 10-13.6, 15-16, and the ordinary lifecycle
  portions of acceptance 7-13, 17, and 26.
- Outcome: one test-owned lifecycle oracle derives expectations before execution
  and closes the named canonical lifecycle through normalized public readbacks.
- Prerequisites: clean published C02 and its frozen catalogs, scenario language,
  state vocabulary, and public runtime boundary.
- Entry state: declarative execution exists, but expected lifecycle state is not
  yet independent from production results.
- Exit evidence: expectation preparation cannot occur during observation; every
  canonical coordinator, worker, reviewer, correction, invalidation, generation,
  attestation, and publication transition compares raw result and public
  readback before the oracle advances; mutation and administrative-correction
  regressions prove that divergent production state fails.
- Handoff: publish, read back, and hand off the clean C03 cycle candidate before
  C04. Generated cases, dependency topology, and all remaining non-recovery
  matrices stay assigned to their named later cycles.

### C04 Generated Lifecycle Model Cases

- Owner: `surgeist-agent`
- Specification sections: 7-8, 10-13.8, 15-16, and generated lifecycle evidence
  in acceptance 17 and 26.
- Outcome: derive deterministic generated cases from compatible reachable oracle
  tuples and credit coverage only from executed, label-independent receipts.
- Prerequisites: clean published C03 with the reviewed lifecycle oracle and
  canonical public templates.
- Entry state: named lifecycle closure is authoritative, while generated
  compatibility, covering, reproduction, and minimization are absent.
- Exit evidence: authored, compatible, executed, and observed representations
  are distinct; every included and excluded pair is classified; all six axes
  lower through actual requests, pre-states, results, and readbacks; receipt
  derivation rejects ambiguity and label-only credit; covering bounds, exact
  seed/prefix replay, and fresh-prefix minimization are deterministic.
- Handoff: publish before C05 with no dependency-shape axis or narrative witness.

### C05 Replanning And Dependency Topology

- Owner: `surgeist-agent`
- Specification sections: 8, 10, 11 excluding 11.1, 12-16, and dependency and
  pre-submission replanning portions of acceptance 7-13, 17, and 26.
- Outcome: exhaust dependency topology plus candidate proposal, freeze, nesting,
  and proposal-rollback behavior through real public edits and oracle-owned
  readback. C05 makes no planning-review submission by ordinary or administrative
  route and does not create, seed, or claim findings or review evidence.
- Prerequisites: clean published C03 and C04 verdicts plus their reviewed oracle,
  scenario-language, and executed-receipt contracts.
- Entry state: ordinary and generated lifecycle transitions are closed, while
  dependency and replanning authority has no exhaustive real-topology matrix.
- Exit evidence: all topology and invalid-graph cases execute exact successful
  or rejected edits and normalized readiness/no-effect readbacks; candidate
  proposal, freeze, nesting, and proposal rollback close without a planning-
  review submission. Its historical artifact has 28 product rows plus four
  coordination/audit rows later found ineligible for behavioral credit.
- Handoff: published source freezes the 28 product behaviors for kernel
  characterization; all submission-dependent rows remain open.

### C06 Case-Lifecycle Kernel Foundation

- Owner: `surgeist-agent`
- Specification sections: 13.9-16 and acceptance 28-30, 33-34.
- Outcome: one consuming test-only lifecycle owns preparation, execution, comparison, cleanup, authoritative receipts, and coverage admission.
- Prerequisites and entry: clean published C05; duplicate receipt paths exist and integration tests include private production modules.
- Exit evidence: behavior rejects absent/late intent, missing correction readback, skipped phases, forged/duplicate/residue receipts, and driver-owned credit; shared integration uses only public surfaces.
- Handoff: publish the sealed kernel phase/API vocabulary before suite cutover.

### C07 C05 Behavioral Kernel Cutover

- Owner: `surgeist-agent`
- Specification sections: 13.9-16 and acceptance 29-31, 33, and 35.
- Outcome: migrate C05's 28 product cases to ordinary or justified exceptional kernel execution and retire four executable coordination/audit rows.
- Prerequisites and entry: clean published C06; legacy semantic routing, runner inventory, receipt/coverage authority, and 32-row report remain.
- Exit evidence: 28 receipts preserve results, readbacks, interruption, and cleanup; one stable report reproduces; active tests consume only test-owned definitions; `COV-01..04`, planning artifacts, and planning-state tests earn no credit.
- Handoff: publish before generated migration with C05 duplicate authorities gone.

### C08 Generated Lifecycle Kernel Migration

- Owner: `surgeist-agent`
- Specification sections: 13.8-16 and acceptance 28-29, 32-33.
- Outcome: route compatible generated lifecycle cases through the kernel while retaining independent expectation, deterministic generation, replay, and minimization.
- Prerequisites and entry: clean published C07; generated cases own parallel receipt/coverage types and touched tests include source proxies.
- Exit evidence: only executed cleanup-closed receipts earn credit; every axis mutates actual semantic evidence; dual construction and touched source proxies are absent.
- Handoff: publish before the remaining registry and tier cutover.

### C09 Scenario Registry And Tier Consolidation

- Owner: `surgeist-agent`
- Specification sections: 13.1-13.7, 13.9-16 and acceptance 28-30, 32-36.
- Outcome: migrate checked-in scenarios and overlays, derive tiers/audit from the kernel, and retire parallel dispatch authorities.
- Prerequisites and entry: clean published C08; checked-in and imperative paths still bypass the common lifecycle.
- Exit evidence: every case is ordinary or justified exceptional; tiers audit actual receipts; every test created or materially changed in C06-C09 complies with Section 13.10; every remaining file/assertion family is inventoried with classification, disposition, owning consumer boundary, and focused command.
- Handoff: publish before C10 only with one conformance authority and the complete deferred-test inventory.

### C10 Structured Planning-Review Reports And Evidence

- Owner: `surgeist-agent`
- Specification sections: 7, 9-16, and structured planning-review report
  evidence in acceptance 17, 20-23, 26, and 27.
- Outcome: extend the existing `coordinator_submit` schema with the closed
  planning-review report, persist findings/evidence and its replayable receipt
  atomically with assignment/reservation/lifecycle state, expose bounded as-of
  status pages and compact parity, and close superseded-evidence invalidation
  through real public stdio.
- Prerequisites: clean published C09 with its kernel-backed topology and
  pre-submission candidate evidence, stable graph/candidate vocabulary, and the
  reviewed structured-report specification revision.
- Entry state: no public call can create planning findings or review evidence;
  returned/accepted planning-review submissions, their reconciliation, and their
  restart/rollback cases remain open rather than receiving private-seed credit.
- Exit evidence: clean and changes-requested reports, every bound/ordering/error
  family, exact and changed retry, lost-response replay, rollback, resolution,
  retained-revision blocking, selective finding/evidence invalidation, scoped
  as-of page walking, full/summary parity, workspace/project isolation, and all
  17 deferred cases (`RPL-04..07`, `REC-01..09`, `RES-01`, `RES-02`, `RES-04`,
  and `RES-05`) close against independent public readback; direct store seeding
  receives no public credit.
- Handoff: publish before C11 with the report/result/status schemas, receipt and
  event vocabulary, identity and pagination rules, and REC-09 evidence frozen.

### C11 Documents Revisions Search And Snapshots

- Owner: `surgeist-agent`
- Specification sections: 7, 11-14, 15-16, and document evidence in acceptance
  15-18 and 26.
- Outcome: prove document ownership, numbering, immutable revisions, search,
  pagination, snapshots, and orphan prevention through the public boundary.
- Prerequisites: clean published C10 with stable lifecycle, review-evidence,
  target, and dependency state vocabulary.
- Entry state: lifecycle documents support canonical scenarios, but the complete
  document operation and historical-read matrix is open.
- Exit evidence: all document kinds, path kinds, formats, revision branches,
  search/page boundaries, snapshot invariants, conflicts, and stable errors have
  linked normalized evidence with no projection mutation or orphaned history.
- Handoff: publish before C12 with generation and drift deliberately still open.

### C12 Generated Plans And Drift

- Owner: `surgeist-agent`
- Specification sections: 11-14, 16-18, and generation evidence in acceptance
  15-18, 20, and 26.
- Outcome: prove deterministic generated-plan manifests, authority, versioning,
  drift classification, regeneration, and stale-output rejection.
- Prerequisites: clean published C11 and its complete immutable document model.
- Entry state: document source is authoritative, while generated output and
  source-to-output drift closure are incomplete.
- Exit evidence: equal normalized source produces equal manifests and bytes;
  source change, stale revision, missing output, conflicting output, and orphan
  cases classify deterministically; regeneration and readback preserve source
  authority and reject unreviewed or cross-workspace substitution.
- Handoff: publish before C13 with generated artifacts and drift rows closed.

### C13 Workspace And Target Authority

- Owner: `surgeist-agent`
- Specification sections: 5-10, 12-14, 15-16, and workspace/target evidence in
  acceptance 6-13, 17, and 26.
- Outcome: prove canonical workspace, repository provenance, exact target
  identity, owner-selected execution binding, generations, and isolation.
- Prerequisites: clean published C12 and stable lifecycle/document/generation
  readbacks.
- Entry state: canonical scenarios contain authority checks, but the complete
  same-path, wrong-workspace, wrong-key, stale-generation, and provenance matrix
  is not independently closed.
- Exit evidence: every path kind and applicable operation uses canonical IDs and
  exact assignment authority; cross-workspace, linked-worktree, equal-display,
  stale-incarnation, wrong-key, and owner/executor cases produce exact effects or
  no-effect readbacks without label authority.
- Handoff: publish before C14 with ordinary workspace and target rows closed.

### C14 Administration Import Purge And Corrections

- Owner: `surgeist-agent`
- Specification sections: 5-14, 15-16, and administrative evidence in acceptance
  2-13, 17-18, and 26.
- Outcome: close strict import, purge, correction, invalidation, rebuild, and
  administrative mutation authority without bypassing public readback.
- Prerequisites: clean published C13 and its closed workspace/target authority.
- Entry state: administrative calls support canonical setup, but their complete
  success, rejection, no-effect, and successor-state matrix is open.
- Exit evidence: import families, purge scopes, correction operations, invalid
  manifests, stale authority, rebuild boundaries, and post-mutation eligibility
  all compare exact public result and normalized readback before oracle advance;
  every destructive fixture remains bounded and test-owned.
- Handoff: publish before C15 with administrative rows closed.

### C15 Git Attribution And Topology

- Owner: `surgeist-agent`
- Specification sections: 10, 12-16, and Git evidence in acceptance 13, 17-18,
  and 26.
- Outcome: prove direct and recursive Git attribution, accepted-range authority,
  topology classification, timestamp normalization, and stable failure behavior.
- Prerequisites: clean published C14 and immutable accepted lifecycle revisions.
- Entry state: Git metadata is used by the product, while exhaustive repository,
  worktree, range, ancestry, and attribution evidence remains open.
- Exit evidence: clean, dirty, absent, unborn, detached, linked-worktree,
  descendant, divergent, malformed-range, missing-object, and recursive cases
  return deterministic normalized evidence tied to accepted revisions and exact
  public errors.
- Handoff: publish before C16 with Git semantics closed, excluding recovery races.

### C16 Verification Policy And Providers

- Owner: `surgeist-agent`
- Specification sections: 7, 12-16, 18-19, and verification evidence in
  acceptance 17-18, 20-24, and 26.
- Outcome: prove verification policy, provider inventory, command/result
  normalization, evidence attachment, and lifecycle eligibility consequences.
- Prerequisites: clean published C15 and authoritative accepted Git ranges.
- Entry state: repository gates exist, while public verification operations and
  provider/state combinations lack complete independent matrix evidence.
- Exit evidence: every provider, policy branch, result class, applicable target,
  evidence state, stale result, malformed request, and unavailable-provider case
  has stable normalized closure; only qualifying immutable evidence advances
  eligibility.
- Handoff: publish before C17 with verification semantics closed.

### C17 Publication And Attestation

- Owner: `surgeist-agent`
- Specification sections: 8-14, 16-18, and publication evidence in acceptance
  13, 17-18, and 26.
- Outcome: close non-recovery generation, attestation, publication assignments,
  rejection paths, final status, and immutable publication authority.
- Prerequisites: clean published C16 with closed documents, generated plans,
  Git evidence, and verification eligibility.
- Entry state: canonical publication succeeds, while the complete public
  operation, authority, ordering, and no-effect matrix remains open.
- Exit evidence: all four publication assignments, retries before observation,
  stale/wrong authority, missing prerequisites, wrong order, duplicate calls,
  attestation mismatch, and final-status readbacks close against the oracle;
  recovery and uncertain-acknowledgement cases remain assigned to C19.
- Handoff: publish before C18 with ordinary publication rows closed.

### C18 Ordinary Matrix Closure And Recovery Handoff

- Owner: `surgeist-agent`
- Specification sections: 7, 12-14, 16-19, and the remaining non-recovery
  portions of acceptance 17-18 and 20-26.
- Outcome: reconcile the independent operation and coverage catalogs against the
  accepted C03-C17 evidence and close every remaining ordinary semantic row.
- Prerequisites: clean published C17 and all preceding ordinary matrix verdicts.
- Entry state: each semantic domain is reviewed, while cross-domain catalog
  linkage, bounded diagnostics, and the exact recovery handoff remain open.
- Exit evidence: receipt-backed catalog audit rejects orphaned, duplicated,
  summary-only, or uncovered ordinary obligations; deterministic
  diagnostics and response bounds hold; every still-open row is classified as
  recovery, interruption, replay failure, lost response, or contention with an
  exact C19 owner and fixture prerequisite.
- Handoff: publish before C19 with a closed ordinary matrix and typed recovery
  inventory, without prematurely binding final execution tiers.

### C19 Recovery And Concurrency Matrix

- Owner: `surgeist-agent`
- Specification sections: 8-10, 12-16; the recovery and concurrency portions of
  acceptance 4-6, 9-15, 17, 19, and 25.
- Outcome: deterministic exact-retry, restart, interruption, lost-response,
  replay-failure, process-contention, leader-loss, and multi-writer scenarios
  prove atomicity, idempotency, cleanup, cursor isolation, and convergence.
- Prerequisites: clean published C18 and its typed recovery inventory.
- Entry state: ordinary semantic coverage is complete, while the persistence and
  process-failure envelope remains open.
- Exit evidence: every recovery and contention row is linked; all database-family
  states, transaction interruption points, pre-observation and committed-but-
  unacknowledged outcomes, restart/replay invariants, linked-worktree cases, and
  two-, three-, and seventeen-writer outcomes pass with bounded cleanup and no
  leaked process, listener, runtime record, sidecar, or fixture.
- Handoff: publish before C20 with every recovery row closed and reproducible.

### C20 Consolidation And Product Closure

- Owner: `surgeist-agent`
- Specification sections: 7, 13.7-19 and acceptance 20-24.
- Outcome: bind the already-reviewed evidence into fast, comprehensive, and
  stress tiers; close compact/JSON parity, dashboard and realistic agent
  usability, planning reconciliation, plugin-source consistency, documentation,
  generated outputs, and crate/plugin version authority as one final product.
- Prerequisites: clean published C19 and complete ordinary, recovery, and
  concurrency evidence.
- Entry state: required behavior is proven, while final tier budgets, public
  presentation, repository-wide consistency, and release classification remain
  to be closed.
- Exit evidence: all named test and repository gates aggregate the accepted
  C01-C19 evidence without redefining it; compact output is materially bounded;
  UI selectors and path-only use are deterministic; planning, source, schemas,
  help, profiles, skills, docs, assets, generated plans, Cargo version, and
  plugin manifest agree; C20 receives clean task and holistic review.
- Handoff: publish and read back the final `main` candidate, then return the
  complete leaf candidate evidence. No root pointer promotion is in scope.

## 4. Dependency Order

```text
C01 -> C02 -> C03 -> C04 -> C05 -> C06 -> C07 -> C08 -> C09 -> C10
     -> C11 -> C12 -> C13 -> C14 -> C15 -> C16 -> C17 -> C18 -> C19 -> C20
```

Each arrow requires the predecessor's task reviews, holistic review, owning
repository gates, publication to authority `main`, remote readback, and
candidate handoff. No later cycle begins from an unreviewed or unpublished
predecessor.

## 5. Completion

The sequence is complete when C20's reviewed candidate is published and remote
readback proves the final source and all required evidence satisfy the reviewed
specification. A later-cycle discovery that invalidates an earlier contract
returns to the smallest owning cycle boundary and receives fresh task and
holistic review; it is never waived or recorded as compatibility behavior.
