# P09 Agent-Usable Coordination Tools — Tentative Specification

## P09-S00. Administrative status

This specification is tentative. It records the issue-tool decisions resolved
through direct user discussion and source inspection, but it is not reviewed
planning authority and does not authorize implementation. No implementation
sequence or cycle plan may consume it until the remaining coordination-tool
families have been evaluated, the initiative boundary is finite, and a
`surgeist-planning-reviewer` returns a clean verdict on the resulting semantic
revision.

This revision settles only the issue domain and its agent-facing operations.
Existing non-issue tools remain unchanged and outside this revision. Later
tentative revisions may add independently resolved tool-family sections to the
same initiative; they must not reinterpret the issue decisions below without
recording the changed behavior explicitly.

## P09-S01. Outcome

P09 makes the local coordination MCP efficient and intelligible for autonomous
agents while preserving a concise human rendering of every result. For issues,
an agent can create one or hundreds of records atomically, recognize every
returned issue without another read, search by narrative and structured facts,
read complete current state and history, apply atomic updates, and recover from
stale state by copying structured continuation or recovery arguments.

The issue contract has these observable properties:

1. UUIDv7 remains the only persistent issue identity; no caller-assigned,
   sequential, slug, or human-readable issue identifier exists.
2. Every mutation result includes a title-first current issue summary rather
   than returning an opaque identity receipt.
3. Search results include title, bounded contextual excerpt, state, priority,
   labels, attachment, revision, and comment count before opaque identity and
   concurrency metadata.
4. Expanded reads include the complete current issue, structured attributes and
   references, and an immutable ordered activity timeline.
5. One create request can atomically create a bounded issue log containing
   hundreds of rows, including the 388-row public-comparison census use case.
6. Narrative body, open normalized labels, bounded canonical JSON attributes,
   and typed references support different issue-log use cases without a global
   issue-type taxonomy.
7. Every public MCP result supplies complete structured content and a concise
   human-readable rendering simultaneously; callers never choose between
   `summary` and `json` modes.
8. Pagination, mutation guards, retry results, and failures carry directly
   reusable arguments instead of requiring an agent to reconstruct the next
   request from prose.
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
- Title-first mutation, search, read, compact, and dashboard summaries.
- Open normalized labels, bounded canonical JSON attributes, and typed
  references.
- Structured continuation, mutation-guard, exact-retry, and recovery objects.
- Canonical persistence, replay, rebuild, purge, restart admission, raw MCP
  transport, compiled discovery/help, dashboard projection, documentation, and
  bundled skill alignment for the issue family.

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
- Changes to non-issue coordination tools in this tentative revision.
- A root repository change, API artifact, gitlink, sibling dependency, new Cargo
  dependency, new feature, CI workflow, repository hook, or any Surgeist-owned
  `unsafe` code.

## P09-S03. Current evidence and confirmed usability defects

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
- The caller selects `summary` or `json`, although an MCP client benefits from a
  concise text rendering and complete structured content at the same time.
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
| Search card | title, match-context excerpt, attachment, state, priority, labels, identity, revision, comment count, match reasons | complete body and activity |
| Expanded read | complete current issue, attributes, references, immutable activity page, continuation | unrelated issues |

No depth silently omits a continuation or truncation fact. Search never returns a
complete large body merely because it matched.

### P09-S04.3. Structured and human output together

Every MCP success produces:

- one complete closed structured result suitable for tool chaining; and
- one bounded text rendering suitable for a person or an agent's short context.

The text rendering is derived from the structured result and cannot add or omit
state, truncation, or continuation semantics. Public requests contain no output
format selector.

### P09-S04.4. Copyable next operations

Every page with more results returns a complete `next_request` object accepted by
the same tool. Every mutable issue summary returns a complete mutation guard.
Every recoverable failure returns a closed `recovery` object naming one tool and
complete arguments. Human prose explains the problem but is never the only source
of control-flow data.

### P09-S04.5. Determinism and boundedness

