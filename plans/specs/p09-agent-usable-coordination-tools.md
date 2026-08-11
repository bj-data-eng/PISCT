# P09 Agent-Usable Coordination Tools — Tentative Specification

## P09-S00. Administrative status

This specification is tentative. It records the issue-tool, central
coordination-loop, document-search, and MCP protocol-baseline decisions resolved
through direct user discussion and source inspection, but it is not reviewed
planning authority and does not authorize implementation. No implementation
sequence or cycle plan may consume it until the remaining coordination-tool
families have been evaluated, the initiative boundary is finite, and a
`surgeist-planning-reviewer` returns a clean verdict on the resulting semantic
revision.

This revision settles the issue domain, the agent-facing contract of the
`status -> next -> prompt -> verify -> submit` loop, `document_search`, and the
cross-tool rule for choosing concise text versus structured control results.
It also fixes the locator-first presentation that later read-family contracts
must use and the RMCP `3.1.2` / MCP `2026-07-28` transport baseline that every
P09 tool contract targets. `document_read` paging and body selection and the
remaining detailed evidence, navigation, authoring, publication, dashboard, and
administrative contracts remain outside this revision. Later tentative
revisions may add independently resolved tool-family sections to the same
initiative; they must not reinterpret settled decisions without recording the
changed behavior explicitly.

## P09-S01. Outcome

P09 makes the local coordination MCP efficient and intelligible for autonomous
agents while preserving separate human-oriented dashboard and CLI views. For issues,
an agent can create one or hundreds of records atomically, recognize every
returned issue without another read, search by narrative and structured facts,
read complete current state and history, apply atomic updates, and recover from
stale state by copying exact continuation or structured recovery arguments.

P09 upgrades the official Rust MCP SDK from RMCP `2.2.0` to `3.1.2` and makes
MCP `2026-07-28` the sole canonical protocol contract. The transport uses modern
stateless discovery and self-describing requests rather than the retired
`initialize` / `notifications/initialized` handshake. This changes protocol
lifecycle, not Surgeist's durable coordination state or authenticated local
runtime ownership.

The issue contract has these observable properties:

1. UUIDv7 remains the only persistent issue identity; no caller-assigned,
   sequential, slug, or human-readable issue identifier exists.
2. Every mutation result includes a title-first current issue summary rather
   than returning an opaque identity receipt.
3. Search results include title, bounded contextual excerpt, state, priority,
   labels, attachment, revision, and comment count, place opaque identity last,
   and emit the shared concurrency cursor once per page.
4. Expanded reads include the complete current issue, structured attributes and
   references, and an immutable ordered activity timeline.
5. One create request can atomically create a bounded issue log containing
   hundreds of rows, including the 388-row public-comparison census use case.
6. Narrative body, open normalized labels, bounded canonical JSON attributes,
   and typed references support different issue-log use cases without a global
   issue-type taxonomy.
7. Each operation has one canonical representation selected by its semantics,
   never by a `summary` versus `json` request flag. Scan-heavy discovery and
   reading use concise locator-first text; mutations, reservations, exact
   guards, receipts, and recoveries use closed structured results. Neither form
   is duplicated into the other.
8. Issue pagination, mutation guards, retry results, and failures carry directly
   reusable arguments for mechanical continuation or recovery instead of
   requiring an agent to reconstruct them from prose.
9. Issue mutations remain independent from planning findings, documents, tasks,
   assignments, reviews, and lifecycle transitions.
10. Current state, search projections, activity, and receipts rebuild exactly
    from the authoritative role ledger and fail closed on corruption.

`surgeist-agent` owns the entire issue model, MCP contract, local persistence,
search projection, compact rendering, dashboard read model, tests, and guidance.
This standalone repository requires no root-facade integration or cross-crate
handoff.

## P09-S02. Scope and non-goals

### P09-S02.1. Included

- Replacement of the current `coordinator_issue` mutation union and current
  `issue_read` list/detail contract with an agent-oriented issue tool family.
- Single and bounded bulk issue creation through the same atomic operation.
- Full-text and structured issue search with cursor-pinned deterministic pages.
- Expanded issue readback with complete current content and immutable activity.
- Single and bounded bulk issue updates, including edits, comments, and state
  transitions.
- Title-first mutation and expanded-read results plus locator-first search,
  status, prompt-section, compact, and dashboard views.
- Open normalized labels, bounded canonical JSON attributes, and typed
  references.
- Structured continuation, mutation-guard, exact-retry, and recovery objects.
- Canonical persistence, replay, rebuild, purge, restart admission, raw MCP
  transport, compiled discovery/help, dashboard projection, documentation, and
  bundled skill alignment for the issue family.
- Agent-oriented results for `coordinator_status`, `coordinator_next`,
  coordinator/worker/reviewer prompt and verification, and
  `coordinator_submit`.
- Meaning-first assignment, scope, verification, and transition cards.
- One concern-selected canonical representation across the central loop:
  concise text for scan-heavy state and prompt views, closed structured output
  for state-changing or guard-bearing control results, and no duplicate form.
- Explicit distinction among mechanical continuations, legal operation
  affordances, agent decisions, non-tool work, and terminal state.
- Receipt-backed exact retry for every coordinator submission outcome.
- Explicit-basis document search across titles, section headings, and bodies
  using literal matching or Turso-native regular expressions.
- Git-like one-line document/section hits, match-centered excerpts, explainable
  deterministic ordering, and cursor-pinned pages without repeated cards.
- A shared locator-first line discipline for issue search, status inventories,
  review findings, prompt document sections, dependency/evidence inventories,
  and later document reads wherever repeated structured keys add no authority.
- RMCP `3.1.2`, the MCP `2026-07-28` stateless lifecycle, `server/discover`,
  per-request protocol/client/capability metadata, modern list-result cache
  hints, current result/error semantics, and complete direct/raw conformance.
- Adaptation of the shared local runtime and every Rust/Node MCP harness so
  application authentication remains explicit without relying on an MCP
  handshake or protocol session.

### P09-S02.2. Excluded

- A human-readable issue number, slug, key, or caller-assigned persistent ID.
- A fixed global issue-type enum or a required taxonomy shared by every issue
  log.
- Automatic issue-to-task, issue-to-finding, or issue-to-planning conversion.
- Automatic lifecycle blocking, reopening, assignment, review, or publication
  effects from issue state, priority, labels, or attributes.
- Silent duplicate merging, automatic deduplication, or implicit relationship
  inference. Search may expose possible matches; the caller decides whether they
  are duplicates.
- External issue services, remote synchronization, notifications, users,
  authentication, webhooks, sprints, estimates, due dates, or wall-clock SLAs.
- A general document database or arbitrary replacement of relational lifecycle
  state with JSON.
- Turso experimental custom types, including the experimental strict-table
  `json` and `jsonb` column types.
- Backward-compatible MCP aliases, schema migration for pre-P09 databases, or
  preservation of development-only database contents. An incompatible existing
  catalog is rejected explicitly and never overwritten silently.
- Detailed request, paging, and mutation changes to `document_read`, standalone
  Git evidence, commit validation, dashboard navigation, compiled help,
  administration, or authoring/publication in this tentative revision. Those
  later audits are already bound by the locator-first presentation invariant.
- Streamable HTTP, HTTP routing infrastructure, OAuth, protocol Tasks, MRTR
  input-required flows, sampling, elicitation, roots, logging, subscription
  products, or legacy lifecycle compatibility. P09 adapts only the existing
  local stdio/custom-stream server surface.
- A root repository change, API artifact, gitlink, sibling dependency, Cargo
  dependency other than the explicit RMCP upgrade and a direct declaration of
  Turso's already-locked Rust regex engine, new feature, CI workflow, repository
  hook, or any Surgeist-owned `unsafe` code.

## P09-S03. Current evidence and confirmed usability defects

### P09-S03.1. Issues

The current issue persistence and concurrency foundation is strong. The server
owns UUIDv7 issue identity and immutable P/I/S/C/T attachment. Each issue has a
positive revision, the workspace has a cursor-pinned issue projection, writes
are receipt-backed, exact retries recover lost responses, changed stale requests
have no effect, activity is immutable, and restart/rebuild validation fails
closed.

The current agent-facing surface does not expose that foundation effectively:

- `coordinator_issue` mutates exactly one issue per call.
- `IssueMutationResult` returns issue ID, path, operation, revision, cursor,
  state, and priority, but omits the title and all narrative content. A caller
  cannot identify what it just created from the result.
- `issue_read` list rows include title but no body excerpt, labels, structured
  classification, references, or relevance evidence.
- `issue_read` detail includes title, detail, and history, but its compact
  rendering leads with path, cursor, UUID, and internal sequences rather than
  the issue's meaning.
- The caller selects `summary` or `json`; summary withholds typed content while
  returning both would duplicate tokens. An agent-facing operation needs one
  canonical representation appropriate to its semantics.
- Pagination returns cursor and last identity as separate facts that a caller
  must reconstruct into a continuation request.
- A stale failure names cursor or revision values but does not provide a complete
  current mutation guard or directly reusable recovery call.
- There is no bulk creation, full-text search, labels, generic structured
  attributes, or typed evidence/reference model.

GitHub issue search supplies useful evidence for information hierarchy without
defining this contract. Its issue cards lead with repository and title, then a
body excerpt and labels, then author/activity/state, and display the issue number
last. Its expanded issue view leads with title and state, exposes the complete
body, places classification nearby, and presents comments and changes as a
timeline. P09 adopts that meaning-first hierarchy but uses deterministic typed
MCP structures rather than reproducing GitHub's product model or UI.

### P09-S03.2. Central coordination loop

The current lifecycle, assignment, verification, and submission invariants are
strong, but their public results expose storage-oriented facts rather than an
agent-ready explanation:

- `coordinator_next` returns `AssignmentView` as structured data only. It
  includes path, generation, role, action, stage, state, digests, policy, and
  repository basis, but omits the entity title, objective, checkout disposition,
  selection reason, and prepared role-specific prompt request.
- coordinator, worker, and reviewer prompts contain a strong frozen semantic
  envelope, but the caller must choose `summary` or `json`. Their return
  contracts list field names while follow-up verification guards must still be
  reconstructed.
- coordinator, worker, and reviewer verification expose complete check facts,
  but do not lead with an agent-oriented passed, failed, incomplete, or unsafe
  cleanup explanation. They do not distinguish mechanical retry data from
  decisions or non-tool remediation.
- `coordinator_submit` returns the generic `OperationResult`. For ordinary
  submissions its identifying content is path, operation, cursor, context, and
  a detail such as `Completed`; it omits the entity title, assignment meaning,
  before/after lifecycle transition, and resulting legal affordances.
- ordinary submission is advertised as non-idempotent and tells the caller to
  inspect status before retrying. That makes a lost response an avoidable
  reconciliation problem even though the submitted generation, context, and
  normalized outcome already provide a bounded command identity.
