# P07 Structured Planning-Review Evidence Specification

## P07-S01. Outcome

P07 makes a planning review a durable, structured coordination-plane decision.
The existing `coordinator_submit` operation accepts either a clean report or a
changes-requested report at the planning-review decision boundary, records the
report and its server-owned identities atomically with the existing lifecycle
transition, returns an exactly retryable receipt, and exposes bounded report
history through `coordinator_status`.

The completed repository has these properties:

1. a clean authored planning-review decision can be accepted only with an
   explicit empty clean report;
2. an authored changes-requested planning-review decision carries one through
   64 normalized findings bound to sections in the assignment's frozen
   candidate snapshot;
3. review evidence, findings, assignment state, reservation release, planning
   reconciliation, lifecycle effects, and the public receipt commit as one
   event-backed transaction;
4. a lost successful response can be retried with the same authored request and
   returns the same evidence and finding identities without another mutation;
5. replay reconstructs and validates the same report projections and receipt
   without consulting mutable documents or Git;
6. agents can page through complete scoped review records while compact status
   remains bounded; and
7. the dashboard continues to show current finding summaries from the same
   authoritative projection without gaining a second review model.

P07 is a product-data and MCP-contract initiative owned by `surgeist-agent`.
It does not resume any retired planning kernel or test-coverage program.

## P07-S02. Non-goals

- No new MCP tool, MCP resource, dashboard route, dashboard workflow, or public
  Rust reexport.
- No repository plan parser, plan/API compatibility layer, completion inventory,
  coverage-credit mechanism, scenario registry, authored test catalog, or
  planning-goal identifier in product behavior.
- No generic implementation-review report. P07 is limited to the existing
  planning-review stage and existing planning finding/evidence projections.
- No import/export system, remote synchronization, authentication change, or
  database administration feature.
- No mutation by `reviewer_verify`; it remains read-only evidence collection and
  cannot substitute for `coordinator_submit`.
- No historical reconstruction at an arbitrary prior cursor. A page walk is
  stable only while its returned review cursor remains current.
- No destructive database rewrite, import/export prerequisite, new dependency,
  Cargo feature, package-version decision, or MSRV change. P07 performs only the
  exact v5-to-v6 additive migration defined in P07-S16.
- No root-facade, sibling-crate, gitlink, generated product API, or publication
  work inside this leaf initiative.
- No new Git mutation or change to Git recovery, runtime ownership, process
  cleanup, search, or dashboard hierarchy ordering.
- No new administrative recovery capability. P07 preserves the existing
  `return_assignment` and `release_reservation` effects while separating their
  planning-review recovery event from an authored review decision as specified
  in P07-S09.4.

## P07-S03. Ownership, phases, and compatibility

| Concept | Owner | Phase | Compatibility |
| --- | --- | --- | --- |
| Authored review request and public receipt | `coordination::role` plus the MCP adapter | protocol | additive shape; planning accepted/returned behavior changes |
| Review normalization and semantic types | a focused private planning-review module | model | internal-only |
| Review decision and lifecycle reconciliation | `coordination::lifecycle` | service | existing state machine, stricter decision input |
| Administrative planning-review return/release | MCP correction adapter plus `coordination::lifecycle` | service/recovery | existing public requests and state effects, explicit event |
| Immutable role event and idempotent receipt lookup | the role ledger | persistence | new event variants; historical variants remain replayable |
| Finding/evidence/report-link projections | lifecycle reducer plus v6 coordination tables | persistence | additive v5-to-v6 migration |
| Review page and compact current summary | lifecycle status reader | read model | additive response fields |
| Current dashboard finding summary | existing dashboard projection | read model | unchanged route and view contract |
| MCP schemas, help, and stdio evidence | `coordination::mcp` and conformance tests | protocol/test | existing tool inventory |

The optional request field and additive response fields preserve deserialization
for callers that do not submit a planning-review decision. A planning-review
`accepted` or `returned` call that omits the new report is deliberately rejected;
this is a behavior change at that decision boundary. The preceding planning-
review `completed` transition remains available and does not require a report,
so an already completed review assignment is not stranded by the change.

The crate's public Rust front door in `src/lib.rs` remains unchanged. The MCP
schema and behavior for `coordinator_submit` and scoped JSON
`coordinator_status` are the only public contracts changed by P07.

## P07-S04. Current evidence and product gap

