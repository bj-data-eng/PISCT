# P14 MCP Operability Corrections Implementation Sequence

## Authority

- Owning repository: `PISCT`
- Initiative baseline: `main` at
  `3d3f0afa45b132e846de3dccdc74367a1bb7c528`
- Reviewed specification:
  `plans/specs/p14-mcp-operability-corrections.md`
- Reviewed specification commit:
  `d5ca4b03a7a2610e53b476ecff099a0a5b4d55de`
- Reviewed specification normalized SHA-256:
  `2c057fa7d2c68148eb3f6c2ff8bac8dc5170c0cfb0fca57b4a504fd83e268957`
- Initiative boundary: one standalone PISCT repository initiative covering the
  MCP coordination core, event/projection persistence, dashboard, conformance,
  bundled PISCT guidance, and source-owned agent profiles. Codex host changes,
  installed skills, `no-mcp/`, raw parsers, migrations, dependencies, versions,
  and unrelated planning remain excluded.

## Sequence rules

The semantic dependency graph is:

```text
P14-C01 -> P14-C02 -> P14-C12 -> P14-C11 -> P14-C03 -> P14-C10
                                          -> P14-C04 -> P14-C10
                                          -> P14-C05 -> P14-C10
                                          -> P14-C06 -> P14-C10
                                          -> P14-C07 -> P14-C10
                                          -> P14-C08 -> P14-C10
                                          -> P14-C09 -> P14-C10
```

Each cycle owns one narrow observable boundary and reaches its own clean task
and holistic review before publication. Only the next cycle receives a detailed
plan. Later cycle plans are authored just in time after the predecessor is
published, remotely read back, and handed off. A cycle may preserve an explicit
intermediate representation when its successor owns the breaking persistence
cutover; it must not partially implement the successor's behavior.

C12 is the immediate post-C02 correction for the overbroad repository check
profile. It restores the accepted task/cycle/initiative test tiers without
waiving a failure. C11 then owns only workspace-scoped section identity and the
fresh v12 family. C03 through C09 retain their independent semantic boundaries;
their C11 edge is publication ordering, not permission to absorb D16. This
repository publishes one authority `main` lineage, so candidates are implemented
and published serially. C10 begins only after C01 through C09, C11, and C12 are
published and remotely verified.

The uncommitted interrupted implementation attempt that followed the superseded
one-cycle plan is evidence, not accepted implementation. The P14-C01 coordinator
must inventory it against the reviewed narrow plan, retain only C01-owned hunks
through a fresh worker with real RED/GREEN evidence, and leave later-cycle hunks
uncommitted until their owning cycle. No historical implementation narrative or
generic role substitutes for the required task and holistic reviews.

## P14-C01 Stable public section identity round trip

- Owning repository: `PISCT`
- Specification sections: P14-S00; P14-S01 section-identity boundary;
  P14-S02 evidence for D01; P14-S03.1 through P14-S03.3 excluding declaration
  binding; applicable document cases in P14-S08; applicable P14-S09 identity
  obligations; P14-S10 clauses 1, 2, 8, and 16.
- Prerequisites: the exact clean specification revision above; the superseded
  cycle plan remains history only; no implementation from the interrupted
  assignment has been accepted or committed.
- Entry state: document search/read emit ordinal locators while guarded edits
  require undiscoverable UUIDv7 identities, so a coordinator cannot complete a
  public planning-update round trip.
- Bounded outcome: document search, outline, and body continuation expose the
  existing UUIDv7 `section_id` as the sole selector; replace, move, archive, and
  restore accept that read identity with the existing session, generation, and
  ownership guards, and a following document read proves the mutation. Edit
  receipt expansion, prompt/renderer identity, sequence declaration input,
  persistence family, and typed frozen targets remain unchanged for C02.
- Exit evidence: public read-to-edit tests cover active, archived, stale,
  wrong-source, wrong-generation, and numeric-label rejection; concise framing,
  paging, byte accounting, and the 28-operation inventory remain valid; affected
  document search/read/edit and MCP schema checks pass.
- Handoff: publish the exact reviewed candidate, then provide C02 the stable
  public document selector/guard contract, changed concise grammar, and remote
  SHA.

## P14-C02 Typed declaration bindings and fresh v11 family

- Owning repository: `PISCT`
- Specification sections: P14-S01 typed-reference/fresh-family boundary;
  P14-S02 evidence for D09; P14-S03.4; P14-S07.4; declaration cases in P14-S08;
  applicable P14-S09 binding/family/replay obligations; P14-S10 clauses 3, 8,
  13, and 16.
