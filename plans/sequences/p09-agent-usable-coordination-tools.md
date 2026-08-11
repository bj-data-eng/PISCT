# P09 Agent-Usable Coordination Tools Implementation Sequence

## Authority

- Owning repository: `surgeist-agent`
- Initiative baseline: `main` at
  `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`
- Reviewed specification:
  `plans/specs/p09-agent-usable-coordination-tools.md`
- Reviewed specification commit:
  `9fdffbf7046c4fe4bf05e7ed17e72d4d49527aa8`
- Reviewed specification normalized SHA-256:
  `d84683b85cf8b676acc8a3d757beaa73606af89324198bd53c56731207fcfb7d`
- Initiative boundary: one standalone leaf initiative covering the local MCP,
  persistence and replay, runtime, dashboard, conformance, public Rust surface,
  documentation, plugin metadata, and tracked bundled guidance. Root integration,
  sibling changes, and external workflow installation or maintenance are excluded.

## Sequence rules

This sequence records semantic dependency order, not task or commit choreography.
The declared graph is:

```text
P09-C01 -> P09-C03 -> P09-C02 -> P09-C07
P09-C01 -> P09-C04 -> P09-C05 -> P09-C06 -> P09-C07
P09-C03 -> P09-C05
```

C03 and C04 are independently ready after C01. C02 follows C03; C05 follows
both C03 and C04; C06 follows C05; and C07 follows both C02 and C06. Because
this repository publishes one authority-`main` lineage, independently ready
candidates are reconciled and published serially; publication order among them
does not create an undeclared semantic predecessor. C04 may therefore begin
from a current published `main` that already includes C03 and its dependent C02,
while neither C03 nor C02 is a semantic predecessor of C04.

Only the next ready cycle receives a detailed cycle plan. That plan is authored
just in time from the then-current reviewed specification and sequence
declaration, after every declared predecessor candidate is published and its
exact remote `main` SHA is read back. No declaration pre-creates a cycle body,
task, command list, implementation action, or generated planning artifact.

### Shared cycle-completion evidence

Every cycle handoff records clean final task-review and cycle holistic-review
evidence; proof that the exact reviewed candidate is published to the authority
remote's `main` with its exact remote SHA read back; a pre-cleanup audit showing
zero agent-owned Cargo, test, MCP, and Node processes; the `cargo clean` removal
file and byte counts; and a post-cleanup audit showing the same process families
remain at zero.

Each current JIT cycle plan owns the exact serialized commands and their
ordering, including the requirement that `cargo clean` occurs only after its
zero-process predicate. A failed predicate returns to the applicable
current-cycle gate and prevents the next cycle from starting.

## P09-C01. Stateless MCP 2026-07-28 and RMCP 3.1.2 foundation

- Owning repository: `surgeist-agent`
- Specification sections: P09-S01 goal 7; protocol non-goals in P09-S02;
  P09-S03; P09-S04.4; P09-S10.1 and P09-S10.2 runtime paragraphs;
  dependency, MSRV, and protocol effects in P09-S10.3; applicable seams and
  proof outline in P09-S10.4; P09-S12 clauses 9, 11, and 12.
- Prerequisites: the exact clean specification revision above; repository
  `main` equals the authority tracking ref at cycle start.
- Entry state: the crate uses RMCP 2.2.0 and the pre-P09 initialization/session
  contract; MCP requests do not yet prove the required protocol, capabilities,
  optional client information, and stateful workspace authority independently
  on every call.
- Bounded outcome: RMCP is exactly `=3.1.2` with only the specified server
  features, MCP `2026-07-28` is the sole version, stateless `server/discover`
  and per-request metadata admission replace initialization state, unavailable
  methods and protocol errors use the closed partition, and direct/follower
  requests retain one leader-owned writer with cancellation, shutdown, and
  replacement cleanup. Existing pre-P09 tool behavior is adapted to the new
  envelope without taking on later P09 product changes.
- Exit evidence: the resolved dependency, feature, license/advisory, lockfile,
  and Rust 1.97/MSRV effects are accounted for; discovery and request admission
  agree at direct and raw boundaries; stateful calls cannot inherit authority;
  runtime failure paths leave no peer, reader, lease, writer, or child process;
  and the applicable repository checks pass.