`CoordinatorSubmitRequest` currently contains assignment authority, an outcome,
and an optional free-form summary. The planning lifecycle already distinguishes
returned and accepted candidate-snapshot decisions and performs reservation,
assignment, invalidation, replacement-action, and lifecycle changes in one role
event transaction. A normal clean flow first completes the checked-out review
assignment and then accepts that completed assignment; a changes-requested flow
returns the checked-out assignment directly.

The v5 database already contains `coordination_findings` and
`coordination_planning_review_evidence`. It has no relation that identifies
which evidence row originated a finding, so repeated reports for one snapshot
cannot be attributed from the projections alone. Planning promotion already
derives and applies selective invalidation of finding/evidence rows, and the
dashboard and status readers already consume current findings. Production code
has no public planning-review submission path that inserts report evidence or
report findings. Existing findings therefore come from bootstrap/test paths or
other finding kinds, not a durable authored planning-review decision.

Role events are append-only, carry canonical command JSON and a command digest,
and rebuild the lifecycle projection. The accepted/returned event variants do
not contain a submitted report, its identities, or a public receipt. A retry
after the original response is lost therefore reaches already-changed assignment
state instead of recovering the original success.

`coordinator_status` currently returns at most 128 current finding summaries and
treats a larger result as corrupt. Once review submission can create up to 64
findings repeatedly, that bound becomes reachable product state. Complete
authored detail and planning-review evidence are not independently readable.

P07 closes these exact gaps. Existing dependency editing, deterministic
replanning, correction, promotion, recovery effects, and focused behavioral
tests remain the product basis; P07 changes only the planning-review correction
route needed to keep those effects distinct from authored review evidence. They
are not reimplemented or represented as coverage goals.

## P07-S05. Review report domain model

### P07-S05.1. Closed report shapes

`CoordinatorSubmitRequest` adds this optional closed field:

```text
review_report: null | {
  disposition: "clean" | "changes_requested",
  findings: [
    {
      revision_path: canonical terminal P/I/S/C/T/Vxx path,
      section_id: canonical stable section identity,
      severity: "low" | "medium" | "high" | "critical",
      summary: bounded normalized UTF-8 text,
      detail: bounded normalized UTF-8 text
    }
  ]
}
```

Unknown fields are denied at the request, report, and finding levels. Omitted
`review_report` and JSON `null` normalize to the same absent value.

The model uses private semantic types rather than strings for:

- `PlanningReviewDisposition` (`clean` or `changes_requested`);
- `PlanningReviewEvidenceId`, an opaque server-generated UUIDv7;
- `FindingSummary`, the canonical one-line summary;
- `FindingDetail`, the canonical multiline detail; and
- `NormalizedPlanningReviewReport`, whose constructor is the only route from a
  wire report to lifecycle state.

Existing `RevisionPath`, `SectionId`, `FindingSeverity`, `FindingId`, snapshot,
assignment, workspace, and context types remain authoritative for their fields.

### P07-S05.2. Outcome compatibility

The following matrix is closed:

| Assignment stage and outcome | Required report | Finding count | Summary |
| --- | --- | --- | --- |
| planning review, `coordinator_submit` `accepted` | `clean` | zero | absent or null |
| planning review, `coordinator_submit` `returned` | `changes_requested` | 1 through 64 | absent or null |
| planning review, `completed` or `blocked` | absent or null | not applicable | existing behavior |
| every non-planning stage or role | absent or null | not applicable | existing behavior |

The report is the sole persisted authored content for an accepted or returned
planning-review decision submitted through `coordinator_submit`. A non-null
`summary` at either of those two decision outcomes is invalid rather than
silently ignored. Administrative correction operations are not reviewer
decisions and follow P07-S09.4 instead of this matrix.

### P07-S05.3. Server-derived bindings

Callers author no evidence identity, finding identity, report association,
workspace, snapshot, assignment identity, revision identity, record state, or
event sequence. After assignment authority succeeds, the service derives those
values from the checked-out/completed planning-review action and its frozen
candidate snapshot.

For each finding, `revision_path` must resolve to exactly one immutable revision
selected by that candidate snapshot, and `section_id` must resolve to a section
of that exact revision. A document or section in the same project but outside
the frozen candidate is invalid. Textual equality in another workspace is never
authority.

## P07-S06. Normalization and validation

### P07-S06.1. Text bounds

`summary` is trimmed before storage, must contain no Unicode control character,
and must be 1 through 512 UTF-8 bytes after trimming.

`detail` normalizes CRLF and bare CR to LF. It must be nonempty after trimming
for validation, must contain no Unicode control character other than LF, and
must be at most 16,384 UTF-8 bytes after newline normalization. Stored detail
retains its normalized leading and trailing whitespace so authored diagnostic
layout is not silently rewritten.