- Prerequisites: P14-C01 is published and remotely verified with stable public
  section identities and the guarded read/edit/readback round trip.
- Entry state: sequence declarations persist normalized prose labels and the v10
  family cannot represent guarded draft bindings or frozen revision targets.
- Bounded outcome: declaration input accepts only exact `{path,section_id}`
  specification targets, publication freezes `{revision_path,section_id}`, all
  prompt/renderer consumers remove numeric/prose identities, insert and mutation
  receipts expose binding-ready identities, and exact fresh family v11 stores and
  replays only typed targets with no migration or compatibility decoder.
- Exit evidence: ownership/generation/archive/duplicate/race cases are atomic;
  v10, partial/extra/digest-mismatched v11 stores fail byte-preserved; mutation
  receipts, prompt, generated plan, status/dashboard, replay, purge, schema/help,
  renderer output, and declaration digests agree on typed targets; affected
  complete checks pass.
- Handoff: publish and provide C12 the intermediate v11 event/projection identity,
  typed target contracts, and remote SHA. No later behavior cycle closes against
  v11.

## P14-C12 Lifecycle-tiered repository check applicability

- Owning repository: `PISCT`
- Specification sections: P14-S01 D17 boundary; P14-S02 evidence for D17;
  P14-S07.3 verification applicability; D17 cases in P14-S08; applicable P14-S09
  policy obligation; P14-S10 clause 15.
- Prerequisites: P14-C02 is published and remotely verified. The parked C11-T1
  source diff is evidence only and remains outside this cycle.
- Entry state: `.pisct/checks.json` selects `rust-test-all-targets` for
  `task_focused`, `cycle_unit`, and `initiative_full`, contradicting the accepted
  lifecycle tiers and making independent correction cycles mutually blocking.
- Bounded outcome: only `initiative_full` selects the complete all-targets Rust
  suite. Reviewed task packets continue to require exact focused RED/GREEN;
  reviewed cycle packets continue to require affected unit and necessary
  integration commands; registered format, required Clippy, and Git-integrity
  checks remain at their existing ordinary boundaries.
- Exit evidence: policy parsing and role/profile selection prove task and cycle do
  not select the repository-wide test while initiative does; the exact reviewed
  focused commands for this configuration change pass; no production lifecycle,
  verification engine, check provider, failure classification, or test result is
  changed or waived.
- Handoff: publish and provide C11 the corrected check-policy digest, exact
  profile-selection evidence, and remote SHA.

## P14-C11 Workspace-scoped section identity and fresh v12 family

- Owning repository: `PISCT`
- Specification sections: P14-S01 D16 boundary; P14-S02 evidence for D16;
  P14-S03.1 lineage identity; P14-S03.4 frozen targets; P14-S07.4 final-family
  compatibility; D16 cases in P14-S08; applicable P14-S09 v12 obligations;
  P14-S10 clauses 2, 8, 15, and 16.
- Prerequisites: P14-C12 is published and remotely verified with lifecycle-tiered
  check applicability. C04's first implementation attempt and exact revert remain
  history only.
- Entry state: `coordination_document_sections.section_id` is process-global, so
  importing the same canonical packet into two authorized workspaces fails and
  blocks the configured all-targets gate.
- Bounded outcome: exact fresh family v12 scopes section occurrence by workspace
  and owning document lineage; preserves one UUID across that lineage's mutable
  document and derived immutable revisions; permits the same packet independently
  across workspaces; rejects cross-lineage reuse within one workspace; and binds
  every lookup to workspace plus expected mutable-document or revision source.
  Typed draft bindings and frozen revision targets remain unchanged. There is no
  migration, decoder, alias, reset, or compatibility path from v10 or v11.
- Exit evidence: the three deterministic cross-workspace failures pass; focused
  lineage/revision collision cases prove lawful reuse and atomic rejection;
  replay, rebuild, retry, purge, status/dashboard, and renderer consumers retain
  exact source guards; v10 and v11 stores reject byte-preserved; the configured
  task-focused and affected cycle commands pass.
- Handoff: publish and provide C03 through C10 the v12 identity/family contract,
  affected-boundary evidence, and remote SHA.

## P14-C03 Cancellation-safe planning mutation

- Owning repository: `PISCT`
- Specification sections: P14-S02 evidence for D13 excluding restart/rebind;
  P14-S03.2 and P14-S03.3; P14-S07.2 lock, deadline, and cancellation paragraphs;
  applicable cancellation cases in P14-S08 and P14-S09; P14-S10 clauses 1, 12,
  14's server-owned portion, and 16.
