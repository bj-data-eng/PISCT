# P08 Extensible Hierarchy And Issue Tracking Implementation Sequence

## Authority

- Owning repository: `surgeist-agent`
- Initiative baseline: `main` at
  `426f058c9e98a358217875a3a459d553909a2829`
- Reviewed specification:
  `plans/specs/p08-extensible-hierarchy-and-issue-tracking.md`
- Reviewed specification commit:
  `d7661766bf0406561a9fcac8bba68e4504e31303`
- Reviewed specification normalized SHA-256:
  `6d5306547a7de47185e1daa48c26b3f433895f99400b11309186a514759dbf04`
- Initiative boundary: leaf-owned hierarchy reauthoring, first-class issue
  tracking, persistence/replay, MCP contracts, dashboard presentation,
  conformance, and bundled guidance. Root integration is excluded.

## Ordering rationale

Both outcomes require one canonical v7 persistence foundation. The exact schema
and v5/v6 migration chain land first so later lifecycle and issue events never
target a provisional catalog. After C01, delivery splits into two independent
branches. The parent-reopening branch proceeds through C02 and C03: first
establish completion/session/replay state, then close scoped additive authoring,
replacement review, reconciliation, and the public operation. In parallel, C04
uses the published C01 issue ledger/cursor foundation without depending on or
coupling issue state to lifecycle. C05 is the explicit join: it receives the
exact clean C03 and C04 candidates, owns their reconciliation into one verified
leaf source, and then integrates both outcomes into the dashboard, raw MCP
contract, documentation, plugin metadata, and coordinator guidance.

## P08-C01. Canonical v7 persistence foundation

- Owning repository: `surgeist-agent`
- Specification sections: P08-S01 through P08-S04 for ownership and current
  evidence; persistence rows and identities in P08-S06, P08-S11, and P08-S14;
  P08-S15; applicable impacts in P08-S20; acceptance clauses 3, 4, and 6 in
  P08-S21.
- Prerequisites: the exact clean specification revision above; repository
  `main` equals the authority tracking ref at cycle start.
- Entry state: canonical v6 is current, opening supports only exact v5-to-v6,
  and no reauthoring or issue relations/cursors/receipts exist.
- Bounded outcome: canonical v7 contains the exact reauthoring and issue
  current/history/receipt relations, fresh databases initialize v7, exact v6
  and v5 migrate atomically through the compiled chain, zero issue cursors are
  deterministic, partial/unknown families fail closed, and storage
  responsibilities have focused module boundaries ready for later events.
- Exit evidence: fresh, v6, v5, concurrent, interrupted, lost-acknowledgement,
  rollback, row-preservation, cursor-zero, exact-catalog, trigger/index, purge,
  and corrupt-family behavior is observable through production database-family
  and store opening; applicable repository checks pass.
- Handoff: publish the clean C01 candidate and provide its verified remote SHA,
  v7 identity/digest, exact migration bases, reauthoring projection contracts
  to C02, and issue relation/cursor contracts to the independent C04 branch.

## P08-C02. Parent completion and reauthoring session state

- Owning repository: `surgeist-agent`
- Specification sections: P08-S01 parent outcome; P08-S02 lifecycle non-goals;
  P08-S03 through P08-S06; P08-S10; P08-S14; parent rows in P08-S17;
  P08-S18; P08-S19.1; applicable P08-S20; P08-S21 clauses 1 through 3.
- Prerequisites: P08-C01 is published and remotely verified with the exact v7
  reauthoring projections and migration contract available.
- Entry state: completion is project-wide, `complete` is terminal, no parent
  generation/session exists, and no replayable transition can pause a later
  project stage for scoped authoring.
- Bounded outcome: the lifecycle derives completion for P/I/S/C from current
  accepted evidence; v7 persists/replays one project-exclusive parent session;
  opening, author checkout, active-session readback, checked-out/blocked
  exclusion, full author return, created-entity retirement, and exact prior-stage
  restoration are atomic and deterministic; parent-scoped author authority is
  modeled internally without yet exposing an incomplete public tool.
- Exit evidence: every parent-kind completion boundary, incomplete/archived/task
  rejection, sibling-later-stage pause, generation/retry definitions, author
  return, retirement/non-reuse, restart, rebuild, interruption, and corruption
  behavior is observable through production store/lifecycle boundaries;
  applicable repository checks pass.
- Handoff: publish the clean C02 candidate and provide its verified remote SHA,
  completion predicate/readback model, session event vocabulary, and replay
  evidence to C03.

## P08-C03. Scoped additive reauthoring and resumed closure

- Owning repository: `surgeist-agent`
- Specification sections: P08-S01 parent outcome; P08-S02 through P08-S10;
  reauthoring persistence in P08-S14; P08-S16 guidance facts; P08-S17.3;
  P08-S18; P08-S19.1 and P08-S19.3; applicable P08-S20; P08-S21 clauses 1
  through 3 and 7 through 9.
- Prerequisites: P08-C02 is published and remotely verified with parent
  completion and internal session state available.
- Entry state: parent sessions can be represented and returned, but agents
  cannot invoke a public reopen or carry an additive branch through candidate
  publication, structured planning review, selective reconciliation, resumed
  implementation, repeated affected reviews, generation, and publication.
