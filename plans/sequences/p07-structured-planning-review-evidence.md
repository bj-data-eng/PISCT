# P07 Structured Planning-Review Evidence Implementation Sequence

## Authority

- Owning repository: `surgeist-agent`
- Repository baseline: `main` at
  `d4708027fb04f374af3746312780f714cbe2b3bb`
- Reviewed specification:
  `plans/specs/p07-structured-planning-review-evidence.md`
- Reviewed specification normalized SHA-256:
  `3ea522041632a43b49719f6cf491536fcf68d9937bca85fe36161d7f39188096`
- Reviewed specification commit:
  `44c5d40bb97cc345278951c29dee67a1b5932fc1`
- Initiative boundary: leaf-owned structured planning-review evidence and
  bounded readback; later root API/gitlink work is an explicit external handoff.

## Ordering rationale

The initiative has one storage dependency chain. The exact v6 association and
migration must exist before either readback or production report events can rely
on evidence-to-finding attribution. Bounded readback lands next so every later
public write has an independent production read path when it becomes available.
The authored decision and administrative-recovery write paths then land together
because they divide one existing return boundary and must never leave an
ambiguous report-free reviewer decision. Final boundary conformance and agent-
facing documentation follow the complete write/read contract and produce the
leaf handoff without starting root integration.

## P07-C01. Versioned report-association storage

- Owning repository: `surgeist-agent`
- Specification sections: P07-S01 through P07-S04 for storage ownership and
  current evidence; P07-S07.3; P07-S09.1 and P07-S09.2 migration compatibility;
  applicable P07-S12 storage states; P07-S13 persistence boundaries;
  P07-S14.3 migration evidence; P07-S15; P07-S16; P07-S18.
- Prerequisites: the exact clean P07 specification revision above; repository
  `main` equals the authority tracking ref at cycle start.
- Entry state: schema v5 has findings and planning-review evidence but no
  evidence-to-finding association, and database-family opening accepts only the
  exact current schema identity.
- Bounded outcome: canonical v6 adds the immutable ordered report association;
  empty databases create v6 directly; exact v5 databases migrate atomically
  before handle publication; legacy records remain explicitly unlinked; altered
  or partial schemas fail closed; persistence responsibilities use the specified
  focused module boundary.
- Exit evidence: exact fresh-v6, canonical-v5 migration, rollback, concurrent
  opening, legacy-null, contract-digest, append-only, and corrupt-schema behavior
  is observable through the production database-family/store boundaries, and
  applicable repository checks pass.
- Handoff: publish the clean C01 candidate and provide its verified remote SHA,
  compiled v6 contract identity/digest, and retained canonical v5 migration
  basis to C02.

## P07-C02. Attributable bounded review readback

- Owning repository: `surgeist-agent`
- Specification sections: P07-S01 read outcome; P07-S02; P07-S03 read-model and
  dashboard rows; P07-S04 status gap; P07-S09.3 current-state semantics;
  P07-S10 through P07-S13 read boundaries; P07-S14.4; P07-S15; applicable
  P07-S16 documentation/schema facts; P07-S17; P07-S18.
- Prerequisites: P07-C01 is published and remotely verified with the exact v6
  report-association projection available.
- Entry state: scoped status exposes only a current 128-finding vector, cannot
  read complete authored detail or review evidence, cannot attribute repeated
  reports, and treats a larger current set as corrupt.
- Bounded outcome: scoped JSON provides independently cursor-addressed finding
  and evidence pages pinned to a current role cursor; child scopes preserve the
  canonical report association without sibling leakage; legacy unlinked records
  remain explicit; the existing summary becomes a counted/truncated prefix; the
  dashboard remains a bounded current projection consumer.
- Exit evidence: stable and stale page walks, exact totals/cursors, child and
  sibling scope attribution, repeated-snapshot reports, legacy nulls, more than
  128 current findings, compact/JSON count parity, workspace isolation, and
  existing dashboard summary behavior are observable through production read
  boundaries, and applicable repository checks pass.
- Handoff: publish the clean C02 candidate and provide its verified remote SHA,
  review-page schema, cursor contract, and report-association read vocabulary to
  C03.

## P07-C03. Atomic structured review decisions and recovery separation

- Owning repository: `surgeist-agent`
- Specification sections: P07-S01 through P07-S09; P07-S11 dashboard consumption;
  P07-S12 decision/recovery/replay states; P07-S13 write and reducer boundaries;
  P07-S14.1 through P07-S14.3; P07-S15; applicable P07-S16 contract impacts;
  P07-S17; P07-S18.
- Prerequisites: P07-C02 is published and remotely verified; the v6 projection
  and independent bounded readback are the production basis for report writes.
- Entry state: `coordinator_submit` accepts no structured review report, creates
  no planning review records, cannot recover a lost success, and administrative
  planning-review correction is indistinguishable internally from a reviewer
  return carrying a free-form summary.
- Bounded outcome: normalized clean and changes-requested reports drive distinct
  atomic role events with server-owned evidence/finding identities, ordered
  association, exact retry receipt, strict replay, selective reconciliation, and
  no partial projection; administrative return/release uses its explicit
  report-free recovery event while non-planning submissions remain compatible.
- Exit evidence: public clean/returned decisions, every validation family,
  equivalent and changed retry, rollback, restart/rebuild, corrupt-event failure,
  finding resolution and selective promotion, administrative recovery, legacy
  replay, isolation, and dashboard consumption are observable through the real
  service and the C02 read path, and applicable repository checks pass.
- Handoff: publish the clean C03 candidate and provide its verified remote SHA,
  finalized request/result/event/error vocabulary, schema identity, and replay
  evidence to C04.

## P07-C04. Production contract closure and leaf handoff

- Owning repository: `surgeist-agent`
- Specification sections: P07-S01 and P07-S02 initiative boundary; P07-S03 public
  compatibility; P07-S08 result/retry contract; P07-S10 and P07-S11 public
  reads; P07-S12; P07-S14.5; P07-S15; P07-S16 documentation and root handoff;
  P07-S18.
- Prerequisites: P07-C03 is published and remotely verified with the complete
  write, replay, recovery, migration, and read contracts available.
- Entry state: focused production behavior exists, while raw transport
  conformance, compiled help/schema expectations, bundled agent guidance,
  repository documentation, and the root-owned integration handoff have not yet
  been reconciled as one release candidate.
- Bounded outcome: real MCP stdio and compiled discovery expose the exact closed
  report, receipt, page, compact-count, and structured-error contracts;
  repository and bundled agent-facing documentation describe their authority and
  limits; no planning identifiers or completion inventories become test or
  runtime oracles; the leaf candidate is ready for a separately authorized root
  promotion/API-artifact refresh.
- Exit evidence: raw transport behavior agrees with direct service behavior,
  compiled schema/help and documentation agree with source, the complete
  repository verification contract passes, and the handoff names the exact leaf
  SHA plus root-owned impacts without modifying the root repository.
- Handoff: publish and remotely verify the clean C04 leaf candidate; stop and
  present its exact SHA, schema/API impacts, and root handoff boundary for
  separate authorization.

## Completion boundary

P07 sequence completion requires the four published leaf cycle candidates in
order. The final leaf source satisfies P07-S18 with schema v6, additive MCP
contracts, no unsafe allowance or new dependency, and no root mutation. Root
gitlink promotion and product API artifact regeneration remain a separately
authorized integration cycle.