- Handoff: satisfy and record the shared cycle-completion evidence, then provide
  C03 and C04 with the verified remote SHA, exact RMCP feature/lockfile
  basis, discovery contract, request metadata/error partition, and
  runtime-cleanup evidence.

## P09-C02. Practical atomic issue-log surface and greenfield catalog

- Owning repository: `surgeist-agent`
- Specification sections: shared issue-facing rules in P09-S04, including the
  canonical continuation requirements in P09-S04.3; P09-S05; the P09-S07 ASCII
  JSON-string grammar used by issue search rows and continuations; issue and
  greenfield persistence requirements in P09-S10.2; issue/public API effects in
  P09-S10.3; applicable seams and proof outline in P09-S10.4; P09-S11 issue
  guidance; P09-S12 clauses 1 through 4 and 9 through 12.
- Prerequisites: P09-C03 is published to authority `main` and remotely verified
  with the request-local protocol and workspace admission from C01 plus the
  canonical P09-S07 ASCII JSON-string and continuation grammar available.
- Entry state: the current v7 family migrates older development catalogs and
  exposes `coordinator_issue` plus list/detail `issue_read`; it has no bounded
  atomic bulk create/update, literal issue search, expanded current read, or
  complete preflighted mutation receipt.
- Bounded outcome: a fresh-only exact P09 catalog owns issue ledgers,
  current/history/search projections, cursors, and receipts; any pre-P09 or
  altered family fails without migration, reset, or overwrite. `issue_create`,
  `issue_search`, replaced `issue_read`, and `issue_update` implement the closed
  normalization, bulk atomicity, search/read paging, retry, guard, rebuild, and
  purge contracts. `coordinator_issue` is removed and the compiled public
  inventory contains the resulting 28 exact tool names.
- Exit evidence: direct production surfaces demonstrate complete success
  preflight before write, the 388-row create census when both byte budgets fit,
  byte-equivalent retry, atomic rollback, stable/stale read behavior, immutable
  activity, restart/rebuild/purge parity, corrupt-catalog closure, workspace
  isolation, and descriptor/schema agreement; applicable repository checks pass.
- Handoff: satisfy and record the shared cycle-completion evidence, then provide
  C07 with the verified remote SHA, exact greenfield catalog identity/digest,
  issue event and projection vocabulary, four-tool schemas, mutation
  guards/receipts, and the 28-name compiled inventory basis.

## P09-C03. Copyable document and concise evidence reads

- Owning repository: `surgeist-agent`
- Specification sections: P09-S01 goals 1 and 3; applicable P09-S02 and
  P09-S03 boundaries; P09-S04.1 through P09-S04.3; P09-S07; P09-S08;
  applicable compatibility and seams in P09-S10.3 and P09-S10.4; P09-S12
  clauses 1, 2, 5, 6, 11, and 12.
- Prerequisites: P09-C01 is published to authority `main` and remotely verified
  with the stateless request envelope and runtime basis available.
- Entry state: document reads expose non-copyable selection detail and
  presentation choices; evidence and diagnostic reads duplicate or obscure
  meaning, and variable text does not share one bijective line-safe grammar.
- Bounded outcome: literal `document_search` and `document_read` share canonical
  source/section locators, explicit immutable or guarded mutable bases, bounded
  paging, exact body frames, and UTF-8-safe chunks. Dependency topology,
  `git_evidence`, generation preview, `commit_validate`, and `tool_help` use the
  specified concise meaning-first output, one canonical continuation, exact
  accounting, and P09-S07 ASCII JSON-string escaping. Presentation selectors
  disappear from the operations converted here; final removal of the obsolete
  shared public type waits for C07 after all consumers are converted.
- Exit evidence: copy-pasted search locators and continuations round-trip,
  concatenated chunk ranges reconstruct exact bodies, mutable bases stale while
  immutable revisions remain stable, dependency display and eligibility agree,
  Git/drift/validation/help rows are line-safe and deterministic, and applicable
  repository checks pass.
- Handoff: satisfy and record the shared cycle-completion evidence, then provide
  C02, C05, and C07 with the verified remote SHA, canonical concise grammar,
  locator and continuation contracts, changed presentation surface, and direct
  evidence results.

## P09-C04. Reviewed sequence declarations and publication availability