- Bounded outcome: `coordinator_reopen`, additive `reauthoring` stage/status,
  parent-scoped prompt/creation context, session-created hierarchy authority,
  complete-addition validation, author completion/acceptance, candidate review,
  changes-requested recovery, acceptance reconciliation, and resumed closure
  implement the exact P/I/S/C extension contract while preserving unaffected
  accepted work and immutable history.
- Exit evidence: direct MCP behavior covers every valid parent suffix, multiple
  branches, exact/changed/stale retry, scope escape, invalid additions,
  structured review return/acceptance, administrative reviewer recovery,
  selective action/evidence preservation, affected closure matrix, restart,
  rebuild, rollback, final generation/publication, and existing active
  replanning compatibility; applicable repository checks pass.
- Handoff: publish the clean C03 candidate and provide its verified remote SHA,
  finalized reopen schemas/help, lifecycle-stage/status shape, and end-to-end
  project evidence to the C05 integration join.

## P08-C04. First-class issue mutation and readback

- Owning repository: `surgeist-agent`
- Specification sections: P08-S01 issue outcome; issue non-goals in P08-S02;
  issue ownership/evidence in P08-S03 and P08-S04; P08-S11 through P08-S15;
  P08-S17.1 and P08-S17.2; P08-S18; P08-S19.2 and public portions of
  P08-S19.3; applicable P08-S20; P08-S21 clauses 4 through 6.
- Prerequisites: P08-C01 is published and remotely verified with canonical v7,
  issue relations/cursors/receipts, and the existing hierarchy/workspace
  authority model available. C04 has no dependency on P08-C02 or P08-C03.
- Entry state: the schema has reserved issue relations but no issue semantic
  model, role events/reducers, mutation receipts, cursor-pinned reader, or
  public issue tools.
- Bounded outcome: separate issue types and transition rules drive atomic
  create/edit/comment/transition events with exact receipts, immutable history,
  revision/cursor concurrency, replay, purge, and no lifecycle effect;
  `coordinator_issue` and `issue_read` expose closed bounded contracts for every
  P/I/S/C/T attachment, exact and descendant scopes, filters, paging, history,
  archived items, and workspace isolation.
- Exit evidence: every hierarchy kind/state, content boundary, transition,
  equivalent/changed retry, cursor/revision conflict, exact detail scope,
  descendant listing, paging/filter boundary, issue/finding separation,
  interruption, restart, rebuild, migration, and purge behavior is observable
  through production MCP and store readers; applicable repository checks pass.
- Handoff: publish the clean C04 candidate and provide its verified remote SHA,
  issue event/model vocabulary, cursor/revision contract, and finalized direct
  schemas/help to C05.

## P08-C05. Dashboard, transport, and guidance closure

- Owning repository: `surgeist-agent`
- Specification sections: P08-S01 and P08-S02 complete boundary; P08-S04 public
  compatibility; readback portions of P08-S05; public contracts in P08-S07,
  P08-S12, and P08-S13; P08-S16 through P08-S21.
- Prerequisites: exact clean P08-C03 and P08-C04 candidates are published and
  remotely verified from their declared branches. The C05 cycle plan records
  both immutable heads, selects the C03 head as its single cycle base, and names
  the C04 head as the second integration input; neither candidate is presumed
  to contain the other.
- Entry state: two independently clean product candidates exist, but no unified
  candidate exists yet. Dashboard issue/reopen views, raw stdio coverage,
  compiled 26-tool inventory/fingerprints, complete lifecycle oracle,
  repository/plugin documentation, and persistent-one-task-brief coordinator
  guidance are also not yet reconciled as one release candidate.
- Bounded outcome: C05 first integrates the exact C04 range onto its recorded
  C03 cycle base, resolves only interactions between the reviewed candidates,
  and proves the unified direct behavior before presentation work. Dashboard
  projections and UI then show deterministic bounded issue and reopen state
  without conflating findings; raw MCP stdio and compiled discovery expose the
  exact three new tools and additive stage/status shapes; conformance covers
  completed-parent reopening and issue behavior; repository, plugin, and
  bundled guidance describe v7, issues, and reusable project extension from
  source without making issue text implementation authority.
- Exit evidence: the C05 range identifies both immutable inputs and the exact
  integration commit; focused parent-reopen and issue suites pass immediately
  after integration; direct and raw transport behavior agree; compiled
  schema/help fingerprints and the 26-tool inventory agree with source;
  dashboard bounds and ordering are exact; guidance validators and
  documentation links are clean; the complete repository verification contract
  passes; and the leaf handoff names the exact public/persistence effects
  without root mutation.
- Handoff: publish and remotely verify the clean C05 candidate; provide its
  immutable SHA, v7/tool-contract impacts, and separately owned root follow-up.

## Completion boundary

P08 sequence completion requires five clean, published, remotely verified leaf
cycles in dependency order: C01 first; C02 then C03 on the parent-reopening
branch; C04 independently after C01; and C05 only after both C03 and C04 are
clean, with C05 itself owning their unified candidate. The final leaf source
satisfies P08-S21 with canonical v7, 26 exact MCP tools, extensible completed
P/I/S/C parents, first-class issues on P/I/S/C/T, deterministic
dashboard/readback, no new dependency or unsafe code, and no root mutation. Any
root gitlink or generated product API refresh remains a separately authorized
root integration cycle.
