# P04 Server-Owned Hierarchy Implementation Sequence

## 1. Source Integrity

- Specification:
  `plans/specs/p04-server-owned-hierarchy.md`
- Reviewed normalized SHA-256:
  `8f8a328650435298ee41d0e3c3a327e5cac918e30dd849696b171465e2febd74`
- Specification commit:
  `fe035b8af5ec9db0a41e85bbf4c69771c1b114ca`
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
  evidence are exclusively C04 and are not claimed by C01.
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
  catalog/schema/registry meta-tests prove bidirectional coverage; every public
  operation has applicable fast success, rejection, help, annotation, and
  schema evidence; private mutation variants and failpoints cannot be added
  without exhaustive test classification.
- Handoff: publish the clean cycle candidate before C03 and freeze catalog IDs,
  coverage keys, scenario IDs, and the test-owned lifecycle state vocabulary.

### C03 Lifecycle And Authority Matrix

- Owner: `surgeist-agent`
- Specification sections: 7-8, 10-14, 15-16, acceptance 7-16 and 18, and the
  non-recovery lifecycle and operation evidence in acceptance 17 and 26.
- Outcome: an independent lifecycle oracle and generated scenarios prove
  authoring, planning review, immediate task review, dependencies, replanning,
  documents, revisions, generation, Git attribution, verification,
  administration, publication, workspace authority, and cross-workspace
  isolation through the real MCP boundary.
- Prerequisites: clean published C02 and its frozen catalogs and scenario
  language.
- Entry state: the harness foundation is complete, while the full semantic
  operation and transition matrix is not yet linked to independent expected
  state.
- Exit evidence: every normal or invalid non-recovery lifecycle edge, operation
  variant, path kind, stable error, and critical invariant has linked
  deterministic evidence; generated pairwise and bounded model cases reproduce
  by seed; any production defects exposed by that matrix are corrected and
  reviewed within this cycle.
- Handoff: publish the clean cycle candidate before C04 with no uncovered
  non-recovery lifecycle, authority, document, Git, verification,
  administration, or publication row. Restart, interruption, replay-failure,
  lost-response, and contention rows remain explicitly open for C04.

### C04 Recovery And Concurrency Matrix

- Owner: `surgeist-agent`
- Specification sections: 8-10, 12-14, 15-16; the recovery and concurrency
  portions of acceptance 4-6, 9-13, and 15; all of acceptance 14; the restart
  and recovery evidence in acceptance 17; and acceptance 19 and 25.
- Outcome: deterministic exact-retry, restart, interruption, lost-response,
  replay-failure, topology, process-contention, leader-loss, and multi-writer
  scenarios prove atomicity, idempotency, cleanup, cursor isolation, and
  convergence.
- Prerequisites: clean published C03 with the complete ordinary lifecycle and
  authority matrix.
- Entry state: normal and negative semantic coverage is complete, but the full
  persistence and process-failure envelope is not.
- Exit evidence: every exact-retry, restart, interruption, replay-failure,
  lost-response, and contention catalog row is linked; all database-family
  states, transaction interruption points, pre-observation and
  committed-but-unacknowledged
  outcomes, restart/replay invariants, linked-worktree cases, and two-, three-,
  and seventeen-writer outcomes pass with bounded cleanup and no leaked
  process, listener, runtime record, sidecar, or fixture.
- Handoff: publish the clean cycle candidate before C05 with every recovery and
  contention catalog row closed and reproducible failure diagnostics. C05 owns
  tier binding and aggregate execution, not those semantic outcomes.

### C05 Consolidation And Product Closure

- Owner: `surgeist-agent`
- Specification sections: 7, 13.7-19 and acceptance 20-24.
- Outcome: bind the already-reviewed scenario evidence into fast,
  comprehensive, and stress tiers; close compact/JSON parity;
  diagnostics and response bounds; dashboard and realistic agent usability;
  planning reconciliation; static plugin-source consistency; documentation;
  generated outputs; and crate/plugin version authority form one final product.
- Prerequisites: clean published C04 and complete functional, failure, restart,
  and concurrency coverage.
- Entry state: required behavior is proven, while final tier budgets, public
  presentation, repository-wide consistency, and release classification remain
  to be closed.
- Exit evidence: all named test and repository gates aggregate the accepted
  C01-C04 evidence and pass in their documented tiers without redefining its
  semantics; compact output is materially bounded; UI selectors and path-only
  use are deterministic; active planning and immutable legacy evidence are
  reconciled; source, schemas, help, profiles, skills, docs, assets, generated
  plans, Cargo version, and plugin manifest agree; C05 receives clean task and
  holistic review.
- Handoff: publish and read back the final `main` candidate, then return the
  complete leaf candidate evidence. No root pointer promotion is part of this
  initiative.

## 4. Dependency Order

```text
C01 -> C02 -> C03 -> C04 -> C05
```

Each arrow requires the predecessor's task reviews, holistic review, owning
repository gates, publication to authority `main`, remote readback, and
candidate handoff. No later cycle begins from an unreviewed or unpublished
predecessor.

## 5. Completion

The sequence is complete when C05's reviewed candidate is published and remote
readback proves the final source and all required evidence satisfy the reviewed
specification. A later-cycle discovery that invalidates an earlier contract
returns to the smallest owning cycle boundary and receives fresh task and
holistic review; it is never waived or recorded as compatibility behavior.