- Owning repository: `surgeist-agent`
- Specification sections: applicable shared bounds, authority, and errors in
  P09-S04; sequence editing and lifecycle in P09-S09.2; sequence ledger,
  projection, replay, and greenfield requirements in P09-S10.2; applicable
  compatibility and seams in P09-S10.3 and P09-S10.4; P09-S12 clauses 1, 2,
  7, 9, 10, and 12.
- Prerequisites: P09-C01 is published to authority `main` and remotely verified.
  The current published lineage may also contain completed C03 and, after C03,
  completed C02; neither is a semantic predecessor of this cycle.
- Entry state: sequence meaning lives in document content, cycle dependencies
  do not have an accepted declaration/edge projection, and no immutable reviewed
  sequence generation can determine publication-backed cycle availability.
- Bounded outcome: server-owned cycle declarations and predecessor edges support
  closed atomic declare/revise/remove/add/remove authoring, immutable candidate
  publication, planning review, accepted generation/digest currentness, semantic
  ledger persistence, deterministic replay/rebuild/purge, and availability from
  exact verified predecessor publication receipts. Sequence rendering is a
  deterministic review/export view; declarations create no cycle bodies, tasks,
  implementation actions, commands, or generated files.
- Exit evidence: authored edit batches are atomic and bounded; invalid graphs and
  stale guards write nothing; review acceptance exposes only exact current
  declarations; rejected/superseded/removed state remains immutable; replay and
  current projections agree; ready declarations follow only explicit edges and
  verified publication bases; applicable repository checks pass.
- Handoff: satisfy and record the shared cycle-completion evidence, then provide
  C05 with the verified remote SHA, declaration/edge and edit schemas, sequence
  generation/digest identity, status/currentness rules, and exact availability
  basis contract.

## P09-C05. Multilevel review graph and selectable central-loop work

- Owning repository: `surgeist-agent`
- Specification sections: P09-S01 goals 4 and 5; P09-S04, including the
  canonical continuation requirements in P09-S04.3; P09-S06 excluding the
  direct-reopen transition completed in C06; the P09-S07 ASCII JSON-string
  grammar used by concise central-loop rows and continuations; P09-S09.1 and the
  materialization/eligibility portions of P09-S09.2 and P09-S09.3; applicable
  persistence, compatibility, seams, and proof outline in P09-S10.2 through
  P09-S10.4; P09-S12 clauses 1, 2, 7, 9, 11, and 12.
- Prerequisites: P09-C03 and P09-C04 are both published to authority `main` and
  remotely verified, providing the canonical P09-S07 ASCII JSON-string and
  continuation grammar plus a current reviewed sequence generation and
  publication-based availability.
- Entry state: the lifecycle has one project-wide review boundary, central-loop
  inspection cannot expose all independent eligible tasks and ready cycles, and
  ordinary creation can allocate a cycle without consuming an exact reviewed
  declaration and predecessor basis.
- Bounded outcome: accepted task review satisfies task dependencies; task,
  cycle, initiative, and project reviews form explicit frozen prerequisite and
  evidence boundaries; independent branches remain eligible. Concern-tagged
  status, inspect/checkout affordances, prompt/verify outcomes, closed submission
  receipts, and exact sequence-backed cycle materialization provide bounded
  central-loop control without selecting an agent's plan. Materialization creates
  only the cycle authoring generation; free-form sequence-child cycle creation
  and premature bodies/tasks/actions remain impossible.
- Exit evidence: independent eligible task and cycle inventories are complete
  and deterministic; checkout and materialization revalidate point-in-time
  guards before mutation; dependencies wait for accepted review rather than
  completion; multilevel reviews freeze exact child receipts and Git evidence;
  retries and failures produce no partial reservation, generation, review, or
  allocation state; applicable repository checks pass.
- Handoff: satisfy and record the shared cycle-completion evidence, then provide
  C06 with the verified remote SHA, action/review graph, eligibility and
  affordance digests, materialization receipt, central-loop schemas, and
  currentness predicates.

## P09-C06. Direct PISCT reuse and selective ancestor reconciliation

- Owning repository: `surgeist-agent`
- Specification sections: P09-S01 goals 5 and 6; applicable P09-S04 bounds and
  authority; reopen, submit, and failure contracts in P09-S06.4 and P09-S06.5;
  P09-S09.1 and P09-S09.3 plus sequence reauthoring constraints in P09-S09.2;
  applicable persistence, compatibility, seams, and proof outline in
  P09-S10.2 through P09-S10.4; P09-S12 clauses 7 through 12.