The canonical compact JSON encoding of the complete normalized report must be
at most 1 MiB. This aggregate check is applied after field normalization and
before assignment or projection mutation.

### P07-S06.2. Finding order and duplicates

The wire list may arrive in any order. The server parses and normalizes every
entry, rejects two entries that target the same `(revision_path, section_id)`,
then sorts the normalized list by the typed tuple:

```text
(RevisionPath, SectionId, severity rank, summary bytes, detail bytes)
```

Severity rank is `low < medium < high < critical`. The normalized order owns
identity allocation, event encoding, request equivalence, receipt
`finding_ids`, and replay. Therefore two semantically equal reports with
different wire ordering are the same idempotent request. Sorting is never
performed by lexical path spelling; typed `RevisionPath` ordering owns numeric
hierarchy order.

The target-level duplicate rule is intentionally stricter than full-row
equality: one review decision may record only one finding for a section. A
reviewer combines multiple observations for the same section into one bounded
detail.

### P07-S06.3. Validation order

The service performs these phases without mutation:

1. parse the assignment path and caller workspace authority;
2. normalize the report shape, text, duplicates, order, and aggregate size;
3. derive the stable retry key and check for a prior receipt as specified in
   P07-S08;
4. validate generation, context digest, role, action, stage, state, and outcome;
5. bind the report to the frozen candidate snapshot and resolve every revision
   and section; and
6. derive the existing return or acceptance reconciliation.

An exact receipt is returned at phase 3 before current assignment-state or
generation checks. A changed request for an occupied retry key is rejected at
that phase. All other failures occur before identity allocation and before the
write transaction.

## P07-S07. Atomic decision transition

### P07-S07.1. Clean acceptance

A valid clean report allocates one evidence identity inside the transaction. The
new accepted-with-review event contains the normalized clean report, derived
snapshot and assignment bindings, evidence identity, exact existing acceptance
reconciliation, and complete public result.

Applying that single event inserts one `clean` evidence row, inserts no report-
finding links, and performs the existing accepted planning-snapshot transition.
The newly inserted clean
evidence for the promoted candidate remains current. Older current evidence for
superseded snapshots is invalidated by the same event. Existing open planning
findings whose exact revisions remain selected continue to block acceptance;
the failed decision inserts no clean evidence.

### P07-S07.2. Changes requested

A valid changes-requested report allocates one evidence identity and one finding
identity per normalized finding inside the transaction. The new returned-with-
review event contains the normalized report, bindings and identities, exact
existing return reconciliation, and complete public result.

Applying that single event inserts one `changes_requested` evidence row, inserts
every finding as an open planning finding bound to the report assignment,
snapshot, revision, and section, and inserts one immutable ordered report link
from that evidence identity to each finding identity. It then performs the
existing returned planning-snapshot transition. It does not resolve or overwrite
an earlier finding.

### P07-S07.3. Transaction boundary

The report event, evidence, findings, report links, assignment state, worktree
reservation release, discarded/preserved action effects, replacement actions,
candidate or accepted basis, lifecycle decision, role projection cursor, and
public receipt commit in one Turso transaction.

A forced failure at any reducer boundary rolls back every item in that list,
including allocated identities. No Git object is read or mutated by review
submission. The repository writer and transaction classifications remain the
existing planning-return and planning-acceptance classifications.

## P07-S08. Idempotent receipt and public result

### P07-S08.1. Retry identity

The stable retry key is SHA-256 over a domain-separated, length-prefixed tuple:

```text
surgeist-agent:planning-review-submit:v1
workspace identity
canonical assignment path
big-endian assignment generation
context digest
```

The request digest is SHA-256 over canonical compact JSON containing the
outcome, absent summary, and complete normalized report. Neither digest is a
review-quality score or a public completion token.

The normalized command JSON stored in the role event carries both digests and
the normalized authored request. Before current-state validation, receipt lookup
searches immutable role events for that workspace, planning-review command kind,
subject path, and retry key. The lookup is bounded to at most one matching event;
zero is new, and more than one is corrupt ledger state.

An equal request digest returns the stored original public result without a new
transaction. A different request digest for the occupied retry key returns
`coordination_rejected` without effect. Event append retains the existing
command-digest uniqueness check as a second idempotency guard.

### P07-S08.2. Result shape

`OperationResult` adds one omitted-when-absent field. A successful planning-
review accepted or returned decision includes:

```text
review_report: {
  evidence_id: canonical lowercase UUID,
  snapshot_id: canonical lowercase UUID,
  disposition: "clean" | "changes_requested",
  finding_ids: [canonical lowercase UUID in normalized finding order]
}
```

All object fields are required and non-null when the object is present. Clean
has an empty `finding_ids` list. The existing result `detail` is exactly the
disposition token for these two decisions, never caller-authored text. Other
operations omit the field and retain their current result detail.

The full result is stored in the event payload and validated during replay.
Exact retry returns byte-equivalent structured content after normal JSON
serialization, including the original cursor and generated identities.

## P07-S09. Event, replay, correction, and invalidation

### P07-S09.1. Event compatibility

The role-event enum adds distinct `planning_snapshot_returned_with_review` and
`planning_snapshot_accepted_with_review` variants. They share the existing
mutation classifications but contain a required closed review record. It also
adds the explicitly report-free administrative recovery variant in P07-S09.4.
The existing ambiguous report-free returned and accepted variants remain
deserializable and replayable for historical v5 ledgers; new production code
cannot construct them.

This separate-variant design prevents an optional report field from making new
events represent invalid half-structured decisions. It also avoids rewriting
historical payload JSON while the additive projection migration moves storage to
the v6 identity defined in P07-S16.

### P07-S09.2. Replay validation

Before projection mutation, replay validates:

- event kind, command kind, retry key, request digest, and public result agree;
- workspace, assignment, generation, context, candidate snapshot, revision, and
  section bindings agree with the frozen event content and immutable document
  projection;
- disposition/outcome/finding-count rules and every text bound hold;
- findings are in normalized typed order with unique targets;
- evidence and finding identities are canonical, unique, agree with the receipt,
  and reproduce the ordered evidence-to-finding links; and
- return/acceptance reconciliation remains valid under the existing reducer
  rules.

A malformed or contradictory event returns the existing non-retryable
`corrupt_ledger` startup failure. Replay stops before opening the service and
does not partially update projections.

### P07-S09.3. Correction and promotion

`admin_correct.resolve_finding` remains the only operation that changes an open
finding to resolved. It retains immutable author text and bindings. Publishing
a corrected candidate does not by itself resolve or invalidate review records.

On clean candidate promotion:

- the clean evidence for the promoted candidate remains current;
- every other current planning-review evidence row for that project is
  invalidated at the promotion sequence;
- an open planning finding whose exact revision remains selected blocks
  promotion without effect;
- an open planning finding whose revision is absent from the promoted snapshot
  is invalidated;
- resolved findings preserve their resolved disposition and may be current or
  invalidated according to revision membership; and
- records in another workspace or project are unchanged.

Existing accepted-reopen and correction behavior continues to use the same
finding and evidence projections. P07 adds no implicit bulk resolution.

### P07-S09.4. Administrative planning-review recovery

`admin_correct.return_assignment` and `admin_correct.release_reservation` are
recovery operations, not authored reviewer decisions. Their public request
shapes remain unchanged: the former requires path, generation, context digest,
and reason; the latter requires path, generation, and reason and derives the
current context under existing authority. For a non-planning action they retain
their current internal submission behavior and result.

When either operation targets a planning-review action, the MCP adapter no
longer constructs a `CoordinatorSubmitRequest`. It calls a dedicated lifecycle
recovery boundary that validates the same caller workspace, generation, context,
action mutability, and planning candidate authority, then emits
`planning_snapshot_administratively_returned`. That closed event contains the
caller-authored administrative reason under its existing validation and the
exact return reconciliation currently
derived for a report-free planning return: action return, reservation release,
discarded affected actions, replacement planning author when required,
candidate/accepted bases, interrupted stage, and lifecycle resume. It contains
no review disposition, evidence identity, finding, or review receipt.

The event applies those recovery effects in one existing planning-return
transaction and is replayed explicitly as an administrative action. Its public
operation is `planning_review_administratively_returned`, its detail is the
stable text `planning review administratively returned`, and it returns the
post-commit context/cursor in the existing `OperationResult` envelope with no
`review_report` field. The caller-authored reason remains in the immutable event
for audit but is not returned as review content.

Both operations reject the same stale generation/context, authority, terminal
state, missing candidate, and non-releasable reservation cases they reject
today, using their existing error classes and with no effect. Exact retry after
the administrative event returns the existing no-effect/rejection class; P07
does not add idempotent review receipts to administrative recovery. The
structured-report requirement applies only to `coordinator_submit` planning-
review decisions, so recovery neither fabricates findings nor asserts that a
review requested changes.

## P07-S10. Bounded status readback

### P07-S10.1. Request contract