- default `coordinator_status` combines lifecycle, parent reopen, planning,
  assignments, gates, findings, review pages, Git evidence, and operation
  recovery in one result. Its compact output describes all of those facts but
  does not lead with scope meaning, attention items, blockers, or legal
  affordances.
- status, prompt, and verification repeat the `summary` versus `json` choice,
  while `next` and `submit` return structured-only results. One logical loop
  therefore has inconsistent MCP framing.

These are presentation and protocol-usability defects. P09 does not weaken the
deterministic selector, frozen assignment authority, accepted-tree verification,
Git ownership, lifecycle transition table, or corruption checks that produce
the facts.

### P09-S03.3. Document search

The current search correctly treats SQL wildcard characters as literal input,
holds one deferred read transaction, validates candidate count and identity
bytes before materialization, sorts the complete draft/revision union before
limiting, uses numeric hierarchy ordering, and excludes the first omitted row
from its payload charge. Its agent contract remains too ambiguous and lossy:

- `include_revisions` mixes mutable drafts with every immutable revision instead
  of naming an authoritative document basis. Repeated historical content can
  dominate results, while an implementation agent cannot request the exact
  snapshot frozen into its assignment.
- search covers section headings and bodies but not document titles;
- the only query is one ASCII-case-insensitive literal substring;
- results do not expose an immutable revision or current-draft path plus section
  locator as one compact discovery line, nor bind multi-page draft results to
  one exact generation set;
- excerpts truncate the selected heading or body from byte zero rather than
  around the match, so a body result can omit the text that caused the match;
- ordering is canonical path, revision, and section UUID rather than an
  explainable semantic field priority followed by document tree order;
- a `truncated` boolean exposes no cursor-pinned continuation or basis digest;
  and
- the retained-candidate payload gate charges complete source heading/body bytes
  even though the result returns only a bounded excerpt.

Turso `0.8.0-pre.1`, pinned by this repository, natively registers SQL
`REGEXP` with Rust regex semantics. Invalid patterns return SQL null rather than
a diagnostic. P09 uses that native operation through bound parameters and adds
an explicit validity signal to the existing aggregate search statement; it does
not introduce a custom query grammar, parser, AST, fuzzy matcher, embedding
model, or raw SQL surface.

### P09-S03.4. MCP protocol baseline

The repository currently declares RMCP `2.2.0`. Its Rust and JavaScript raw MCP
clients send `initialize` with protocol `2025-06-18`, send
`notifications/initialized`, and pin the returned initialization object. The
service does not itself select MCP `2026-07-28`; the old client handshake decides
the tested negotiated version.

The current upstream stable Rust SDK baseline is RMCP `3.1.2`. RMCP 3 implements
MCP `2026-07-28`, whose core lifecycle removes `initialize`,
`notifications/initialized`, and protocol sessions. A client may discover server
capabilities with `server/discover`; every subsequent request carries its
protocol version, client information, and capabilities in request metadata.
The release also makes list results explicitly cacheable, moves Tasks to an
extension, introduces MRTR-aware result envelopes, permits general JSON Schema
2020-12 output roots and JSON structured content, and uses standard invalid
parameters for missing resources.

This repository already requires Rust `1.97`, above RMCP 3's Rust `1.88`
minimum. It uses local stdio and authenticated custom byte streams rather than
Streamable HTTP, OAuth, Tasks, sampling, roots, or logging. The material P09
migration surface is therefore the SDK API, lifecycle/discovery, per-request
metadata and authority, resource/tool result models, deterministic cache hints,
and the direct/raw conformance harnesses—not HTTP deployment or identity
infrastructure.

## P09-S04. Agent-usability invariants

### P09-S04.1. Recognize without rereading

Every successful mutation returns the current title-first summary of every
affected issue. A create caller can associate each server UUID with its meaning
from the original response. An update caller can observe final state and revision
without an immediate detail read.

### P09-S04.2. Progressive disclosure

The issue family has three information depths:

| Depth | Required content | Excluded content |
| --- | --- | --- |
| Mutation summary | operation, title, excerpt, attachment, state, priority, labels, identity, final revision, batch cursor | complete body, attributes, references, activity |
| Search row | title, match-context excerpt, attachment, state, priority, labels, identity, revision, comment count | complete body, activity, repeated field names, and match metadata already evident from the excerpt |
| Expanded read | complete current issue, attributes, references, immutable activity page, continuation | unrelated issues |

No depth silently omits a continuation or truncation fact. Search never returns a
complete large body merely because it matched.

### P09-S04.3. One canonical representation per operation

Public requests contain no output-format selector. Each operation or closed
request concern has exactly one success representation selected at schema
design time:

- concise UTF-8 text for browsing, search, inventories, semantic document
  context, and other repeated read rows whose canonical locators already carry
  their identity; or
- closed structured content for mutations, reservations, exact receipts,
  concurrency guards, destructive confirmations, recovery, and other control
  results whose fields are consumed mechanically.

The MCP adapter never returns both representations. A concise text result is the
complete machine contract, not a lossy human summary. A structured result uses
empty text when the transport permits it or one bounded non-semantic
acknowledgement when required. A concern-discriminated tool may have a concise
read variant and a structured recovery variant; callers still never select a
format.

Human-oriented dashboard and CLI views may derive different layouts from the
same semantic read models. No truncation, continuation, guard, or recovery fact
may exist only in explanatory prose.

### P09-S04.4. Mechanical continuations and legal affordances

Every issue-family page with more results returns one complete continuation
accepted by the same tool: the exact `--next` line for issue search or a closed
`next_request` object for expanded activity. Every mutable issue summary returns
a complete mutation guard.
Every uniquely recoverable failure returns a closed `recovery` object naming one
tool and complete arguments; multiple legal recoveries return bounded recovery
options. Human prose explains the problem but is never the only source of
mechanical control-flow data.

This rule does not create a general `next` field. Deterministic state and legal
transitions do not make agent planning deterministic. A result may expose a
bounded, semantically unordered set of complete legal operation affordances; it
must not choose among them, claim they are exhaustive of useful agent work, or
turn an authored/reviewer decision into a server-selected continuation.

### P09-S04.5. Determinism and boundedness

Equivalent normalized requests have one representation. Ordering, tie-breaking,
excerpt derivation, label normalization, attribute canonicalization, batch
correlation, pagination, retries, and errors are deterministic. Every string,
collection, request, result, and retained search candidate has an explicit count
or byte bound. Payload budgets charge only material actually returned.

### P09-S04.6. Locator-first concise views

Every concise row begins with the strongest canonical locator already owned by
the domain. It then contains only state that cannot be derived from that locator,
followed by quoted semantic text. Opaque UUIDs, cursors, generations, digests,
and sequences appear last, once per page, or in a continuation/guard line only
when a subsequent operation actually needs them.

The canonical document locator is:

- `<revision_path> <section_number>` for an active section in immutable
  published content;
- `<document_path> <section_number>` for an active section in the current draft,
  with the draft generation or set digest emitted once in the enclosing page or
  request guard when exact draft state is required;
- `<source> title` for a document title; and
- `<source> @<section_uuid>` only for archived or recovery content that has no
  display number.

A revision path already contains its entity path, so a row never repeats both.
A draft generation is a concurrency guard for the one current draft, not a
user-facing document identity, and is never suffixed to every draft hit. Section
UUIDs are not exposed for ordinarily numbered active sections. A server accepts
the same revision/document path plus section-number locator in the corresponding
follow-up read wherever the basis is immutable or generation-pinned; concise
display cannot be merely cosmetic.

The currently settled and required representations are:

| Surface or concern | Canonical success representation |
| --- | --- |
| `issue_search` | locator-first issue rows with one page cursor line and optional continuation line |
| `issue_read` | one complete structured current issue and activity page |
| issue create/update | closed structured receipt with meaningful issue summaries and exact guards |
| `document_search` | revision/document path, section number or `title`, and quoted excerpt |
| status workspace/scoped overview | bounded locator-first inventory text |
| status planning-review page | revision/document locator, severity/state, quoted finding summary, and finding UUID last when resolution needs it |
| status interrupted-operation recovery | closed structured recovery result |
| coordinator/worker/reviewer prompt | one bounded semantic text block; repeated document context uses document locators and generation appears once |
| `coordinator_next`, verification, and submission | closed structured control result; repeated diagnostic output inside it is not duplicated as a second rendering |

Later tool-family audits must apply the same rule. `document_read`, dependency
topology, Git attribution/evidence, changed-path or drift inventories,
commit-validation diagnostics, and compiled help default to concise locator-first
text unless an exact guard, receipt, recovery, or destructive operation requires
a structured result. This requirement settles presentation economy, not the
still-open request, paging, and mutation semantics of those tools.

Concise views form a small family of domain-specific line grammars. P09 does not
force unrelated records into one universal grammar, add a public AST, or require
agents to parse natural-language prose to recover control fields.

## P09-S05. Issue semantic model

### P09-S05.1. Ownership and phases

| Concept | Owner | Phase |
| --- | --- | --- |
| Authored issue create/update/search/read requests | MCP protocol model | authored |
| Title, body, labels, attributes, references, state, priority, and actions | private issue domain | normalized |
| Workspace, attachment entity, UUIDv7 identity, revisions, cursor, request identity | issue service | resolved/runtime |
| Role events, current issue rows, activity rows, receipts, search rows | issue persistence/reducer | persistence |
| Mutation summary, search row, expanded read, continuation, recovery | issue read/presentation model | protocol/read model |

Authored values never enter a transaction before complete normalization. Protocol
types do not become persistence types. Search excerpts and compact text are
derived read-model values and never become authoritative issue content.

### P09-S05.2. Identity and attachment

`IssueId` remains a server-generated UUIDv7 semantic identity. Request order and
`input_index` correlate a bulk create input with its returned UUID, but neither is
persistent identity. An issue remains immutably attached to one workspace, entity
ID, canonical P/I/S/C/T path, and hierarchy kind. Attachment does not depend on
active lifecycle state and accepts completed or archived entities.

Expanded and search reads resolve identity inside the caller's workspace from MCP
authority. They do not require a caller to resubmit the attachment path merely to
prove a fact already owned by the issue record. Returned issues always include the
canonical attachment path.

### P09-S05.3. Core content

- `IssueTitle`: trimmed, nonempty, no control characters, at most 512 UTF-8
  bytes.
- `IssueBody`: LF-normalized, nonempty after trimming, permits newline and tab,
  no other control characters, at most 16,384 UTF-8 bytes.
- `IssueExcerpt`: server-derived single-line context, no control characters, at
  most 512 UTF-8 bytes, ending with an ellipsis only when truncated.
- `IssueCommentBody`: LF-normalized with the same control rules, nonempty, at
  most 16,384 UTF-8 bytes.