- Prerequisites: P14-C11 is published and remotely verified on v12.
- Entry state: planning edit paths can reacquire a non-reentrant transition guard;
  timeout/cancellation can retain work and block later mutations.
- Bounded outcome: every planning mutation has one explicit guard owner, guarded
  primitives never reacquire it, cancellation rolls back and releases all owned
  resources within the control deadline, and a later request progresses
  independently. Codex transport rebind remains external blocker P14-EXT02.
- Exit evidence: document-only and dependency edits complete under contention;
  cancellation at guard wait, transaction, and response boundaries leaves no
  mutation/process residue; the immediate follow-up request meets its independent
  deadline; affected lifecycle, transaction, protocol, and planning tests pass.
- Handoff: publish and provide C10 the lock order, cancellation semantics, and
  remote SHA.

## P14-C04 Prefix-correct restart and replay

- Owning repository: `PISCT`
- Specification sections: P14-S02 evidence for D15 and server restart portion of
  D13; P14-S07.2 startup/prefix paragraphs; restart case in P14-S08; applicable
  P14-S09 restart/rebuild obligations; P14-S10 clauses 12 through 14 and 16.
- Prerequisites: P14-C11 is published and remotely verified with the v12 event
  model. C03 is independently ready and is not a semantic predecessor.
- Entry state: startup validation compares a historical materialization event to
  later mutable document fields and rejects legitimate accepted state.
- Bounded outcome: historical materialization validation uses its event prefix or
  immutable identities only; every accepted prefix rebuilds the exact state at
  that prefix, and a fresh server reopens current state after later valid edits.
- Exit evidence: restart/rebuild cases cover materialization followed by document
  generation, title, content, placement, and sequence changes; corrupt immutable
  identity still fails closed; retry, purge, and projection readback agree.
- Handoff: publish and provide C10 the restart/replay evidence and remote SHA.

## P14-C05 Usable issue search and repository references

- Owning repository: `PISCT`
- Specification sections: P14-S02 evidence for D02 and D03; P14-S04; issue cases
  in P14-S08; applicable P14-S09 issue obligations; P14-S10 clauses 4, 5, 8, 15,
  and 16.
- Prerequisites: P14-C11 is published and remotely verified on v12. This cycle
  has no semantic predecessor beyond its technical complete-gate dependency on
  C11; do not treat unrelated landed behavior as a design dependency.
- Entry state: a valid zero-match search returns `not_found`, and file-reference
  preflight treats Git common-directory identity as a worktree root.
- Bounded outcome: empty search returns a deterministic page and current cursor;
  exact missing issue reads retain `not_found`; file references resolve through
  the authorized worktree map while Git-object references retain canonical
  repository identity and existing tracked/present-untracked policy.
- Exit evidence: normal and linked worktrees accept valid in-root files, reject
  escape/missing/wrong-root inputs with bounded actionable reasons, and preserve
  hierarchy/Git authority; focused issue/MCP/workspace tests pass.
- Handoff: publish and provide C10 the corrected issue cursor/reference contracts
  and remote SHA.

## P14-C06 Role-correct verification closure

- Owning repository: `PISCT`
- Specification sections: P14-S02 evidence for D11; verification paragraphs in
  P14-S07.3; verification cases in P14-S08; applicable P14-S09 obligations;
  P14-S10 clauses 10, 15, and 16.
- Prerequisites: P14-C11 is published and remotely verified on v12. This cycle
  has no semantic predecessor beyond its technical complete-gate dependency on
  C11; do not treat unrelated landed behavior as a design dependency.
- Entry state: coordinator verification accepts reviewer assignments and a
  correct zero-check selection returns impossible `incomplete` evidence.
- Bounded outcome: every verifier admits only its exact role/action, wrong-role
  calls run and persist nothing, zero applicability returns explicit
  gate-satisfying evidence, and incomplete always names required omissions.
- Exit evidence: worker/reviewer/coordinator matrices cover zero, missing,
  successful, cancelled, and wrong-role cases through direct and public MCP
  boundaries; verification persistence/replay and affected schemas agree.
- Handoff: publish and provide C10 the closed verifier/result model and remote SHA.

## P14-C07 Retryable stale and administrative input errors

- Owning repository: `PISCT`
- Specification sections: P14-S02 evidence for D12 and D14; classification
  paragraphs in P14-S07.3; stale/import cases in P14-S08; applicable P14-S09
  obligations; P14-S10 clauses 10, 15, and 16.
- Prerequisites: P14-C11 is published and remotely verified on v12. This cycle
  has no semantic predecessor beyond its technical complete-gate dependency on
  C11; do not treat unrelated landed behavior as a design dependency.