`StatusRequest` adds one optional closed `review_page` field, allowed only with a
non-null canonical `path` and `format: "json"`:

```text
review_page: null | {
  finding_after: null | canonical lowercase UUID,
  evidence_after: null | canonical lowercase UUID,
  limit: 1..128,
  review_cursor: null | u64
}
```

Omitted and JSON `null` use null cursors, limit 128, and null review cursor.
Supplying the page for compact status, pathless workspace discovery, an invalid
limit or UUID, or a cursor that does not identify a record in the selected scope
is `invalid_input` without effect.

The first page has null item cursors and a null review cursor. The server
captures the current role-ledger workspace cursor in the same read transaction
as the rows and returns it as `scope.review_records.review_cursor`. Any request
with a non-null item cursor must send that returned cursor. If the current role
cursor differs, the call returns retryable `stale_review_cursor`; the caller
restarts at the first page. A non-null review cursor with null item cursors is
also allowed and restarts the walk only if it remains current.

This contract guarantees a stable walk without claiming arbitrary historical
queries. Immutable document revisions and snapshot membership ensure that a
role-cursor-stable walk cannot change through another ledger.

### P07-S10.2. Scope and pages

Scope uses parsed hierarchy ancestry, never textual prefix. A planning finding
belongs when its target document is the requested scope or a descendant. An
implementation finding belongs when its assignment path is the scope or a
descendant. Workspace identity must also match.

Evidence inclusion is disposition-aware and uses the canonical report links:

- clean evidence belongs when its immutable snapshot scope is the requested
  scope or an ancestor of it, because a clean decision covers the whole
  candidate snapshot and therefore every selected descendant;
- P07 changes-requested evidence belongs when at least one of its linked
  findings belongs to the requested scope; and
- a pre-P07 evidence row with no report links belongs only when its snapshot
  scope exactly equals the requested scope. No association is invented for
  legacy data.

Thus a child-scope page that returns a P07 planning finding also returns its
originating evidence record, while a report whose findings are all outside that
child scope is excluded. Repeated reports against the same snapshot remain
distinct by evidence identity and link set.

Scoped JSON adds this closed object:

```text
review_records: {
  review_cursor: u64,
  findings: { items, total, next_after },
  evidence: { items, total, next_after }
}
```

Each page is independently cursor-addressed. Items are ordered by bytewise
canonical UUID, `total` counts the complete scoped set independent of the
cursor, and `next_after` is the final returned identity only when more matching
rows remain.

Every evidence item contains required `evidence_id`, `snapshot_id`,
`disposition`, `recorded_sequence`, `state` (`current` or `invalidated`),
`matching_finding_ids`, and nullable `invalidated_sequence`.
`matching_finding_ids` is the report's linked finding identities whose target
belongs to the selected scope, in immutable report ordinal order; it is empty
for clean evidence and for an unlinked legacy evidence row. The list is bounded
by the report maximum of 64 and never leaks finding identities from sibling
scopes.

Every finding item contains required `finding_id`, `path`, `kind`,
`assignment_id` when known, `evidence_id` when linked, `severity`, `summary`,
`detail`, `disposition`, `recorded_sequence`, `state`, and nullable
`invalidated_sequence`. Planning findings additionally require `snapshot_id`,
`revision_path`, and `section_id`; those three fields are null for implementation
findings. Historical bootstrap planning findings whose assignment identity or
report association predates P07 may expose null `assignment_id` or
`evidence_id`; every P07-created planning finding has both. Implementation
findings always have null `evidence_id` in P07.

### P07-S10.3. Existing bounded summary

The existing `scope.findings` summary vector remains present and keeps its
existing item shape and current-only meaning. It becomes the first at most 128
current findings in its existing deterministic order instead of failing when
more rows exist. Additive `finding_count` and `findings_truncated` fields expose
the complete current count and whether the vector is a prefix.

Compact status adds only deterministic counts for current findings and current
clean/changes-requested evidence plus truncation of the existing finding
summary. It never emits authored detail. Count parity tests derive both compact
and JSON values from one captured read transaction. Complete text is available
only through scoped JSON review pages.

## P07-S11. Dashboard behavior

The dashboard continues to consume current `coordination_findings` through its
existing projection and renders its existing summary fields. P07-created
planning findings therefore appear without a new dashboard store, route,
editing action, report-detail panel, or client-side authority.

Dashboard loading remains read-only and bounded. It does not expose bearer
tokens, receive report submission, resolve findings, infer review cleanliness,
or reconstruct historical pages. Focused evidence proves that a publicly
submitted finding appears in the existing dashboard summary and that an
invalidated out-of-scope finding does not.