- `IssueTransitionReason`: trimmed, nonempty, no control characters, at most
  2,048 UTF-8 bytes.

Title and body are narrative facts. Labels and attributes classify them; they do
not replace a meaningful title or body.

### P09-S05.4. Labels

An issue has zero through sixteen unique labels. `IssueLabel` is lowercase ASCII,
1 through 64 bytes, begins and ends with an alphanumeric character, and otherwise
permits alphanumeric characters plus `-`, `_`, and `.`. Authored labels are
trimmed and ASCII-lowercased before uniqueness validation. Returned labels use
lexical order.

Labels are open search facets, not identities or a global enum. P09 provides no
color, description, administrator registry, or implied lifecycle semantics.

### P09-S05.5. Attributes

`IssueAttributes` is a JSON object with canonical UTF-8 serialization. It is at
most 16,384 bytes after canonical serialization, depth at most eight, and total
container/scalar node count at most 256. Object keys are nonempty, at most 128
UTF-8 bytes, contain no control characters, and serialize in lexical order.
Values may be null, boolean, JSON number, string, array, or object subject to the
same aggregate limits.

Top-level scalar values and arrays of scalars are eligible for exact structured
search. Nested objects remain readable and text-searchable but are not promised as
indexed exact-filter fields. Attribute semantics belong to the issue producer or
issue-log use case; the coordination plane owns only bounds, canonical form,
storage, search mechanics, and round-trip fidelity.

Attributes are stored as canonical JSON text validated by the Rust semantic
model. P09 does not require Turso's experimental custom `json` or `jsonb` types.

### P09-S05.6. Typed references

An issue has zero through thirty-two unique references from this closed set:

```text
file { repository_relative_path, line_start?, line_end? }
commit { object_id }
issue { issue_id }
hierarchy { path }
url { value }
```

Line values are positive and `line_end`, when present, is not less than
`line_start`. Commit object IDs are normalized lowercase hexadecimal Git object
identities. Issue and hierarchy references must resolve inside the same workspace
at mutation time. A URL is trimmed, at most 2,048 UTF-8 bytes, contains no control
or whitespace characters, and begins with the exact lowercase `https://` scheme.
References are informational evidence and do not create dependencies,
assignments, lifecycle effects, or automatic bidirectional links.

### P09-S05.7. Priority, state, revision, and activity

Priority remains `low | normal | high | critical`. State remains
`open | in_progress | blocked | resolved | closed`. Every issue begins open at
revision one. The complete transition matrix is:

| From | Allowed destinations |
| --- | --- |
| `open` | `in_progress`, `blocked`, `resolved`, `closed` |
| `in_progress` | `open`, `blocked`, `resolved`, `closed` |
| `blocked` | `open`, `in_progress`, `resolved`, `closed` |
| `resolved` | `open`, `closed` |
| `closed` | `open` |

Self-transitions and every unlisted transition are rejected without effect. A
state change always requires a normalized reason.

Activity is the immutable sequence:

```text
created | edited | commented | state_changed
```

An edit atomically replaces title, body, priority, labels, attributes, and
references. A comment appends narrative activity without changing those fields.
A state change records source state, destination state, and reason. Each action
advances that issue's revision once. Activity records actor workspace, role-event
sequence, workspace sequence, resulting state/priority, and operation-specific
content. Event sequence, not an invented wall clock, is authoritative ordering.

## P09-S06. Public issue tool family

P09 replaces the current two issue tools with four explicit operations:

| Tool | Mutation | Purpose |
| --- | --- | --- |
| `issue_create` | yes | Atomically create one or a bounded batch of issues |
| `issue_search` | no | Search narrative and structured current issue state |
| `issue_read` | no | Read one complete current issue and activity page |
| `issue_update` | yes | Atomically edit, comment on, or transition one or a bounded batch of issues |

One item uses the same batch shape as many items. The tool registry, CLI help,
MCP discovery, annotations, closed input/output schemas, raw stdio conformance,
documentation, and bundled skill expose the same four names and semantics.

`coordinator_issue` is retired rather than retained as an alias. `issue_read` is
replaced in place with the identity-oriented expanded contract. This is a
deliberate breaking MCP and public closed-`ToolName` change. P09 has no deployed
consumer compatibility requirement.

## P09-S07. Atomic create contract

### P09-S07.1. Request

```text
IssueCreateRequest {
  expected_issue_cursor,
  items: [1..512] IssueCreateInput
}

IssueCreateInput {
  path,
  title,
  body,
  priority,
  labels: [0..16],
  attributes,
  references: [0..32]
}
```

The complete canonical request is at most 1 MiB. The limit is enforced before
opening the mutation transaction. Every item is normalized and every attachment
and same-workspace reference is resolved before the first event or projection
write.

### P09-S07.2. Atomicity and cursor

One request is one atomic issue-projection generation. Success advances the
workspace issue cursor exactly once regardless of item count. Every created issue
begins at revision one. Any malformed item, missing or foreign
attachment/reference, cursor mismatch, size overflow, event failure, projection
failure, or receipt failure rolls back the complete batch. Two byte-equivalent
normalized items remain two distinct ordered issue-creation intents and receive
distinct server UUIDs.

The normalized request key includes actor and target workspace incarnations,
repository identity, expected cursor, ordered normalized items, and every resolved
attachment/reference identity. Receipt lookup precedes live cursor validation.
An exact retry returns the byte-equivalent original result; a changed request at
the old cursor has no effect.

### P09-S07.3. Result

```text
IssueCreateResult {
  operation: "created",
  issue_cursor,
  created: [IssueCreatedItem]
}

IssueCreatedItem {
  input_index,
  issue: IssueMutationSummary
}
```

Results preserve input order. `input_index` is zero-based ephemeral correlation
metadata. Each `IssueMutationSummary` includes issue ID, title, derived excerpt,
path, state, priority, labels, revision, comment count, and a complete mutation
guard. It does not include the full body, attributes, references, or activity,
which remain available through `issue_read`. Create preflight charges the exact
structured result against a 1 MiB response budget; it rejects the complete
request before mutation when every required summary cannot fit.

## P09-S08. Search contract

### P09-S08.1. Request

```text
IssueSearchRequest {
  query?,
  scope: { path, include_descendants },
  filters: {
    states?,
    priorities?,
    labels_all?,
    labels_any?,
    attributes?: [AttributePredicate]
  },
  sort: "relevance" | "updated_desc" | "created_asc" | "priority_desc",
  limit: 1..128,
  issue_cursor?,
  after?
}

AttributePredicate {
  key,
  operation: "equals" | "contains_any",
  value
}
```

`query` is normalized nonempty text when present. `relevance` requires a query.
Both query and filters may be absent to browse the bounded hierarchy scope with
an explicit non-relevance sort. Filters contain no duplicates or contradictory
values. Query text is at most 2,048 UTF-8 bytes. Present state and priority arrays
contain one through five and one through four values respectively. Each present
label array contains one through sixteen values, and a request contains at most
thirty-two attribute predicates. Attribute predicates target only top-level
scalar values or arrays of scalars.

Narrative search covers title, body, comments, labels, and string attribute
values. Scope uses parsed hierarchy ancestry, never SQL prefix matching. Results
exclude foreign workspaces and include completed or archived attachments.

### P09-S08.2. Ordering and excerpts

Relevance is deterministic for one pinned projection. Ties use updated role
sequence descending and then IssueId ascending. Other sort modes use their named
field followed by IssueId ascending. Priority order is critical, high, normal,
low.

Each result excerpt is derived from the highest-ranked matching field. A title
match uses the beginning of the body as context. A body, comment, or string
attribute match uses a bounded window around the first normalized match. A
filter-only result uses the beginning of the body. The excerpt supplies the
match evidence without repeating matched-field metadata.

### P09-S08.3. Result and continuation

A successful result is one concise UTF-8 text block. Its first line pins the
complete issue projection:

```text
@issues <issue_cursor>
```

Each retained issue then occupies exactly one line:

```text
<path> <priority>/<state> r<revision> c<comment_count> [<labels>] "<title>" "<excerpt>" <issue_uuid>
```

For example:

```text
@issues 117
P01/I06/S01/C10 high/open r3 c2 [api,parity] "Compact read loses section context" "...section numbers are omitted from compact output..." 0198f2a1-3b4c-7d5e-8f90-123456789abc
```

Labels are normalized in canonical lexical order inside one bracketed field;
the empty set is `[]`. Title and excerpt use JSON string escaping and contain no
literal LF. UUID is last because multiple issues can share the same attachment
path and an update or expanded read needs persistent identity. Revision plus the
page cursor form the directly reusable mutation guard. Updated role sequence,
matched-field names, an exact total, repeated keys, and a parallel structured
card are omitted because they add no discovery or control authority.

When another page exists, exactly one final line follows:

```text
--next <issue_cursor> <after>
```

The caller repeats its normalized query and filters with those two values. The
line is the complete mechanical continuation; no structured `next_request` is
duplicated beside it. Any intervening issue mutation produces a structured
stale-projection failure before returning rows.

Result and payload limits charge only the cursor line, retained issue lines, and
optional continuation line, not the first omitted candidate. A page stops
before the first issue line that would exceed the 1 MiB response budget. If no
issue line can fit, the operation fails explicitly rather than returning an
unusable partial record. Zero matches return only the cursor line.

## P09-S09. Expanded read contract

### P09-S09.1. Request

```text
IssueReadRequest {
  issue_id,
  history_after_revision?,
  limit: 1..128,
  issue_cursor?
}
```

Workspace authority comes from the MCP caller context. The request does not repeat
the immutable attachment path. A missing, malformed, foreign-workspace, or purged
identity uses non-leaking structured failure semantics.

### P09-S09.2. Result

```text
IssueReadResult {
  issue_cursor,
  issue: IssueExpanded,
  activity: [0..128] IssueActivity,
  next_request: IssueReadRequest?
}
```

`IssueExpanded` includes issue ID, title, complete body, derived excerpt, path and
kind, state, priority, labels, canonical attributes, references, revision,
comment count, created and updated role sequences, and a complete mutation guard.
Activity is ascending revision and preserves complete operation-specific content.

The first request may omit `issue_cursor`. Any `next_request` is complete and
pins the same projection and issue identity. A changed issue projection returns a
stale failure before returning mixed-epoch activity. Activity retains complete
operation-specific historical content. A creation or edit entry therefore
preserves the title and body that were current at that revision even when they
equal the expanded current issue. This intentional duplication is required for
immutable history and replay.

Structured content has a 1 MiB response budget. The complete current issue is
charged first. Activity entries are charged only when retained; the first
omitted entry is represented by `next_request` and cannot make an otherwise
valid page fail.

Human-facing dashboard and CLI rendering is title-first:

```text
<title>
<STATE> · <PRIORITY> · <labels>
Attached to <path> · revision <n> · <comment count>
<body>
Attributes: <bounded canonical rendering>
References: <bounded typed rendering>
Activity: <bounded operation rows>
ID: <uuid>
```

Cursor and sequence diagnostics appear after semantic content unless a failure or
continuation makes them immediately actionable.

## P09-S10. Atomic update contract

### P09-S10.1. Request

```text
IssueUpdateRequest {
  expected_issue_cursor,
  items: [1..128] IssueUpdateInput
}

IssueUpdateInput {
  issue_id,
  expected_revision,
  actions: [1..16]
}

IssueUpdateAction =
  edit { title, body, priority, labels, attributes, references }
| comment { body }
| transition { state, reason }
```

One issue ID occurs at most once in a batch. Actions for one issue apply in array
order. Each action advances that issue revision once. An edit replaces the entire
editable current record and must change at least one normalized value. A comment
is always immutable activity. A transition follows the closed P09-S05.7 state
matrix and rejects self-transitions.

The complete request is at most 1 MiB. All items, actions, references, live
revisions, and the workspace cursor validate before mutation. Success advances
the workspace issue cursor exactly once. Any failure rolls back every issue and
action in the batch.

### P09-S10.2. Result

```text
IssueUpdateResult {
  operation: "updated",
  issue_cursor,
  updated: [IssueUpdatedItem]
}

IssueUpdatedItem {
  input_index,
  starting_revision,
  ending_revision,
  applied_operations,
  issue: IssueMutationSummary
}
```

Results preserve input order and include the final title-first summary and guard.
Update preflight charges the exact structured result against a 1 MiB response
budget and rejects the complete request before mutation when the required result
cannot fit. An exact normalized retry returns the byte-equivalent result even
after later issue progress. A changed request using an old batch cursor or issue
revision has no effect.

## P09-S11. Shared result models

### P09-S11.1. Mutation summary

```text
IssueMutationSummary {
  issue_id,
  title,
  excerpt,
  path,
  state,
  priority,
  labels,
  revision,
  comment_count,
  guard: { expected_issue_cursor, expected_revision }
}
```

The guard contains exactly the values required to update that issue immediately
after the result. Callers do not infer them from unrelated fields.

### P09-S11.2. Human-facing rendering

Mutation rows render as:

```text
[<state>] [<priority>] <title>
  <excerpt>
  <labels> · <path> · revision <n> · <comment count>
  <uuid>
```

Dashboard and CLI batch rendering includes operation, total affected rows,
resulting workspace cursor, every returned row in input order, and any
truncation fact. It never emits only UUIDs or hides failed correlation inside
prose. This rendering is not duplicated into MCP responses.

### P09-S11.3. MCP framing

Issue create, expanded read, and update return one success with complete
structured content. Their text content is empty when permitted or a minimal
non-semantic acknowledgement when required by the host. Issue search returns
only the P09-S08.3 concise text contract and no parallel structured card. A
success marker is absent or boolean false according to the repository's strict
transport convention. Null, string, number, or true success markers are
invalid. Tool errors retain structured `ToolFailure` content and do not
masquerade as successful issue results.

## P09-S12. Retry, concurrency, and recovery

### P09-S12.1. Cursor semantics

The issue cursor is the version of the complete workspace issue projection, not a
human-facing issue count. It begins at zero and advances exactly once per
successful atomic `issue_create` or `issue_update` request. Reads pin one cursor.
Dashboard reads observe but never advance it.

### P09-S12.2. Mutation guard

Every returned current issue supplies:

```text
IssueMutationGuard {
  expected_issue_cursor,
  expected_revision
}
```

The guard is valid only for that workspace projection and issue revision. Batch
updates use one shared expected cursor and one expected revision per issue.

### P09-S12.3. Error shape

Applicable failures return closed structured data equivalent to:

```text
IssueFailure {
  code,
  message,
  retryable,
  issue_id?,
  path?,
  input_index?,
  submitted_guard?,
  current_guard?,
  recovery?: { tool, arguments }
}
```

The public error matrix includes:

| Condition | Code | Retryable | Recovery |
| --- | --- | --- | --- |
| malformed or over-bound request | `invalid_input` | no | corrected request required |
| unknown or foreign attachment/identity | `authorization_denied` | no | none |
| stale issue cursor | `stale_generation` | yes | complete first-page search or read request |
| stale issue revision | `stale_generation` | yes | complete expanded read request |
| no-op edit or invalid state transition | `coordination_rejected` | no | current issue read when useful |
| changed retry at consumed cursor | `stale_generation` | yes | complete read/search request |
| exact successful retry | success | not applicable | original byte-equivalent result |
| storage interruption before commit | `backend_error` | yes | exact original request |
| commit before response loss | success on exact retry | not applicable | original byte-equivalent result |
| malformed ledger/projection/receipt/search state | `corrupt_ledger` | no | fail closed |

For a stale same-workspace issue, `current_guard` and `recovery` are returned only
after normal authority checks. No error leaks a foreign issue's existence,
attachment, title, or guard.

## P09-S13. Persistence, search projection, and database admission

### P09-S13.1. Relational core and canonical JSON

Core searchable invariants remain relational: workspace, issue ID, attachment,
title, body, priority, state, revision, comment count, and role sequences. Labels
use a normalized relation suitable for exact membership queries. Attributes and
references persist as canonical JSON text and are reconstructed into private
semantic types on every admission boundary.

The schema includes a rebuildable current search projection or index over title,
body, comments, labels, and string attribute values. It stores no authority that
cannot be rebuilt from issue current state and activity. Search-index corruption
or divergence causes startup/rebuild admission failure rather than silently
returning incomplete matches.

### P09-S13.2. Events and receipts

Create and update batches use closed normalized role events containing ordered
issue operations, server-owned identities, resolved attachments/references,
pre-state guards, result revisions, final cursor, and the complete durable
receipt. Reducers validate all pre-state and ordered post-state before applying
current, activity, label, search, and receipt effects.

One mutation transaction contains role-event append, role metadata advancement,
issue projection changes, activity rows, labels, search projection changes,
workspace issue-cursor advancement, and receipt insertion. Interruption before
commit has no effect. Exact retry after commit recovers the receipt.

### P09-S13.3. Greenfield database policy

No existing database content is a compatibility requirement. P09 may replace the
canonical development schema directly and remove obsolete migration code. Fresh
memory and path databases initialize only the new exact catalog. A pre-P09,
partial, modified, unknown, or future catalog fails closed with an explicit
incompatible-schema error and is never deleted, reset, or rewritten implicitly.

Purge removes issue current state, labels, attributes, references, activity,
search rows, metadata, and receipts under the existing guarded transaction. A
new workspace incarnation begins at cursor zero and cannot recover purged
receipts.

## P09-S14. Dashboard, guidance, and authority

The dashboard remains read-only. Its issue view consumes the same issue semantic
fields as MCP search but may use a human-oriented title-first layout. It shows
state/priority/labels/path before UUID and cursor metadata and provides expanded
body, attributes, references, and bounded activity without becoming mutation
authority. Dashboard bounds and global/project retention validate every selected
and omitted source row before emitting a snapshot.

README, MCP reference, conformance guidance, compiled tool help, bundled
coordination skill, and plugin metadata describe the same four-tool issue flow.
They instruct an agent to:

1. search before creating when duplicate risk is material;
2. create one or many issues atomically;
3. retain returned issue summaries and guards;
4. read the expanded issue only when full context or activity is needed;
5. update with the returned cursor/revision guard; and
6. use exact mechanical continuation or structured recovery arguments when
   applicable without treating them as general workflow direction.

Issue content remains evidence and coordination context, not implementation
authority. Accepted intent still enters canonical planning/task/review workflow
before product implementation.

## P09-S15. Code ownership outline

The implementation must preserve focused responsibilities rather than expanding
one mixed issue module:

| Area | Responsibility |
| --- | --- |
| private issue model | normalization, bounds, identity, labels, attributes, references, state transitions |
| issue command service | create/update batch normalization, guards, receipts, atomic orchestration |
| issue reducer/storage | role events, current/activity/label/search projections, replay and corruption checks |
| issue search | query normalization, scope/filter evaluation, ranking, excerpts, paging |
| issue read model | mutation summaries, concise search rows, expanded results, continuations, recoveries |
| issue rendering | deterministic search line protocol and dashboard/CLI views derived from semantic read models |
| MCP adapter/registry | four closed tools, authority, annotations, concern-selected concise or structured framing |
| dashboard projection/UI | bounded read-only consumption of the same semantic summaries |
| conformance/tests | direct, restart/rebuild, raw stdio, discovery/help, dashboard, and corruption evidence |

The central loop adds focused presentation/orchestration responsibilities
without moving lifecycle authority into the MCP adapter:

| Area | Responsibility |
| --- | --- |
| lifecycle/read service | derive point-in-time scope meaning, legal transitions, attention items, and stable before/after facts |
| assignment service | explain deterministic checkout disposition and selection basis |
| verification read model | summarize gate disposition, failed checks, cleanup safety, and reusable guards |
| submission service | receipt-backed exact retry and semantic transition result |
| operation affordance model | represent only complete point-in-time legal calls without prioritizing agent work |
| rendering | derive locator-first prompt/status text and meaning-first dashboard/CLI views from semantic read models |
| MCP adapter/registry | preserve core-loop tool names, remove format branches, and emit each concern's one canonical concise or structured result |

Document search remains decomposed from document reading and editing:

| Area | Responsibility |
| --- | --- |
| search query model | basis, literal/regex normalization, field/kind/archive filters, bounds |
| search basis resolver | assignment, accepted, candidate, draft-set, and explicit-revision guards |
| search selector | parameterized SQL candidate selection, native-regex validity, scan limits |
| search presentation | one-line source/locator/excerpt records, centered excerpts, ordering, paging |
| MCP adapter | authority, closed request schema, line-oriented success framing |
| conformance/tests | basis isolation, regex parity, continuation drift, result budgets, raw stdio |

The protocol migration remains separate from coordination and persistence
authority:

| Area | Responsibility |
| --- | --- |
| RMCP adapter | MCP `2026-07-28` discovery, per-request metadata, typed request/result lowering, cache hints, and error mapping |
| shared runtime leader | own the one writable coordination service/store across all requests and authenticated followers |
| authenticated peer admission | authenticate the local peer and bind it to the live leader without becoming an MCP protocol session |
| request authority | resolve workspace/client authority independently on every request from authenticated transport context and request metadata |
| Rust/Node conformance clients | exercise modern discovery and self-describing requests without `initialize` or hidden session state |

Protocol statelessness never constructs a writable store, database connection
family, runtime leader, or mutation owner per request. A fresh RMCP handler may
be created when the SDK requires it, but it receives the same leader-owned
service state and cannot bypass the existing one-writer Turso transaction
boundary.