Equivalent normalized requests have one representation. Ordering, tie-breaking,
excerpt derivation, label normalization, attribute canonicalization, batch
correlation, pagination, retries, and errors are deterministic. Every string,
collection, request, result, and retained search candidate has an explicit count
or byte bound. Payload budgets charge only material actually returned.

## P09-S05. Issue semantic model

### P09-S05.1. Ownership and phases

| Concept | Owner | Phase |
| --- | --- | --- |
| Authored issue create/update/search/read requests | MCP protocol model | authored |
| Title, body, labels, attributes, references, state, priority, and actions | private issue domain | normalized |
| Workspace, attachment entity, UUIDv7 identity, revisions, cursor, request identity | issue service | resolved/runtime |
| Role events, current issue rows, activity rows, receipts, search rows | issue persistence/reducer | persistence |
| Mutation summary, search card, expanded read, continuation, recovery | issue read/presentation model | protocol/read model |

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
structured result and text rendering against a 1 MiB response budget; it rejects
the complete request before mutation when every required summary cannot fit.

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
filter-only result uses the beginning of the body. `matched_fields` names the
closed set of fields responsible for inclusion and never exposes hidden content.

### P09-S08.3. Result and continuation

```text
IssueSearchResult {
  issue_cursor,
  total,
  items: [0..128] IssueSearchCard,
  next_request: IssueSearchRequest?
}
```

`IssueSearchCard` includes issue ID, title, excerpt, path, state, priority,
labels, revision, comment count, updated role sequence, matched fields, and a
complete mutation guard. The first request may omit `issue_cursor`.
`next_request`, when present, is a complete closed request accepted byte-for-byte
by `issue_search`; it contains the pinned cursor and last ordering identity. Any
intervening issue mutation produces a structured stale-projection failure before
returning rows.

`total` is the exact count for the pinned query. Result and payload limits charge
only returned cards, not the first omitted continuation candidate. Structured
content plus derived text share a 1 MiB response budget; a page stops before the
first card that would exceed it and returns that card through `next_request`.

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

Structured content plus derived text share a 1 MiB response budget. The complete
current issue is charged first. Activity entries are charged only when retained;
the first omitted entry is represented by `next_request` and cannot make an
otherwise valid page fail.

The text rendering is title-first:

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
Update preflight charges the exact structured result and text rendering against a
1 MiB response budget and rejects the complete request before mutation when the
required result cannot fit. An exact normalized retry returns the byte-equivalent
result even after later issue progress. A changed request using an old batch
cursor or issue revision has no effect.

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

### P09-S11.2. Human rendering

Mutation rows render as:

```text
[<state>] [<priority>] <title>
  <excerpt>
  <labels> · <path> · revision <n> · <comment count>
  <uuid>
```

Batch rendering includes operation, total affected rows, resulting workspace
cursor, every returned row in input order, and any truncation fact. It never emits
only UUIDs or hides failed correlation inside prose.

### P09-S11.3. MCP framing

The MCP adapter returns one success with both complete structured content and the
derived bounded text. A success marker is absent or boolean false according to
the repository's strict transport convention. Null, string, number, or true
success markers are invalid. Tool errors retain structured `ToolFailure` content
and do not masquerade as successful issue results.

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

The dashboard remains read-only. Its issue view consumes the same title-first
summary semantics as MCP search, shows state/priority/labels/path before UUID and
cursor metadata, and provides expanded body, attributes, references, and bounded
activity without becoming mutation authority. Dashboard bounds and global/project
retention validate every selected and omitted source row before emitting a
snapshot.

README, MCP reference, conformance guidance, compiled tool help, bundled
coordination skill, and plugin metadata describe the same four-tool issue flow.
They instruct an agent to:

1. search before creating when duplicate risk is material;
2. create one or many issues atomically;
3. retain returned issue summaries and guards;
4. read the expanded issue only when full context or activity is needed;
5. update with the returned cursor/revision guard; and
6. follow structured continuation or recovery arguments exactly.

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
| issue read model | mutation summaries, search cards, expanded results, continuations, recoveries |
| issue rendering | deterministic human text derived from structured results |
| MCP adapter/registry | four closed tools, authority, annotations, structured-plus-text framing |
| dashboard projection/UI | bounded read-only consumption of the same semantic summaries |
| conformance/tests | direct, restart/rebuild, raw stdio, discovery/help, dashboard, and corruption evidence |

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
- Limits 1 and 128, exact totals, empty pages, continuation membership, stale
  cursor, omitted-candidate payload accounting, and complete reusable
  `next_request` equality.
- Expanded read without caller-supplied path, complete current fields, immutable
  ascending activity, history continuation, current guard, and foreign identity
  non-leakage.
- Search/read operations perform no writes.

### P09-S16.4. Persistence and presentation

- Fresh database, file restart, full rebuild, purge/reincarnation, exact receipt
  replay, malformed batch event, revision gap, cursor gap, label/attribute/
  reference drift, search-projection drift, and transaction rollback.
- Structured MCP result and text rendering derive from the same value and agree
  on identity, title, excerpt, state, priority, labels, counts, cursor, and
  continuation.
- The text rendering is title-first and places UUID/cursor/sequence diagnostics
  after semantic content.
- Raw stdio proves discovery, help, closed schemas, create/search/read/update,
  exact retry, stale recovery, bulk bounds, and zero surviving child processes.
- Dashboard proves the same summaries, complete expanded content, bounds,
  corruption rejection, and no write authority.
- Existing planning findings, task eligibility, documents, lifecycle, parent
  reopening, review evidence, and publication behavior remain byte-equivalent
  under issue-only operations.

## P09-S17. Compatibility, dependency, and artifact effects

- MCP/public Rust: deliberately breaking replacement of the issue tool names,
  requests, results, and closed `ToolName` variants; non-issue public contracts
  are unchanged in this revision.
- Persistence: deliberately breaking greenfield catalog replacement; no migration
  compatibility requirement and no implicit database destruction.
- Dependencies/features: none added; existing serde/JSON and Turso SQL capability
  are sufficient.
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
- Preserve separate summary/JSON request modes: rejected because MCP can return
  structured and human content together and agents should not spend a call or
  branch selecting representation.
- Return only cursor fragments or natural-language retry advice: rejected because
  complete continuation, guard, and recovery objects remove avoidable agent
  reconstruction errors.
- Partially accept a bulk mutation: rejected because partial logs are harder to
  reason about, retry, reconcile, and replay than one bounded atomic intent.
- Silently merge probable duplicates: rejected because similarity is evidence,
  not identity or authority.

## P09-S19. Tentative issue acceptance

The issue portion of P09 is semantically ready for broader initiative review when
all of these statements remain true after the other tool-family audit:

1. a caller can create the 388-row census in one atomic bounded request and map
   every returned UUID to a meaningful title without a read;
2. mutation summaries, search cards, expanded reads, compact text, and dashboard
   views use one meaning-first information hierarchy;
3. narrative, labels, canonical attributes, and typed references represent
   multiple issue-log use cases without a fixed global type;
4. every continuation, mutation guard, exact retry, and recoverable error is
   directly reusable as structured tool input;
5. current state, activity, labels, attributes, references, search, and receipts
   replay and rebuild exactly through one atomic persistence boundary;
6. issue actions remain independent from lifecycle and planning authority;
7. the greenfield schema policy is explicit, fail-closed, and never destroys an
   incompatible database implicitly;
8. all public collections and payloads are bounded, all ordering is deterministic,
   and only returned material consumes response budgets;
9. the four issue tools expose closed schemas and simultaneous structured and
   human output through direct service and raw stdio paths; and
10. source, tests, dashboard, documentation, plugin guidance, and tool help agree
    without adding dependencies, root work, or Surgeist-owned `unsafe`.