## P07-S12. Error and state matrix

| Condition | Required public result | State effect |
| --- | --- | --- |
| accepted planning review with valid clean report | success with evidence identity, empty finding identities, and `detail: clean` | one atomic accepted-with-review event |
| returned planning review with valid changes-requested report | success with evidence and normalized finding identities and `detail: changes_requested` | one atomic returned-with-review event |
| exact retry after committed success | byte-equivalent original success | none |
| changed report or outcome for occupied retry key | `coordination_rejected`, not retryable | none |
| missing/forbidden report, non-null decision summary, disposition/outcome mismatch, zero or 65 changes-requested findings | `invalid_input`, not retryable | none |
| invalid path/section/severity/text/aggregate bound or duplicate target | `invalid_input`, not retryable | none |
| revision or section outside frozen candidate | `invalid_input`, not retryable | none |
| stale generation | existing `stale_generation`, retryable, with exact assignment fields | none |
| stale context, workspace, assignment authority, candidate basis, or invalid assignment state | existing exact authority/coordination error | none |
| open finding retained by clean candidate | existing `coordination_rejected`, not retryable | none, including no clean evidence |
| transaction failure before commit | existing retryable backend failure | full rollback |
| replay disagreement or duplicate retry-key event | `corrupt_ledger`, not retryable | service does not open |
| first valid scoped JSON review page | success with captured review cursor and independent pages | none |
| page cursor outside selected scope or malformed page | `invalid_input`, not retryable | none |
| role cursor changed during page walk | `stale_review_cursor`, retryable | none |
| more than 128 current summary findings | success with 128-item prefix, exact count, and truncation true | none |
| either administrative correction targets a mutable planning-review action | `planning_review_administratively_returned` success with no review receipt | existing return/release/replacement/lifecycle effects in one administrative event |
| administrative planning-review correction is stale, terminal, unauthorized, lacks a candidate, or cannot release its reservation | existing exact correction error | none |

All structured failures retain the existing `ToolFailure` envelope. P07 adds no
protocol-level error for a domain failure.

## P07-S13. Maintainable module boundaries

P07 must not extend `role.rs`, `mcp.rs`, or `lifecycle.rs` with an undifferentiated
report implementation. The resulting source separates these concerns:

- a private planning-review model module owns wire-to-domain normalization,
  semantic text types, report disposition, canonical finding ordering, bounds,
  and request digest input;
- the MCP/role boundary owns only request/response schema types and adaptation;
- lifecycle orchestration owns assignment authority, retry preflight, derived
  reconciliation, event construction, and transaction entry;
- a focused role-ledger reducer module owns structured report event validation,
  evidence/finding/report-link projection, correction, and promotion
  invalidation;
- a focused status reader owns review-page scope, cursor validation, complete
  rows, summary prefix/counts, and compact parity; and
- existing dashboard projection code remains a consumer, not a report domain
  owner.

Private types expose constructors that make normalized invalid states
unrepresentable. Database row parsing validates every enum, path, identity,
sequence, and nullability relation at the persistence boundary. SQL selection
does not own numeric hierarchy semantics.

Any file that still combines multiple responsibilities after the change must be
split at these boundaries. Test-only builders belong in focused test support,
not production modules, and production APIs do not accept test fixture shortcuts.

## P07-S14. Behavioral test contract

Tests are authored before each behavior change and assert product-visible state,
not planning bookkeeping. The required focused behaviors are:

### P07-S14.1. Model and schema

- clean/changes-requested outcome matrix and report-forbidden cases;
- unknown-field denial at every closed level;
- zero, one, 64, and 65 finding boundaries;
- summary 1/512/513-byte, detail normalized-empty/16,384/16,385-byte, and 1 MiB
  aggregate boundaries using multibyte UTF-8 where relevant;
- CRLF/CR normalization and disallowed control characters;
- arbitrary wire order normalizes to typed numeric path order;
- duplicate section targets reject even when severity or text differs; and
- generated MCP schema and help show the exact new request/result/page contract.

### P07-S14.2. Public decision behavior

- a real service clean flow completes then accepts with one clean report and
  reads back the same evidence;
- a real service changes-requested flow returns directly with normalized
  findings and reads back all authored fields and bindings;
- a target in another snapshot, revision, section, workspace, or project
  rejects without mutation;