Public protocol types remain in the intentional coordination protocol boundary.
Private semantic fields are not made public merely to simplify tests or schema
generation. Source continues to expose no Surgeist-owned `unsafe` code.

## P09-S16. Required behavioral evidence

### P09-S16.1. Semantic model

- Title, body, excerpt, comment, reason, label, attribute, reference, collection,
  depth, node, and byte boundaries at zero, one, exact maximum, and one over.
- Label normalization, duplicate rejection, lexical order, and prohibited forms.
- Attribute canonical round trip, key order, nested bounds, top-level searchable
  scalar classification, and rejection without partial normalization.
- File line ranges, Git object IDs, same-workspace issue/hierarchy references,
  HTTPS URLs, duplicates, and foreign/missing references.
- Every allowed and rejected issue state transition.

### P09-S16.2. Create and update

- One-item and 388-item create success, 512-item boundary success, 513-item
  rejection, and canonical payload byte boundary.
- P/I/S/C/T, completed, archived, similarly prefixed, unknown, malformed, and
  foreign attachment cases.
- Full-batch rollback for an invalid first, middle, or final item and for injected
  failure after each event/current/activity/label/search/receipt boundary.
- One-issue and multi-issue updates; ordered multi-action revision advancement;
  no-op, stale, duplicate issue ID, invalid transition, and payload overflow.
- Cursor advances once per successful batch and never on any rejection.
- Exact retry before and after later progress, changed retry, commit-before-ack,
  process restart, and byte-equivalent durable receipt readback.
- Every mutation result contains the correct title, excerpt, labels, final state,
  final revision, input index, and directly reusable guard.

### P09-S16.3. Search and expanded read

- Title, body, comment, label, and string-attribute matches with deterministic
  match reasons and excerpts.
- Exact path and parsed-descendant scope without sibling-prefix or workspace
  leakage.
- State, priority, label-all, label-any, scalar attribute, array attribute, and
  intersection filters.
- Relevance and every explicit sort with deterministic IssueId tie-breaking.
- Limits 1 and 128, empty pages, cursor headers, continuation membership, stale
  cursor, omitted-candidate payload accounting, and byte-exact reusable
  `--next` lines.
- Expanded read without caller-supplied path, complete current fields, immutable
  ascending activity, history continuation, current guard, and foreign identity
  non-leakage.
- Search/read operations perform no writes.

### P09-S16.4. Persistence and presentation

- Fresh database, file restart, full rebuild, purge/reincarnation, exact receipt
  replay, malformed batch event, revision gap, cursor gap, label/attribute/
  reference drift, search-projection drift, and transaction rollback.
- Issue search lines contain every identity, title, excerpt, state, priority,
  label, revision, comment count, cursor, and continuation fact without repeated
  field names or parallel structured content; mutation and expanded reads retain
  their complete structured contracts.
- Dashboard and CLI rendering derives from the same read model, is title-first,
  and places UUID/cursor/sequence diagnostics after semantic content.
- Raw stdio proves discovery, help, closed schemas, create/search/read/update,
  exact retry, stale recovery, bulk bounds, and zero surviving child processes.
- Dashboard proves the same summaries, complete expanded content, bounds,
  corruption rejection, and no write authority.
- Existing planning findings, task eligibility, documents, lifecycle, parent
  reopening, review evidence, and publication behavior remain byte-equivalent
  under issue-only operations.

### P09-S16.5. Central coordination loop

- Status workspace discovery and scoped overview lead with titles, lifecycle
  meaning, attention items, blockers, and current assignments rather than
  cursors, digests, or exhaustive evidence.
- Status review and recovery detail remain separately bounded and never inflate
  the default overview.
- Every new, resumed, and existing checkout returns the correct title,
  objective excerpt, checkout disposition, stable selection reason, frozen
  guard, and role-specific prompt affordance.
- Coordinator, worker, and reviewer prompts return complete bounded semantic
  text with exact guard lines, without a format request field or duplicated
  structured content.
- Verification produces passed, failed, incomplete, and incomplete-cleanup
  summaries with exact agreement to detailed check results and no false submit
  affordance.
- Reviewer choices, authored content, repository remediation, publication
  attestation, and parent reopen intent remain explicit decisions or required
  work rather than server-selected continuations.
- Every ordinary and planning-review submit outcome has exact durable retry,
  changed-retry rejection, commit-before-ack recovery, restart readback, and
  semantic before/after transition evidence.
- Available-operation arrays contain only complete requests legal at their
  recorded basis, have deterministic byte ordering, and do not claim semantic
  priority or completeness over non-tool agent work.
- Raw stdio proves exact concise framing for status browse and prompt concerns,
  complete structured framing for next, verification, submission, and recovery,
  no duplicated representation, and strict success/error markers.
- Existing action selection, authority, gate persistence, Git ownership,
  lifecycle transitions, restart admission, and rebuild behavior remain
  semantically unchanged except for generalized submit receipts.

### P09-S16.6. Document search

- Literal percent, underscore, backslash, ASCII case, non-ASCII exactness, empty,
  maximum, and over-bound query cases.
- Native regex anchors, grouping, alternation, repetition, character classes,
  Unicode, inline flags, invalid syntax, maximum pattern bytes, and expressions
  that exceed candidate or scan budgets.
- The aggregate validity sentinel distinguishes invalid regex from a valid
  zero-match expression without a separate query or duplicate search.
- Title-only, heading-only, body-only, and multi-field matches select the exact
  highest-priority field and return its centered excerpt in one compact line.
- Excerpts include zero through five complete surrounding words on each side,
  preserve the selected match under the 256-byte ceiling, escape quote and
  backslash deterministically, and mark every clipped side with `...`.
- Repeated hits from one document repeat only the exact source token, section
  locator, and excerpt; they emit no source cards, indices, headings, kinds,
  field labels, or UUIDs for ordinarily numbered sections.
- Assignment, accepted, candidate, drafts, and explicit-revision bases cannot
  leak content across one another or across workspaces.
- Draft-set or snapshot changes between pages fail stale before returning a
  mixed-basis page; immutable revision pages remain stable.
- Exact semantic ordering precedes canonical numeric path, revision, section
  tree, and UUID tie-breaking and is independent of insertion order.
- Limits 1 and 128, empty successful output, one final `--next` marker containing
  both continuation values, continuation membership, query mismatch, and
  first-omitted-row accounting.
- Candidate count, identity bytes, scanned source bytes, and returned payload
  bytes fail at exact one-over boundaries without partial results.
- Returned-payload accounting charges emitted hit lines and the optional
  continuation line only, never complete source bodies that are not returned.
- Search performs no authoritative write and leaves documents, snapshots,
  lifecycle, issues, findings, assignments, and cursors unchanged.

### P09-S16.7. MCP `2026-07-28` and RMCP 3

- The manifest declares RMCP `=3.1.2`, the lockfile resolves that exact release,
  and all configured
  features compile at repository MSRV without adding an HTTP, OAuth, Tasks, or
  other unplanned feature surface.
- The `server/discover` exchange returns the exact server identity, supported
  protocol, capabilities, tool/resource support, and registered MCP Apps
  extension through the required result/response metadata; no test or production
  path requires `initialize` or `notifications/initialized`.
- Every tool and resource request carries valid protocol, client identity, and
  capability metadata. Missing, malformed, contradictory, foreign, or
  unsupported metadata fails before tool dispatch or workspace disclosure.
- Tool/resource lists and resource reads retain deterministic order/content and
  return the conservative exact cache hints `ttlMs=0` and
  `cacheScope="private"`. Cache metadata never weakens workspace authority or
  caches mutable tool results.
- Text-only concise successes and structured-only control successes follow
  P09-S04.3 under the modern result model without semantic duplication. Missing
  resources use the current standard invalid-parameters mapping.
- MRTR-aware RMCP handler types are adapted completely, but no P09 operation
  returns `input_required`, creates a protocol Task, or invents an interactive
  flow not specified by its tool contract.
- One connection can carry multiple independently self-describing requests, and
  multiple authenticated followers can concurrently read or submit requests
  while exactly one leader-owned Turso mutation owner performs all writes.
- Cancellation, leader shutdown, follower replacement, request failure, and
  malformed metadata leave no peer task, process, pipe reader, transaction, or
  writable database owner alive beyond its authority.
- Direct Rust, raw stdio, authenticated follower, replacement-leader,
  comprehensive, stress, and Node fixtures use the modern lifecycle and prove
  zero surviving processes plus unchanged coordination replay/rebuild behavior.
- No test accepts success merely because RMCP's legacy `serve()` path still
  negotiates an older protocol. Legacy compatibility is incidental SDK behavior,
  not a Surgeist product contract.

## P09-S17. Compatibility, dependency, and artifact effects

- MCP/public Rust: deliberately breaking replacement of the issue tool names,
  requests, results, and closed `ToolName` variants; deliberately breaking
  central-loop result models and removal of their format selectors while
  retaining the established central-loop tool names; deliberately breaking the
  `document_search` request/result while retaining its tool name; deliberately
  breaking replacement of the tested `2025-06-18` initialization lifecycle with
  MCP `2026-07-28` discovery and self-describing requests. Other non-issue public
  contracts are unchanged in this revision.
- Persistence: deliberately breaking greenfield catalog replacement; no migration
  compatibility requirement and no implicit database destruction.
- Dependencies/features: upgrade the direct RMCP dependency and lockfile from
  `2.2.0` to exact stable `=3.1.2` with the existing `schemars` and
  `transport-io` capability surface. No HTTP, OAuth, Tasks, elicitation,
  sampling, roots, logging, or subscription product feature is enabled. Existing
  serde/JSON and Turso SQL capability remain sufficient for issues and the
  central loop. Document regex selection uses Turso's existing native `REGEXP`;
  one direct dependency declaration for the same locked Rust `regex` package is
  permitted only for selected-result match spans and excerpt derivation, not for
  a second selector or custom query language.
- MSRV: unchanged at the repository-declared value.
- Generated artifacts: none owned by this leaf; compiled descriptors and
  conformance fingerprints remain source-derived test expectations.
- Documentation/plugin/dashboard: changed only when an implementation cycle is
  authorized and must remain contract-identical to source.
- Root integration: none; `surgeist-agent` is standalone for this initiative.
- Unsafe: prohibited without exception.

## P09-S18. Rejected material alternatives

- Retain UUID-only mutation receipts: rejected because the caller cannot identify
  what it created or changed without another read.
- Add sequential or human-readable issue identifiers: rejected because identity
  is already solved by server UUIDv7 and presentation is solved by title/excerpt.
- Copy GitHub's issue model: rejected because assignments, milestones, users,
  wall-clock activity, and UI conventions are not required for local agent
  coordination.
- Encode every issue-log use case as fixed relational columns or one issue-type
  enum: rejected because comparison censuses, defects, test flakes, documentation,
  security, and future logs have different classifications.