- Prerequisites: P09-C05 is published to authority `main` and remotely verified
  with the multilevel review/action graph and exact currentness predicates.
- Entry state: completed P/I/S/C parents support only P08 additive reauthoring,
  tasks are not directly reopenable, review remains too coarse for selective
  invalidation, and project generation/publication currentness cannot express a
  reusable descendant closure.
- Bounded outcome: `coordinator_reopen` directly advances only the selected
  closed P/I/S/C/T document generation, opens exact ancestor reconciliation,
  invalidates and reseeds only the affected review/action closure, preserves
  immutable history and unaffected sibling receipts/evidence, and requires the
  fresh T/C/I/P checkpoints before renewed generation and explicitly authorized
  publication. Sequence reopening may change only future unmaterialized
  declarations and incoming edges; changing materialized work uses direct C/T
  reopen instead.
- Exit evidence: each direct P/I/S/C/T case returns a complete bounded receipt;
  changed descendant closures and ancestor currentness reconcile in order;
  unaffected concurrent work remains eligible and retains identity; stale or
  changed retries write nothing; restart/rebuild/purge reproduce currentness,
  invalidation, reseed, and reclosure state; applicable repository checks pass.
- Handoff: satisfy and record the shared cycle-completion evidence, then provide
  C07 with the verified remote SHA, direct-reopen and submission receipts,
  selective closure rules, preserved-sibling evidence, and renewed
  review/generation/publication currentness contract.

## P09-C07. Presentation, dashboard, conformance, and standalone closure

- Owning repository: `surgeist-agent`
- Specification sections: complete initiative boundary in P09-S01 through
  P09-S03; P09-S04; dashboard and remaining central-loop presentation in
  P09-S06; public presentations in P09-S05, P09-S07, and P09-S08; P09-S09;
  P09-S10.1 through P09-S10.4; P09-S11; all P09-S12 acceptance clauses.
- Prerequisites: P09-C02 and P09-C06 are each published to authority `main` and
  remotely verified. Through those two predecessors, the lineage also contains
  C01, C03, C04, and C05.
- Entry state: the independent issue, concise-read, sequence, review, and reopen
  outcomes coexist on published `main`, while remaining prompt/status/verify/
  generation presentation, dashboard projection, obsolete `ReadFormat` public
  surface, end-to-end transport/runtime fixtures, Node coverage, and source
  guidance are not yet one reconciled standalone product contract.
- Bounded outcome: every changed tool returns its one canonical representation;
  `ReadFormat` and all obsolete presentation selectors are removed; dashboard
  projections are bounded, current, and read-only; the exact 28-tool Rust and MCP
  inventory, schemas, direct/raw/authenticated runtime behavior, Node clients,
  fixtures, help, README/docs, plugin metadata, profiles, and bundled guidance
  agree on P09. Public API breakage, RMCP/MSRV/dependency effects, greenfield
  storage, and the standalone no-root boundary are explicit and source-accurate.
- Exit evidence: complete direct, raw stdio, authenticated follower/runtime,
  restart/rebuild, compact grammar, paging, concurrency, dashboard, Node,
  descriptor/schema, public-front-door, documentation, plugin, and tracked
  guidance conformance agrees with source; repository verification is clean;
  no surviving process or Surgeist-owned `unsafe` remains; and no root or sibling
  repository was changed.
- Handoff: satisfy and record the shared cycle-completion evidence plus the final
  catalog, dependency, public API, 28-tool inventory, protocol, conformance,
  process-cleanup, and standalone documentation evidence. This is the P09
  initiative completion handoff; it requests no root work.

## Initiative completion boundary

P09 completes only when C01 through C07 satisfy the declared predecessor graph,
all seven clean candidates are published and remotely verified on the one
authority-`main` lineage, and C07 satisfies all P09-S12 acceptance clauses. The
final leaf exposes MCP `2026-07-28` on RMCP `=3.1.2`, one-representation agent
surfaces, practical bulk issues, copyable document/evidence reads, reviewed
sequence authority, independent eligible work, multilevel review closure, direct
P/I/S/C/T reuse, deterministic replayable greenfield storage, bounded dashboard
readback, and complete conformance/guidance agreement without root mutation or
handoff.