- exact retry after a simulated lost response returns the same cursor and IDs;
- semantically equal findings in a different wire order are the exact retry;
- changed text, severity, outcome, or disposition for the retry key rejects;
- retained open findings block clean acceptance before evidence insertion;
- correction resolution, corrected-candidate publication, selective
  invalidation, and clean acceptance preserve existing lifecycle behavior; and
- unrelated workspace/project findings and evidence remain unchanged;
- both administrative correction operations return and release a planning-review
  action through the dedicated administrative event, create no report records,
  and preserve replacement-author/lifecycle behavior; and
- administrative recovery rejects stale, terminal, missing-candidate, and
  unauthorized cases without report or lifecycle mutation.

### P07-S14.3. Atomicity and replay

- fault injection after evidence insertion, after one finding, after assignment
  transition, and before projection metadata update rolls back the whole event;
- restart after committed success recovers the exact receipt and complete pages;
- projection rebuild produces byte-equivalent relevant status and receipt;
- malformed report order, IDs, bindings, result, retry digest, or lifecycle
  reconciliation in an event fails closed as corrupt ledger; and
- historical report-free returned/accepted event fixtures still replay.

Migration evidence also proves that canonical v5 opens migrate atomically to
the exact v6 contract, empty databases start directly at v6, altered/unknown v5
schemas reject, a forced migration failure leaves the complete v5 database and
metadata unchanged, concurrent opens cannot observe mixed schema state, and
pre-P07 unlinked records remain readable without fabricated associations.

### P07-S14.4. Bounded read behavior

- independent finding and evidence pages cover 0, 1, 128, and 129 rows without
  duplicates or omissions;
- child-scope pages include each returned planning finding's originating
  evidence and only the report's matching child-scope finding identities;
- repeated reports for one snapshot remain attributable to their own evidence
  identities, and reports confined to sibling scopes are excluded;
- page totals ignore cursors and `next_after` is exact;
- cursor scope and UUID validation reject malformed or cross-scope requests;
- a role mutation between pages produces `stale_review_cursor`, while an
  unchanged cursor completes a stable walk;
- 129 current findings no longer make ordinary status corrupt and produce the
  exact 128-item prefix/count/truncation contract;
- compact counts equal the JSON current-state partition from the same read; and
- public submission reaches the existing dashboard finding summary without
  direct database seeding.

### P07-S14.5. Production boundary

At least one clean report, one changes-requested report, one exact retry, one
invalid report, and one paged read pass through the real MCP router. Raw stdio
conformance proves request decoding, structured content, compact status counts,
and structured failure envelopes. No test receives credit from a list of test
names, plan identifiers, coverage counts, source parsing, or private row seeding
when the behavior is publicly reachable.

## P07-S15. Verification contract

Applicable focused module and MCP tests run before the repository-wide gates.
The final candidate must pass the repository's configured offline locked format,
test, Clippy, release-build, help, and print-path commands. No additional tool or
download is required.

The initiative is platform-neutral Rust and SQL over existing abstractions. No
new Windows-only behavior is claimed or required. Existing platform-specific
tests remain applicable through the ordinary repository gates.

Review evidence includes the exact accepted specification digest, reviewed
sequence digest, cycle/task candidate SHA when implementation is later
authorized, and actual command outcomes. Those planning and publication facts
are workflow evidence only; product tests never inspect them.

## P07-S16. Dependencies, schema, documentation, and root handoff

- Package identity remains `surgeist-agent` 0.8.0 unless a later authorized
  release decision changes it.
- Rust edition remains 2024 and MSRV remains 1.97.
- Dependencies, features, build targets, and `#![forbid(unsafe_code)]` remain
  unchanged.
- Database schema identity becomes `surgeist-agent:coordination:v6`. The only
  new data relation is
  `coordination_planning_review_report_findings(workspace_id, evidence_id,
  finding_id, ordinal)`. Its primary key is `(evidence_id, ordinal)`,
  `(evidence_id, finding_id)` and `finding_id` are unique, ordinal is 1 through
  64, and append-only update/delete triggers follow the existing purge-guard
  convention. An index supports workspace/evidence and workspace/finding
  lookups. No existing table or column is repurposed.
- Empty databases are created directly from the compiled v6 schema. Opening an
  exact canonical v5 database performs one in-place additive migration while
  the existing database-family initialization owner excludes competing handles
  and before a runtime/store handle is published. The migration validates the
  stored v5 identity and exact compiled v5 schema digest, creates the relation
  and its index/triggers, validates the resulting exact compiled v6 contract,
  and updates identity/digest metadata last in the same transaction. Any failure
  rolls back to byte-for-byte logical v5 state; altered, partial, unknown, or
  future schemas fail closed with the existing schema error. A second opener
  observes either complete v5 before the owner begins or complete v6 after it
  commits, never a mixed contract.