- Entry state: allocation races are reported as permanent authority failure and
  missing import sources as retryable backend failure with host diagnostics.
- Bounded outcome: stale cursors/generations/contexts/tokens use the typed
  retryable partition and exact inspection recovery; import inputs distinguish
  missing, malformed, wrong-kind, unreadable, and genuinely transient failures
  without exposing unrelated host paths.
- Exit evidence: stale inspect/retry succeeds without partial writes, real
  authority failures remain nonretryable, import classes are stable at direct and
  transport boundaries, and replay/status preserve exact recovery semantics.
- Handoff: publish and provide C10 the corrected public error partition and remote
  SHA.

## P14-C08 External dashboard presentation and live refresh

- Owning repository: `PISCT`
- Specification sections: P14-S02 evidence for D04 and D05; P14-S05; P14-S06;
  dashboard cases in P14-S08; applicable P14-S09 obligations; P14-S10 clauses 6,
  7, 8, 15, and 16.
- Prerequisites: P14-C11 is published and remotely verified on v12. This cycle
  has no semantic predecessor beyond its technical complete-gate dependency on
  C11; do not treat unrelated landed behavior as a design dependency.
- Entry state: the dashboard surface does not distinguish URL retrieval from
  external open intent, and the page fetches one startup snapshot only.
- Bounded outcome: URL retrieval never launches a browser; explicit open uses an
  already-present system default-browser facility or exact blocker; one
  visibility-aware non-overlapping refresh loop preserves selection and
  last-good state with bounded backoff and no server push.
- Exit evidence: platform routing and fake-time/fetch tests cover success,
  hidden/resume, slow overlap, transient failure/recovery, selection removal, and
  listener cleanup; guidance never routes to the Codex embedded browser.
- Handoff: publish and provide C10 the external presentation/refresh contract and
  remote SHA.

## P14-C09 Exact shipped profile diagnostics

- Owning repository: `PISCT`
- Specification sections: P14-S02 evidence for D10 and P14-EXT01; P14-S02.3;
  P14-S07.1; profile case in P14-S08; applicable P14-S09 obligations; P14-S10
  clauses 9 and 16.
- Prerequisites: P14-C11 is published and remotely verified on v12. This cycle
  has no semantic predecessor beyond its technical complete-gate dependency on
  C11; do not treat unrelated landed behavior as a design dependency.
- Entry state: nine source profiles exist but the host has no plugin role
  registration path, and source validation/guidance does not yet prove the exact
  complete fail-closed contract.
- Bounded outcome: plugin/runtime validation proves the nine source profiles and
  their role/skill/process/delegation boundaries; dispatch rejection reports
  P14-EXT01 exactly; no generic fallback, `.codex/agents` copy, global edit,
  installer hook, speculative registry, or Codex source change is introduced.
- Exit evidence: missing/duplicate/invalid profile fixtures fail; the exact source
  set passes; bundled workflow/coordination guidance and plugin description state
  the truthful host blocker; focused plugin/runtime contracts pass.
- Handoff: publish and provide C10 the validated profile/guidance basis and remote
  SHA.

## P14-C10 Bounded release transport and initiative closure

- Owning repository: `PISCT`
- Specification sections: complete P14-S00 through P14-S10 contract, emphasizing
  P14-S07.2 deadlines, P14-S07.4 compatibility, P14-S09 complete proof outline,
  and every P14-S10 acceptance clause.
- Prerequisites: P14-C01 through P14-C09, P14-C11, and P14-C12 are each published
  and remotely verified with their exact handoff evidence.
- Entry state: focused corrections exist, but no one release-transport proof has
  exercised every operation/variant, maximum-bound case, cancellation follow-up,
  and source-owned public contract under the hard local deadlines.
- Bounded outcome: the release conformance surface enforces 500 ms server control
  and 750 ms local round-trip deadlines, 1,000 requests at concurrency 32,
  operation-applicable maxima, verification control segmentation, exact 28-name
  parity, and complete v12 schema/help/status/dashboard/replay/purge/docs parity.
- Exit evidence: every named P14-S09 obligation maps to behavioral evidence; the
  exact P14 changed-path allowlist and complete owned-Rust unsafe gate pass; full
  repository commands pass without acquisition; P14-EXT01/EXT02 remain only the
  proven Codex-owned blockers and no PISCT defect remains open.
- Handoff: return the final initiative evidence with a clean reviewed candidate,
  exact authority-remote readback, complete role-owned process and workspace
  cleanup receipts, and the exact external-blocker handoff.