- Store the complete issue as unconstrained JSON: rejected because identity,
  attachment, state, priority, revision, history, guards, and indexed search
  require domain-owned invariants.
- Adopt Turso experimental `json`/`jsonb` custom types: rejected because canonical
  JSON text supplies the required flexibility without enabling an experimental
  storage contract.
- Preserve separate summary/JSON request modes or duplicate text and structured
  representations: rejected because each operation needs one complete canonical
  form and should not spend a call, branch, or token budget on presentation.
- Change only the requested protocol string while retaining RMCP 2 and the
  initialization handshake: rejected because MCP `2026-07-28` changes lifecycle,
  metadata, discovery, results, caching, and error behavior rather than defining
  a compatible version label.
- Maintain two Surgeist lifecycle/conformance implementations for legacy and
  modern MCP: rejected because no deployed consumer requires compatibility and a
  dual product contract would preserve the session assumptions P09 is removing.
- Treat modern stateless MCP as permission to open one writable coordination
  store per request: rejected because protocol lifecycle and Turso write
  ownership are independent; the existing leader remains the sole writer.
- Add Streamable HTTP, OAuth, Tasks, or MRTR input-required behavior merely
  because RMCP 3 supports them: rejected because capability availability does
  not create a product requirement or expand the local coordination boundary.
- Return only cursor fragments or natural-language retry advice: rejected because
  complete continuation, guard, and recovery objects remove avoidable agent
  reconstruction errors.
- Partially accept a bulk mutation: rejected because partial logs are harder to
  reason about, retry, reconcile, and replay than one bounded atomic intent.
- Silently merge probable duplicates: rejected because similarity is evidence,
  not identity or authority.
- Build a Boolean/pattern query grammar or public AST: rejected because Turso
  already supplies bounded native regex and a second parser/planner creates
  avoidable correctness and security surface.
- Expose raw SQL, raw FTS syntax, or caller-authored predicates: rejected because
  storage syntax is not a stable public contract and must not become query
  authority.
- Retain one `include_revisions` switch over drafts and all history: rejected
  because search basis must identify the semantic document epoch being searched.
- Run a separate regex-validation search: rejected because the existing
  aggregate selection statement can return one native validity sentinel while
  counting candidates in the same stable transaction.
- Return prefix-only excerpts for body matches: rejected because an excerpt that
  omits the matching content is not useful discovery evidence.
- Return nested or columnar JSON search cards: rejected because the canonical
  source token and section locator already carry the useful identity, while
  repeated keys, source tables, indices, and metadata increase agent token cost.

## P09-S19. Tentative issue acceptance

The issue portion of P09 is semantically ready for broader initiative review when
all of these statements remain true after the other tool-family audit:

1. a caller can create the 388-row census in one atomic bounded request and map
   every returned UUID to a meaningful title without a read;
2. mutation summaries, concise search rows, expanded reads, and dashboard/CLI
   views use one meaning-first information hierarchy;
3. narrative, labels, canonical attributes, and typed references represent
   multiple issue-log use cases without a fixed global type;
4. every continuation, mutation guard, exact retry, and recoverable error is
   directly reusable as tool input without interpreting natural-language prose;
5. current state, activity, labels, attributes, references, search, and receipts
   replay and rebuild exactly through one atomic persistence boundary;
6. issue actions remain independent from lifecycle and planning authority;
7. the greenfield schema policy is explicit, fail-closed, and never destroys an
   incompatible database implicitly;
8. all public collections and payloads are bounded, all ordering is deterministic,
   and only returned material consumes response budgets;
9. the four issue tools expose closed schemas, concise search text, and complete
   structured create/read/update results without duplicated representations
   through direct service and raw stdio paths; and
10. source, tests, dashboard, documentation, plugin guidance, and tool help agree
    with only the explicitly authorized RMCP/regex dependency changes and no root
    work or Surgeist-owned `unsafe`.

## P09-S20. Central coordination-loop outcome

The central loop retains these registered tool names:

- `coordinator_status`;
- `coordinator_next`;
- `coordinator_prompt`, `worker_prompt`, and `reviewer_prompt`;
- `coordinator_verify`, `worker_verify`, and `reviewer_verify`; and
- `coordinator_submit`.

P09 changes their request presentation and result contracts without replacing
the lifecycle state machine or adding a second orchestration API. An agent can
recognize the selected work, understand the current scope, carry exact guards,
inspect verification meaning, and observe the effect of submission without
decoding internal identifiers or choosing between human and structured output.

The loop remains intentionally agent-directed. The server deterministically
selects assignments and validates transitions where those are existing product
semantics. It does not infer reviewer judgment, authored content, remediation,
publication intent, parent-reopen intent, or a universal next operation.

## P09-S21. State, affordances, and agent decisions

### P09-S21.1. Deterministic state is not deterministic orchestration

The server is authoritative for:

- current persisted lifecycle, assignment, planning, verification, and recovery
  state;
- the exact guard under which that state was observed;
- the deterministic eligibility and checkout algorithm;
- legal and illegal lifecycle transitions;
- whether a mutation committed and whether an exact retry matches it; and
- uniquely mechanical pagination, retry, or prepared-operation continuation.

The agent remains authoritative for:

- choosing among multiple legal operations;
- deciding when semantic work is ready for verification;
- authoring titles, sections, issue content, review findings, and summaries;
- deciding a review verdict from evidence;
- changing repository content to remediate a failed check;
- deciding whether completed work should be reopened; and
- requesting user authority or performing external work when required.

No result contains a general field named `next`, `recommended_next`, or
equivalent. A state machine fact must not be presented as workflow advice.

### P09-S21.2. Legal operation affordances

Tool-specific results may expose a bounded `available_operations` collection.
Each entry is equivalent to:

```text
OperationAffordance {
  tool,
  arguments,
  effect,
  basis
}
```

`tool` is one exact registered name. `arguments` is a complete closed request
accepted by that tool, not a fragment or placeholder template. `effect` is a
bounded meaning-first description. `basis` carries the relevant cursor,
generation, context, or recovery digest proving why the operation was legal at
the observed point in time.

Affordances obey all of these rules:

1. every listed call is legal at the result's recorded basis;
2. an affordance may become stale after concurrent progress and never promises
   future success;
3. the collection is semantically unordered and expresses no priority;
4. serialization order is deterministic by tool name and canonical arguments;
5. the collection is not exhaustive of useful reasoning or non-tool work;
6. an operation requiring caller-authored content is omitted until complete
   arguments exist; and
7. absence of an affordance never means the agent is forbidden to inspect state
   through another authorized read.

### P09-S21.3. Mechanical continuation and recovery

A singular `continuation` is allowed only when the protocol itself has one
mechanical continuation, such as a next page or the attestation half of an exact
prepared publication. A singular `recovery` is allowed only when one complete
safe recovery request follows from a stable error code and current authority.
Multiple legal recoveries use a bounded semantically unordered collection.

Decision-required and work-required states are explicit data, not incomplete
tool requests:

```text
DecisionRequired {
  decision,
  legal_outcomes,
  required_fields_by_outcome
}

WorkRequired {
  category,
  description,
  verification_guard?
}
```

The public model never fills unknown authored content with null, placeholder
text, or an invented default merely to manufacture a copyable call.

## P09-S22. Shared central-loop presentation

Every central-loop concern has one canonical representation without a
duplicated alternative. The requests contain no `format` field. Workspace
discovery, scoped status overview, planning-review pages, and all three prompt
families are concise text. Assignment reservation, verification, submission,
and interrupted-operation recovery are closed structured control results. Each
form leads with meaning and defers diagnostic identity:

1. entity or scope title, kind, and canonical path;
2. current semantic state or operation outcome;
3. objective, attention, blockers, or transition meaning;
4. legal affordances, decisions, work, continuation, or recovery when present;
5. concurrency guards and verification/publication digests; and
6. internal UUIDs, ledger sequences, repository trees, and diagnostic hashes.

Shared semantic records are embedded in structured tool-specific results or
rendered into their concise concern's exact line grammar rather than wrapping
every operation in an untyped `data` object. Their conceptual forms are:

```text
EntityCard { title, kind, path }
AssignmentGuard { generation, context_digest }
LifecyclePosition { stage, assignment_state? }
TransitionCard { before, outcome, after }
AttentionItem { code, severity, title, detail, guard? }
```

Every collection and string is explicitly bounded. Dashboard and CLI rendering
may consume the same records, but an MCP success contains only its canonical
form. Text concerns carry any page basis or continuation once in an exact guard
line; structured control concerns carry every state, blocker, decision,
continuation, and recovery field mechanically.

## P09-S23. Status contract

`coordinator_status` becomes a closed semantic read rather than one optional
path plus representation flags. Its request selects one of these concerns:

- workspace discovery;
- scoped overview;
- bounded planning-review records; or
- interrupted-operation recovery.

The exact review and recovery page fields remain aligned with their existing
cursor and journal guards. Standalone Git commit/span evidence remains owned by
`git_evidence` and is not embedded in the default status overview.

Workspace discovery leads with registered project title/path cards and the
allocation guard. A scoped overview leads with the requested entity card,
project lifecycle position, parent-reopen state, current planning summary,
current assignment cards, and bounded attention items. It includes counts for
findings, issues, and omitted detail rather than embedding full review history,
issue pages, or commit sets.

Discovery and overview use bounded path-led records. Repeated projects,
assignments, and attention items do not serialize field names, UUIDs, cursors,
or digests on every row. One header identifies the concern and its workspace
cursor/basis. A planning-review page identifies each ordinary finding as:

```text
<revision_path> <section_number> <severity>/<state> "<summary>" <finding_uuid>
```

The finding UUID is last because resolution needs it; section UUID, kind,
revision path decomposition, and repeated document metadata are omitted. A
fallback `@<section_uuid>` is allowed only when the authoritative finding points
to archived or recovery content without a current display number. Review-page
continuation is one final exact guard line.

Attention items use stable semantic codes for conditions such as blocked
assignment, failed or incomplete gate, incomplete process cleanup, requested
review changes, stale candidate, and interrupted Git operation. A status result
may expose complete currently legal read or recovery affordances, but it does
not select the agent's next action.

## P09-S24. Deterministic assignment selection

`coordinator_next` keeps its deterministic reservation and selection semantics.
Its result replaces the storage-oriented assignment-only response with an
assignment card containing:

- entity title, kind, and canonical path;
- role, action, lifecycle stage, assignment state, and objective excerpt;
- checkout disposition: `new_checkout`, `existing_checkout`, or
  `resumed_blocked`;
- a stable selection-reason code and bounded explanation;
- generation/context and planning/check-policy guards;
- repository basis and authorized write paths; and
- the complete role-specific prompt affordance valid at that basis.

Selection reason explains an existing deterministic choice; it does not rank
alternative agent plans. The result does not expose or imply a caller-selectable
alternative assignment list.