- The compiled canonical v5 DDL/digest remains private migration input and test
  fixture, not an accepted runtime target after migration. Existing v5 findings
  and evidence remain unlinked because no reliable association exists; migration
  never guesses. Historical role events and those records remain readable under
  the explicit legacy-null contracts in P07-S10. New event variants are additive
  and old report-free variants are replay-only.
- `README.md`, compiled MCP help/schema expectations, bundled plugin guidance,
  and any affected agent-facing examples must describe the report decision,
  exact retry, and JSON page contract without presenting the dashboard as an
  authority.
- Source in this leaf remains authoritative. The root repository owns product
  API generation and all generated API audit artifacts. After a clean published
  leaf implementation exists, root integration is a separate explicit handoff
  to promote the gitlink and refresh any root-owned MCP contract artifacts. P07
  does not write those files.

## P07-S17. Rejected alternatives

1. **Keep free-form `summary` as the report.** Rejected because it cannot bind
   findings to immutable revisions/sections, enforce bounds, support selective
   invalidation, or return server-owned identities.
2. **Persist on `reviewer_verify`.** Rejected because verification is read-only
   and may run repeatedly; the coordinator decision is the existing mutation
   and lifecycle boundary.
3. **Attach an optional report to historical event variants.** Rejected because
   `None` would remain representable for newly created accepted/returned events.
   Separate new variants preserve history and make new event completeness
   structural.
4. **Require callers to presort findings.** Rejected as needless agent-facing
   ceremony. Server normalization makes equivalent reports idempotent while
   typed ordering remains deterministic.
5. **Use lexical path order.** Rejected because canonical hierarchy identifiers
   are variable width and their domain ordering is numeric.
6. **Expose only the existing 128-item summary vector.** Rejected because durable
   authored detail and evidence would not be independently readable and valid
   repeated reviews could make status fail.
7. **Add arbitrary as-of history.** Rejected for P07 because it requires a new
   temporal projection for resolution state. Cursor-pinned current pages provide
   a stable bounded read over the v6 projections and fail explicitly on drift.
8. **Invalidate every prior finding on a new report.** Rejected because revision
   membership and explicit resolution already own whether evidence remains
   relevant; blanket invalidation would hide retained blocking findings.
9. **Create a second dashboard review model.** Rejected because the existing
   projection is authoritative and the agent-facing MCP JSON read supplies full
   detail.
10. **Force administrative recovery to invent a changes-requested finding.**
    Rejected because releasing an interrupted reviewer is not evidence that a
    document section is defective; recovery has its own explicit event and no
    review disposition.
11. **Derive report association by scanning event JSON on every read.** Rejected
    because a durable projection relation gives bounded indexed attribution,
    replay validation, and child-scope selection without making ledger-JSON
    search part of the public read path.
12. **Revive a planning kernel or coverage inventory first.** Rejected because
    neither is necessary to model, persist, replay, or test the product behavior
    and both would turn planning bookkeeping into runtime authority.

## P07-S18. Initiative acceptance criteria

P07 is complete only when:

1. every valid authored planning-review acceptance or return carries the closed
   report defined in P07-S05, administrative recovery follows P07-S09.4, and
   invalid combinations fail without effect;
2. canonical normalization, bounds, duplicate rules, and frozen-snapshot
   bindings satisfy P07-S06;
3. evidence, findings, lifecycle state, reservation effects, and receipt commit
   in the single event transaction defined by P07-S07;
4. exact and changed retry behavior satisfies P07-S08 across restart and replay;
5. new events replay strictly while historical v5 events remain readable as
   specified in P07-S09;
6. scoped JSON pages and the bounded existing summary satisfy P07-S10 for more
   than 128 records without unbounded output or silent page drift;
7. the dashboard remains a current read-only consumer as specified in P07-S11;
8. every condition in P07-S12 is represented by typed control flow and focused
   behavioral evidence;
9. production and test code follow the concern boundaries in P07-S13;
10. the tests in P07-S14 demonstrate public behavior without completion
    inventories or planning identifiers;
11. all applicable P07-S15 verification passes with no new dependency or unsafe
    allowance; and
12. the v5-to-v6 migration and exact report-link projection satisfy P07-S16;
    documentation and later root handoff remain within that boundary.

Completion of P07 does not authorize a cycle plan, implementation dispatch,
commit, publication, root promotion, or product API refresh. Those actions begin
only after separate user authorization.