## P09-S25. Prompt contracts

Coordinator, worker, and reviewer prompts retain the frozen `PromptEnvelope`
semantics: objective, constraints, acceptance, semantic sections, dependencies,
repository authority, checks, required skill/profile, and return contract. P09
adds the entity title/kind header and emits one bounded semantic text contract,
not complete structure plus a duplicated human rendering.

Repeated relevant-document context uses locator-first records:

```text
<revision_path> <section_number> "<heading>" "<body>"
<document_path> <section_number> "<heading>" "<body>"
```

For a current draft, one enclosing `document_generation=<n>` guard binds all
rows from that draft basis; `@G<n>` is not repeated in each source token. Active
sections omit UUID and kind. Prompt headers and trailers carry the assignment
generation/context, repository basis, check-policy digest, and exact prepared
verification request once. The text grammar is closed and machine-tested; it is
not free-form prose whose control fields must be guessed.

The return contract becomes operationally explicit without choosing an outcome:

- exact assignment guard;
- allowed outcomes for the role/action/stage;
- fields required for each outcome;
- whether a structured review report is required or forbidden;
- whether passing verification is required before a terminal outcome; and
- the complete verification request that will evaluate the frozen check policy.

The verification request is prepared data for use when the agent decides work
is ready. It is not labeled as the next action. Coordinator author prompts retain
their live server-owned creation context; requests needing a new title, edit
batch, review report, reason, attestation, or other authored value remain
decision/work contracts rather than fake complete calls.

## P09-S26. Verification contracts

All three verification tools return a shared meaning-first summary before
detailed check evidence:

```text
VerificationSummary {
  disposition,
  selected_check_count,
  passed_count,
  failed_count,
  omitted_count,
  required_gate,
  cleanup_safety,
  failed_check_ids,
  bundle_digest
}
```

`disposition` distinguishes `passed`, `failed`, `incomplete`, and
`unsafe_cleanup`. `cleanup_safety` preserves every direct or descendant cleanup
failure. `unsafe_cleanup` is never flattened into an ordinary failed check and
never exposes a submit affordance.

Detailed results retain command, class, exit status, timeout, truncation,
cleanup, bounded output, and output digests. Failed results lead with bounded
diagnostic excerpts; large output remains bounded and its omission is explicit.

On failure or incomplete selection, the result returns the exact reusable
verification guard and represents repository remediation or broader check
selection as required work. On a passing coordinator gate, it exposes the
submission guard and legal outcome requirements, not a server-selected verdict.
Worker and reviewer verification provide one complete handoff card containing
the frozen guard, verification summary, and return-contract requirements for the
coordinator; they do not persist a new identity or select a submission outcome.

## P09-S27. Submission contract

`CoordinatorSubmitRequest` retains canonical path, generation, context, outcome,
optional summary, and the stage-specific structured review report. Validation
continues to reject outcomes or report shapes illegal for the frozen
role/action/stage.

Every normalized submission becomes receipt-backed. An exact retry before or
after later workspace progress returns the original byte-equivalent result. A
request with the same consumed assignment identity but changed outcome, summary,
or report fails without mutation. A response lost after commit is recovered by
the exact original request rather than status inference.

The result is a semantic submission receipt containing:

- entity card and frozen assignment role/action/generation;
- submitted outcome and normalized summary;
- assignment state and lifecycle position before and after the transition;
- workspace cursor and relevant resulting review/publication receipt;
- released or retained reservation state;
- durable submission-receipt digest; and
- bounded complete operation affordances legal immediately after the committed
  transition.

The result does not predict which assignment `coordinator_next` will reserve,
automatically invoke it, or label any affordance as recommended. Newly eligible
work remains discoverable through the existing deterministic selector when the
agent chooses to call it.

## P09-S28. Central-loop failure and retry behavior

Central-loop failures use the repository's structured `ToolFailure` boundary and
add complete guards or recoveries only after normal authority checks. Stable
codes distinguish invalid input, unavailable assignment, wrong role, stale
generation/context, failed verification prerequisite, unsafe cleanup,
interrupted Git operation, authorization denial, backend failure, and corrupt
ledger.

Failures obey these rules:

- invalid authored content explains required correction but invents no request;
- stale assignment authority returns the submitted guard and a complete safe
  status or prompt refresh recovery when uniquely determined;
- failed gate submission returns the persisted/current gate summary and the
  verification guard, without selecting how to remediate source;
- incomplete cleanup marks continued execution unsafe and returns no false retry
  or submission affordance;
- interrupted prepared operations expose only journal-valid recovery options;
- backend failure before commit permits exact retry;
- commit-before-ack returns the original success on exact retry; and
- corruption fails closed with no continuation.

No failure leaks another workspace's entity title, assignment, guard, evidence,
or operation state.

## P09-S29. Tentative central-loop acceptance

The central-loop portion is semantically ready for broader initiative review
when all of these statements remain true after the remaining tool-family audit:

1. every result leads with scope or assignment meaning rather than internal
   identity and diagnostics;
2. central-loop requests contain no presentation selector; browse and prompt
   concerns carry complete concise text while reservation, verification,
   submission, and recovery carry complete structured content, with no
   duplicated representation;
3. deterministic checkout remains deterministic while agent planning, authored
   work, review judgment, and reopen intent remain agent-owned;
4. singular continuations exist only for uniquely mechanical protocol steps;
5. available operations are complete, point-in-time legal, semantically
   unordered, bounded, and non-prescriptive;
6. prompt return contracts and verification summaries eliminate manual guard
   reconstruction without inventing authored payloads;
7. every submission outcome is receipt-backed, exactly retryable, and reports
   semantic before/after state;
8. incomplete process cleanup is visible as unsafe and cannot yield a submit
   affordance;
9. existing selection, authority, lifecycle, verification, Git ownership,
   replay, and corruption invariants remain intact; and
10. direct service, raw stdio, compiled discovery/help, dashboard adapters,
    guidance, restart, and rebuild tests agree on the complete contract.

## P09-S30. Document-search outcome and tool boundary

P09 retains the registered `document_search` name and replaces its request and
result shapes. It does not add a second search tool. An agent explicitly selects
the semantic document basis, searches titles/headings/bodies with either literal
text or Turso-native regex, receives stable Git-like hit lines, and continues a
cursor-pinned page without mixing document epochs.

`document_search` remains read-only. It neither creates a persistent search
session nor advances an allocation, issue, document, lifecycle, or role cursor.
Its continuation is derived from the normalized request, basis digest, and last
retained stable position.

This section defines compact document and section references emitted by search.
It does not settle the subsequent `document_read` request, batching, body-page,
or planning-readback contract; that tool remains a separate audit.

## P09-S31. Document-search request

The authored request is equivalent to:

```text
DocumentSearchRequest {
  scope,
  basis,
  query,
  fields?,
  section_kinds?,
  archived?,
  limit?,
  basis_digest?,
  after?
}
```

`scope` is one canonical P/I/S/C/T path. Search uses parsed hierarchy ancestry,
never unvalidated textual prefix semantics. The caller workspace must own the
scope and every selected source.

`fields`, when present, is a nonempty duplicate-free subset of `title`,
`heading`, and `body`. Omission means all three in canonical order. A
`section_kinds` filter is a duplicate-free subset of the existing closed section
kinds and applies to section hits; it does not silently remove a matching
document title. `archived` is `exclude`, `include`, or `only` and defaults to
`exclude`.

`limit` defaults to 32 and is bounded from 1 through 128. `basis_digest` and
`after` are both absent on a first page and both present on a continuation. A
half continuation is invalid. When another page exists, the final output line
supplies both exact values; the caller repeats its otherwise unchanged request.

## P09-S32. Explicit document bases

`basis` is one closed variant:

```text
DocumentSearchBasis =
  assignment { assignment_path, generation, context_digest }
| accepted_snapshot
| candidate_snapshot
| drafts
| revisions { revision_paths: [1..128] }
```

An assignment basis resolves the exact frozen selected snapshot for that
assignment. The search scope must be inside the same registered project and
within the assignment's semantic read authority. A stale, foreign, unavailable,
or report-only assignment fails before revealing document content.

Accepted and candidate bases resolve the corresponding complete project
snapshot containing the scope. They search only immutable selected revisions,
never current drafts or unselected historical revisions. Absence of the
requested snapshot is explicit.

A drafts basis searches current active draft documents at or below the parsed
scope. Its digest frames every selected document identity, generation, content
digest, and archive state in numeric path order. Any relevant edit between pages
makes a continuation stale.

An explicit revisions basis requires unique immutable revision paths in one
workspace and project, each at or below scope. The canonical sorted revision set
and its content digests form the basis digest. The server never interprets this
variant as "all history."

Each hit's source token identifies the resolved immutable revision or current
draft path that produced it. For drafts, the page-level `basis_digest` binds the
exact generation and content digest of every selected current draft; generation
is not repeated as if it were a second user-visible document identity. When
another page exists, the final continuation line returns `basis_digest`; every
continuation recomputes and compares that digest inside its stable read
transaction before selecting a page.

## P09-S33. Literal and native-regex queries

`query` is exactly one variant:

```text
DocumentSearchQuery =
  literal { value }
| regex { pattern }
```

A literal is normalized exactly as the current safe literal search: trim outer
whitespace, require 1 through 256 UTF-8 bytes, escape SQL wildcard characters,
fold ASCII case only, and preserve non-ASCII exactness. It is never
auto-interpreted as regex because it contains punctuation.

A regex pattern is 1 through 1,024 UTF-8 bytes and is passed as a bound parameter
to Turso's native `REGEXP`. Its public syntax and matching semantics are the Rust
regex semantics supplied by the pinned Turso engine: grouping, alternation,
anchors, repetition, character classes, word boundaries, Unicode, and inline
flags are available; backreferences and lookaround are not.

Regex validation is not a separate search or public preflight. The existing
aggregate candidate statement returns a constant validity sentinel equivalent
to `regexp(pattern, '') IS NOT NULL` while it computes candidate count and
identity bytes. Invalid Turso regex returns null and becomes `invalid_input`;
valid zero-match regex returns an ordinary empty result. The candidate predicate
is guarded by the same validity value so an invalid expression cannot cause an
unbounded repeated scan.

The SQL selector remains the search authority. A direct declaration of the same
locked Rust `regex` package already used by Turso may compile the validated
pattern once after selection solely to derive match spans and centered excerpts
for retained rows. It cannot select an additional row, implement another query
language, or disagree silently: any native/direct match disagreement fails the
operation as an internal search inconsistency.

## P09-S34. Stable selection, limits, and paging

Search holds one deferred read transaction across basis resolution, regex
validity, aggregate bounds, candidate selection, retained-row materialization,
match-span derivation, ordering, pagination, and basis revalidation.

The safety budgets are:

- at most 4,096 matched candidates before paging;
- at most 512 KiB of candidate identity metadata;
- at most 8 MiB of selected title/heading/body source bytes scanned or
  materialized for one request; and
- at most 1 MiB of UTF-8 success-output bytes.

Candidate and scan budgets protect evaluation. The response budget charges only
the hit lines and continuation line actually emitted. It never charges a
complete source body merely because a bounded excerpt came from it, and it never
charges the first omitted hit.

More than 4,096 matches or more than 8 MiB of matched source fails
`query_too_broad` without a partial page. A result that cannot retain even one
required hit under the response budget fails explicitly. Otherwise the server
retains up to `limit` and emits one continuation line when more positions
remain. It does not spend output tokens reporting an exact total.

`after` is one opaque canonical position bound to the normalized query, filters,
basis digest, and last returned stable identity. It is not a human identifier or
a caller-authored sort key. A foreign, malformed, nonmember, or query-mismatched
position fails without content. Pagination performs no write.

## P09-S35. Git-like document-search hits

A successful result is one UTF-8 text block. Each hit occupies exactly one line:

```text
<source> <locator> "<excerpt>"
```

Typical output is:

```text
P01/I01/S01/V01 04.02 "...the public comparison identified three unsupported variants in the generated surface..."
P01/I01/S01/V01 07.01 "...the remaining cases require explicit review before publication can proceed..."
P01/I02/S01/V03 title "...public comparison census for the supported agent-facing contract..."
```

`source` is the canonical revision path for immutable content. A current draft
uses its canonical document path, for example `P01/I01/S01/C10`. The drafts
basis digest binds its exact generation for paging, and a later `document_read`
contract must emit the current draft generation once as its read/edit guard.
Source and locator contain no whitespace.

`locator` is `title` for a document-title hit or the canonical display number for
an active section. Archived sections have no display number, so an archived-only
or archived-inclusive search uses `@<section_uuid>` as the exact fallback
locator. The ordinary active-section path contains no UUID.

`excerpt` is one LF-free quoted field. Quote and backslash use JSON string
escaping so every line has one deterministic parse. Starting from the selected
match span, the server includes up to five complete whitespace-delimited words
before and five after it, subject to a 256-byte UTF-8 ceiling. A longer selected
match is clipped safely within that ceiling. Leading or trailing ellipses show
every clipped side. Separate field, heading, kind, match-range, and truncation
metadata are not emitted.

Zero hits is a successful empty text block. When another page exists, exactly one
final non-hit line follows:

```text
--next <basis_digest> <after>
```

The caller repeats its original request with those two continuation values. No
header, total, source table, per-hit draft generation, structured hit array,
duplicated title, duplicated text rendering, or persistent search session
exists. The future `document_read` contract may consume one or a bounded batch
of source/locator pairs; search does not embed a read request into every line.

## P09-S36. Explainable ordering

Search has no opaque relevance score. The stable semantic match classes are:

1. full document-title match;
2. full section-heading match;
3. other document-title match;
4. other section-heading match; and
5. section-body match.

For literal search, full means the normalized field equals the normalized
literal. For regex, full means one native-equivalent match spans the complete
field. A row matching multiple fields uses only its highest class for ordering
and excerpt selection. The line does not label that internal class; the excerpt
supplies the discovery evidence without repeating match metadata.

Ties order by canonical numeric entity path, immutable revision number or draft
position, document section-tree order, and section UUID only as the final stable
tie-breaker. Insertion order and SQL lexical path order cannot affect selection
or paging.

## P09-S37. Document-search failures

Structured failures distinguish:

| Condition | Code | Recovery semantics |
| --- | --- | --- |
| malformed scope, filters, bounds, or literal | `invalid_input` | corrected authored request required |
| invalid native regex | `invalid_input` | pattern error; no search result |
| unknown/foreign source or assignment | `authorization_denied` | no source facts leaked |
| requested accepted/candidate basis absent | `coordination_rejected` | choose an existing basis |
| continuation basis changed | `stale_generation` | repeat the first-page request |
| malformed/nonmember continuation | `invalid_input` | repeat the first page |
| candidate or scan budget exceeded | `query_too_broad` | narrow scope, fields, filters, or expression |
| first required hit exceeds response budget | `response_too_large` | reduce the requested limit |
| native/direct regex disagreement or source drift inside stable read | `backend_error` | fail closed; no partial result |
| malformed authoritative document/snapshot state | `corrupt_ledger` | fail closed |

Recovery requests are returned only after normal workspace and source authority
checks. No error leaks a foreign title, revision, section, basis digest, total,
or match fact.

## P09-S38. Tentative document-search acceptance

The document-search portion is semantically ready for broader initiative review
when all of these statements remain true after the remaining tool-family audit:

1. one explicit basis prevents accidental mixing of drafts, accepted/candidate
   snapshots, assignment authority, and historical revisions;
2. literal input remains literal and native regex requires an explicit variant;
3. regex validity and candidate aggregation occur in one stable search operation
   and distinguish invalid syntax from a valid empty result;
4. no public query DSL, AST, raw SQL/FTS syntax, fuzzy matcher, or embedding model
   exists;
5. every title, heading, or body hit is one source/locator/excerpt line with a
   match-centered bounded excerpt and no repeated card metadata;
6. ordering is semantic, explainable, numeric, stable, and independent of
   insertion order;
7. every page is basis-pinned and, only when needed, supplies one final
   `--next` line without persisting a search session;
8. candidate, identity, scan, and response budgets are independent and charge
   only their own material;
9. each hit repeats only its exact source token, locator, and excerpt; no source
   card, ephemeral index, full read request, or structured/text duplication is
   returned; and
10. direct service, raw stdio, the closed request schema, exact success-line
    grammar, help, guidance, basis drift, bounds, and corruption tests agree
    without root work or Surgeist-owned `unsafe`.

## P09-S39. MCP `2026-07-28` transport baseline

### P09-S39.1. Exact SDK and protocol target

P09 replaces RMCP `2.2.0` with exact stable RMCP `=3.1.2` and targets only MCP
`2026-07-28` as the canonical Surgeist protocol. The manifest retains only the
RMCP capabilities needed by the existing local server and schema generation.
The lockfile records the exact resolved SDK and transitive graph. A newer RMCP
release discovered before executable cycle planning requires an explicit
dependency/API audit and a new specification revision; it cannot silently
replace this reviewed baseline.

Surgeist does not promise protocol compatibility with `2025-06-18`,
`2025-11-25`, or the RMCP legacy initialization lifecycle. Incidental legacy
support inside RMCP is not advertised, documented, or accepted as conformance
evidence.

### P09-S39.2. Modern lifecycle and request authority

The production and conformance clients do not send `initialize` or
`notifications/initialized`. A client may call `server/discover` to retrieve the
server's supported protocol and capability contract. Every later request is
self-describing and supplies MCP `2026-07-28`, client identity, and client
capabilities through the exact RMCP request-metadata model.

The server validates protocol metadata before tool/resource dispatch. Request
workspace authority continues to combine the authenticated local transport
context with the request's Codex workspace metadata. No handler caches client
identity, capabilities, workspace selection, or authorization from an earlier
request on the same stream. Missing or inconsistent metadata cannot inherit a
previous request's authority.

`server/discover`, `tools/list`, and `resources/list` expose only the actual
server capabilities and deterministic compiled inventory. Every cacheable list
or resource-read result uses `ttlMs=0` and `cacheScope="private"`. This preserves
the current always-fresh local behavior and forbids cross-authority reuse while
meeting the modern wire contract. Cache hints never apply to tool results,
workspace state, authorization decisions, or mutable document/issue/status
pages.

### P09-S39.3. One-writer Turso ownership is unchanged

MCP statelessness applies only to protocol lifecycle. The shared runtime leader
continues to own exactly one writable coordination service and Turso mutation
boundary for the configured database family. Every direct or follower request
borrows that leader-owned state. Reads may execute concurrently under the
existing transaction rules; mutations continue through the named serialized
coordination transactions and role ledger.

An authenticated follower connection remains a Surgeist application transport,
not an MCP protocol session. Its bearer-token admission, lease binding,
replacement-leader exclusion, cancellation owner, and shutdown cleanup remain
intact. Neither `server/discover` nor a fresh per-request RMCP handler may create
another runtime leader, writable store, lease, database family, mutation queue,
or detached process owner.

The observable storage contract is unchanged: one writer advances authoritative
state, receipts preserve exact retry, read projections remain cursor-pinned,
restart admission and rebuild remain deterministic, and a replacement leader
cannot overlap a surviving predecessor request.

### P09-S39.4. Result, resource, and extension behavior

All P09 tools use RMCP 3's MCP `2026-07-28` result model. Concise operations
return only their specified text content. Structured control operations return
only schema-valid structured content, which may use any JSON Schema 2020-12 root
per the modern protocol. No operation serializes structured content into a
duplicate text block for legacy compatibility.

Manual resource handlers and macro-generated tool handlers adapt to RMCP 3's
MRTR-aware response types. Current P09 operations complete with ordinary success
or structured failure; they never return `input_required`. Missing resource
identity uses standard invalid parameters. The existing MCP Apps capability is
advertised through the modern extensions contract and its widget resource
remains read-only.

Tasks, subscriptions, sampling, elicitation, roots, logging, and HTTP routing or
authorization capabilities are neither advertised nor implemented. Their SDK
types remain dependency internals and cannot enter the public `surgeist-agent`
front door without a later reviewed specification.

### P09-S39.5. Tentative protocol acceptance

The protocol portion of P09 is semantically ready for broader initiative review
when all of these statements remain true:

1. manifest, lockfile, source, compiled schemas, help, plugin guidance, and raw
   clients agree on exact RMCP `=3.1.2` and MCP `2026-07-28`;
2. no production or conformance path depends on `initialize`,
   `notifications/initialized`, protocol session IDs, or cached handshake
   authority;
3. discovery and every request validate exact modern metadata before workspace
   or tool/resource disclosure;
4. all cacheable list and resource-read results carry exact `ttlMs=0` and
   `cacheScope="private"`, and inventories remain deterministic and bounded;
5. concise and structured successes obey their one-representation contracts
   without legacy duplication;
6. manual and generated handlers compile against the complete RMCP 3 result and
   error model without exposing unplanned MRTR or extension behavior;
7. direct stdio, authenticated follower, concurrent request, cancellation,
   shutdown, and replacement-leader tests prove exactly one writable Turso owner
   and zero surviving request/process owners;
8. authoritative database, ledger, cursor, receipt, restart, and rebuild
   behavior remains byte-equivalent across the protocol migration;
9. the existing repository MSRV, feature boundary, public front door, and
   absolute prohibition on Surgeist-owned `unsafe` remain satisfied; and
10. no Streamable HTTP, OAuth, Tasks, MRTR product flow, root change, or legacy
    compatibility surface is introduced.
