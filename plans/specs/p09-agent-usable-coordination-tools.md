# P09 Agent-Usable Coordination Tools Specification

## P09-S00. Status and authority

This reviewed specification defines observable changes to the existing
`surgeist-agent` MCP. It is the product contract and planning authority for one
implementation initiative when paired with its reviewed implementation sequence
and current reviewed JIT cycle plan.

Existing behavior is retained unless this document changes it explicitly.
One implementation sequence will partition P09 into JIT cycle plans. Those
artifacts own ordering, file-level tasking, exact commands, and exhaustive test
cases; private layouts and module decomposition remain implementation choices.
They may not reinterpret the behavior here without revising and reviewing P09.

## P09-S01. Goals

P09 will:

1. make agent-facing results concise, meaning-first, deterministic, and directly
   reusable without returning simultaneous text and JSON representations;
2. turn issues into a practical bulk issue-log workflow with search, expanded
   read, atomic update, and meaningful mutation receipts;
3. make document discovery and evidence reads use compact canonical locators;
4. expose independent ready work without letting the MCP choose an agent's plan;
5. replace the single project-wide review gate with explicit task, cycle,
   initiative, and project review prerequisites;
6. make every `P/I/S/C/T` item reusable through another reviewed generation;
   and
7. upgrade the local server to exact stable RMCP `=3.1.2` and MCP
   `2026-07-28`.

## P09-S02. Non-goals

- External issue services, synchronization, users, notifications, schedules, or
  human-readable issue numbers.
- Automatic conversion of issues into planning, tasks, findings, lifecycle
  barriers, or publication decisions.
- A custom search language, query AST, fuzzy/vector search, raw SQL, or raw FTS
  syntax.
- Streamable HTTP, OAuth, protocol Tasks, elicitation, sampling, roots, logging,
  or subscriptions.
- Compatibility aliases or migration of development databases created before
  P09.
- Root-repository or sibling-crate changes, new CI or hook policy, or any
  Surgeist-owned `unsafe` code.

## P09-S03. Existing foundations retained

P09 retains the current authority split: Turso owns coordination state, Git owns
repository and publication facts, authenticated request context selects the
workspace, and the dashboard remains read-only. Existing ledger replay,
receipt-backed recovery, cursor-pinned reads, atomic mutations, and fail-closed
admission remain the foundation for the changed contracts. The protocol
migration does not change the one-writer storage architecture.

## P09-S04. Shared agent-facing contract

### P09-S04.1. One representation

Public requests no longer contain `format`, `summary`, or equivalent presentation
selectors for the tools changed by P09.

- Scan-heavy reads return one complete concise UTF-8 representation.
- Mutations, reservations, guards, receipts, destructive confirmations, and
  recoveries return one closed structured representation.
- An MCP success never duplicates the same semantic content in text and JSON.
- Dashboard and CLI views may render the same semantic models differently.

`tools/list` remains the structured authority for tool descriptors and schemas.
The public `ReadFormat` type is removed. This is the complete breaking
presentation surface; tools not named here retain their existing single
structured result.

| Operation | One canonical result after P09 |
| --- | --- |
| `coordinator_next` | structured assignment plus bounded eligible-task and available-cycle affordances |
| `coordinator_prompt`, `worker_prompt`, `reviewer_prompt` | concise semantic text envelope |
| `coordinator_status` | concise text for workspace, scoped overview, and review records; closed structured result for interrupted-operation recovery |
| `coordinator_verify`, `worker_verify`, `reviewer_verify` | closed structured gate result with evidence, cleanup safety, and reusable guards |
| `document_search`, `document_read`, `issue_search`, `git_evidence` | concise text with one copyable continuation when present |
| `issue_read`, `issue_create`, `issue_update` | closed structured result |
| `commit_validate`, `tool_help` | concise text |
| `dashboard_open` | closed structured loopback URL result |
| `coordinator_generate` | concise drift text for `preview`; closed structured receipt for `apply` |
| `coordinator_create`, `coordinator_edit`, `coordinator_publish`, `coordinator_reopen`, `coordinator_submit` | closed structured result |

`coordinator_issue` and its result disappear; `issue_read` is breaking in place;
and `issue_create`, `issue_search`, and `issue_update` add public tool-name,
request, and result variants. `coordinator_next`, `coordinator_create`,
`coordinator_reopen`, `coordinator_submit`, and preview generation are included
above because their control contracts change even though they do not currently
use `ReadFormat`.

### P09-S04.2. Economy and ordering

Concise rows lead with their strongest canonical locator or status indicator,
then the semantic text needed to recognize the result. Opaque IDs, cursors,
digests, generations, and internal sequences appear only when a later operation
requires them.

Ordering, normalization, tie-breaking, excerpt derivation, paging, and rendering
are deterministic and numerically aware of hierarchy paths. Every request,
collection, retained candidate, and result is bounded. Payload accounting charges
only returned material, not an omitted lookahead row or an entire source body used
to derive an excerpt.

One MiB means 1,048,576 bytes. Unless a smaller bound is stated, public cursors,
generations, revisions, counts, and sequences are integers in `0..=i64::MAX`, and
identities that start at one reject zero. Each complete normalized request and
each complete result for a P09-changed tool is independently limited to one MiB;
structured values are measured as canonical UTF-8 JSON and concise values as
their exact UTF-8 result. A row maximum never permits either byte ceiling to be
exceeded. A mutation derives and accounts for its complete success before its
first authoritative write; `request_too_large` or `response_too_large` therefore
creates no event, receipt, cursor movement, revision, generation, reservation, or
invalidation.

### P09-S04.3. Control flow

A result may provide:

- one complete continuation for a uniquely mechanical next page or protocol
  step;
- one complete recovery request when exactly one safe recovery follows from the
  failure; or
- a bounded, deterministically serialized set of point-in-time legal operation
  affordances.

Every continuation carried by a concise-text success or recovery uses the final
single-line form `--next <tool-name> <canonical-JSON-request> LF`. The registered
tool name is a closed whitespace-free ASCII token. The request is complete,
compact JSON with object keys in request-schema order and every string escaped by
the P09-S07 ASCII JSON-string grammar; it contains no raw LF, and no byte follows
the terminating framing LF. Structured results retain their explicitly defined
structured `next` member instead of this text line.

Every variable in concise text that is not restricted to a closed,
whitespace-free ASCII grammar is an ASCII JSON string using P09-S07. Numeric
PISCT paths, lowercase hexadecimal object IDs and digests, UUIDs, enum/code
tokens, decimal integers, and the exact label bracket grammar remain bare.

Affordances are not ranked recommendations and may become stale after concurrent
progress. The MCP does not invent authored values, review judgment, remediation,
reopen intent, publication intent, or a universal "next call."

### P09-S04.4. Request context and authority

Every JSON-RPC request first admits the official MCP request metadata in `_meta`:

- `_meta["io.modelcontextprotocol/protocolVersion"]` is required and is exactly
  the string `"2026-07-28"`;
- `_meta["io.modelcontextprotocol/clientCapabilities"]` is a required MCP
  `ClientCapabilities` object; `{}` is valid, and no P09 operation requires an
  optional client capability. It is not a method-to-capability map; and
- `_meta["io.modelcontextprotocol/clientInfo"]` is optional for every request.
  When present it is the MCP `Implementation` shape: required string `name` and
  `version`, optional `title`, `description`, `websiteUrl`, and MCP `Icon[]`
  `icons`, plus protocol-valid extension fields. It is self-reported display,
  logging, and debugging metadata only; the server never uses its presence or
  contents to change behavior, select authority, or make a security decision.

Only protocol discovery, cancellation notifications, `tools/list`,
`resources/list`, read of the fixed dashboard-launcher resource,
`commit_validate`, and `tool_help` are context-free. They open no store, inspect
no repository, select no workspace, and expose no coordination state; they may
omit client info and workspace metadata after protocol admission. Every other
tool, including pathless status and `dashboard_open`, additionally requires the
custom product field
`_meta["x-codex-turn-metadata"].workspaces` to be a map with exactly one entry.
Its key is the absolute submitted worktree and its value is an object; the value
does not confer authority. This is stateful tool-domain admission, not MCP client
identity. No stream, process directory, prior request, client info, display label,
or submitted project path supplies or caches any part of this metadata.

Admission order is JSON-RPC request-object shape, method availability, `_meta`
shape, required protocol version, and required client-capabilities object.
`InvalidRequest` (`-32600`) is reserved for a malformed JSON-RPC request object;
an unavailable well-formed method is `MethodNotFound` (`-32601`). Missing or
malformed mandatory MCP request `_meta` keys or values, or malformed optional
client info, is `InvalidParams` (`-32602`) and never dispatches a tool. A
well-formed but unsupported protocol string is MCP
`UnsupportedProtocolVersion` (`-32022`) with the received string in `requested`
and `["2026-07-28"]` in `supported`. A future operation may return MCP
`MissingRequiredClientCapability` (`-32021`) only when processing that operation
actually needs an undeclared optional capability; P09 defines no such case.
After admission, tool dispatch validates the custom workspace map and Git
identity, then target authority, tool arguments, live guards, and operation
semantics. Those post-admission failures are the structured tool-domain results
below rather than JSON-RPC errors.

After envelope validation, the canonical Git common directory selects the actor
workspace. Path- and issue-based calls then prove that actor's owner/executor
relationship, active incarnation, target scope, assignment worktree, and frozen
generation/context guards as applicable. Foreign lookup never falls back to a
same-looking local path, and failures before actor authority is established do
not reveal target existence or provenance.

| Failure before operation semantics | Closed result and effect |
| --- | --- |
| absent workspace metadata | `workspace_unavailable`, retryable; no state read or write |
| zero/multiple workspaces | `workspace_unavailable`/`workspace_ambiguous`, retryable; no Git inspection or fallback |
| non-object turn metadata, workspace map, or sole workspace value | `workspace_untrusted`, non-retryable; no Git inspection or fallback |
| malformed, relative, non-Git, detached, or identity-inconsistent worktree | `workspace_untrusted`, non-retryable; no coordination lookup or mutation |
| transient trusted-worktree inspection failure | `backend_error`, retryable; no coordination lookup or mutation |
| unknown, foreign, inactive, or wrong-role target after actor resolution | non-leaking `authorization_denied`, non-retryable; no mutation |
| stale incarnation, assignment generation, context digest, or mutable cursor | the operation's retryable stale code and current safe recovery guard only; no mutation |

## P09-S05. Issue tools

### P09-S05.1. Public surface

The current `coordinator_issue`/`issue_read` pair becomes:

| Tool | Canonical result | Change |
| --- | --- | --- |
| `issue_create` | structured | create one or a bounded batch atomically |
| `issue_search` | concise text | search current issue meaning and classification |
| `issue_read` | structured | read one complete issue and bounded activity |
| `issue_update` | structured | atomically edit, comment, or transition one or many issues |

`coordinator_issue` is removed without an alias. `issue_read` is replaced in
place. The compiled registry, schemas, CLI help, conformance clients, docs, and
bundled guidance must expose the same final inventory.

### P09-S05.2. Issue model delta

UUIDv7 remains the only identity and attachment remains an immutable existing
`P/I/S/C/T` path, including completed or archived items. References are evidence,
not dependency edges, and no issue operation changes planning, findings,
assignments, reviews, eligibility, generation, or publication.

All issue schemas deny unknown fields. Bounds are UTF-8 bytes after the stated
normalization; numeric guards are integers in `0..=i64::MAX`, with revisions and
activity revisions starting at one.

| Value | Closed normalization and bound |
| --- | --- |
| title | trim outer whitespace; one nonempty line, no control characters, 1..=512 bytes |
| body/comment | CRLF and CR become LF; non-whitespace content, only LF/tab controls, 1..=16,384 bytes |
| transition reason | title normalization, 1..=2,048 bytes |
| priority/state | `low|normal|high|critical`; `open|in_progress|blocked|resolved|closed` |
| labels | 0..=16 unique values, ASCII-lowercased and sorted; each 1..=64 bytes matching `[a-z0-9][a-z0-9._-]*` |
| attributes | canonical JSON object <=16,384 bytes, depth <=8, and <=256 total nodes; keys are nonempty, control-free, <=128 bytes, and sorted; all JSON values are retained, while only top-level scalars and scalar arrays are exact-filterable |
| references | 0..=32 unique sorted closed values: `file {path,line_start?,line_end?}`, `commit {object_id}`, `issue {issue_id}`, `hierarchy {path}`, or `url {value}` |
| reference values | canonical repository-relative file and positive ordered line range; lowercase Git object ID; UUIDv7 issue; numeric PISCT path; or control/whitespace-free lowercase `https://` URL <=2,048 bytes |

Create starts in `open` at revision one. Each update action appends one immutable
activity revision; an edit replaces only the supplied fields and must change the
normalized value, a comment changes no current classification, and a transition
must follow this matrix (`-` means rejected, including every self-transition):

| From → to | open | in_progress | blocked | resolved | closed |
| --- | --- | --- | --- | --- | --- |
| `open` | - | yes | yes | yes | yes |
| `in_progress` | yes | - | yes | yes | yes |
| `blocked` | yes | yes | - | yes | yes |
| `resolved` | yes | - | - | - | yes |
| `closed` | yes | - | - | - | - |

### P09-S05.3. Bulk mutation and retry

| Tool | Closed request | Closed structured success |
| --- | --- | --- |
| `issue_create` | `{expected_issue_cursor, rows}` with 1..=512 ordered rows; each row is `{path,title,body,priority,labels,attributes,references}` | `{operation:"created", issue_cursor, items}`; items preserve `input_index` and contain the complete summary/guard below |
| `issue_update` | `{expected_issue_cursor, rows}` with 1..=128 distinct issue IDs; each row has `expected_revision` and 1..=16 ordered actions | `{operation:"updated", issue_cursor, items}` in input issue order; each item contains its final complete summary/guard |

An update action is exactly one of `edit` (one or more optional replacement
fields from title/body/priority/labels/attributes/references), `comment {body}`,
or `transition {state,reason}`. Actions apply in row order to the provisional
issue state; a failure in any row or action rolls back every row. A success
advances each affected issue revision once per action and the workspace issue
cursor exactly once, regardless of batch size.

Each item is `{title,excerpt,state,priority,labels,path,issue_id,revision,
comment_count,expected_revision}`. `excerpt` is a server-derived single line from
the beginning of the current body, is at most 512 UTF-8 bytes, and ends with
`...` only when clipped. The top-level
`issue_cursor` is the next `expected_issue_cursor`; paired
with each item's `expected_revision`, it is that issue's complete next mutation
guard. This makes every mutation recognizable without a follow-up read.

Receipt lookup precedes live guards. Normalization includes label/reference set
ordering and object-key ordering but preserves create-row, issue-row, action, and
attribute-array order. An exact normalized retry returns the
original byte-equivalent result after any later progress. Any changed request is
new: it must satisfy live authority, cursor, revision, transition, and no-op
guards, or writes nothing. Guard order is receipt, P09-S04.4 authority, workspace
cursor, then issue rows and actions in input order; a stale cursor returns that
cursor, while a stale revision returns the first failing issue's current cursor
and revision only.

Before any issue write, the server completes this canonical preflight: normalize
the whole request; resolve actor/attachment authority, every reference's required
validation facts, live guards, transitions, and final provisional issue states; canonicalize
and measure the complete request; assign all candidate UUIDv7 issue, activity,
event, and receipt identities; derive the final cursor/revisions and the complete
required success receipt; then canonical-serialize and measure that receipt. A
request over one MiB returns non-retryable `request_too_large`; a required receipt
over one MiB returns non-retryable `response_too_large`. Either result exposes no
candidate identity and writes no event, receipt, current row, history row, cursor,
or revision. Only after both independent checks pass may one transaction publish
the preflighted values. The 512 create-row, 128 update-row, 16 action-per-row, and
all per-value maxima remain hard maxima subject to both byte budgets.

### P09-S05.4. Search and expanded read

| Tool | Closed request and guards | Ordering, paging, and canonical result |
| --- | --- | --- |
| `issue_search` | `{scope,include_descendants,query,states,priorities,labels_all,labels_any,attributes,sort,limit,issue_cursor,after}`; `query` is omitted or trimmed safe literal text of 1..=2,048 bytes; each optional filter is nonempty and duplicate-free; <=32 attribute predicates use `equals|contains_any` over supported top-level scalar/scalar-array values; limit 1..=128 | concise text; first page omits both cursor fields, later pages require the returned cursor and server-issued `after` of <=2,048 bytes; no exact total |
| `issue_read` | `{issue_id,activity_after,limit,issue_cursor}`; first page omits both cursor fields, a continuation requires both; limit 1..=128 | structured `{issue,mutation_guard,activity,next}`; activity is ascending revision order and `next` is null or `{issue_id,activity_after,limit,issue_cursor}` |

Search applies one ASCII-case-insensitive literal substring to title, body,
comments, labels, and string attribute values. Scope is one exact parsed PISCT
path or its parsed descendants. Filter families combine with AND; values within
state, priority, and `labels_any` use OR, while every `labels_all` and attribute
predicate must match. `sort` is required and exhaustive: `relevance` (query
required; exact title, other title, body, comment, label, then string attribute,
followed by updated sequence descending), `updated_desc`, `created_asc`, or
`priority_desc` (critical/high/normal/low, then updated descending). Canonical
UUID ascending is the final tie-breaker for every tuple.

Each search row is one line:

```text
<json-string-title> <json-string-excerpt> <state> <priority> [<labels>] <path> r<revision> c<comments> <issue-id>
```

The excerpt selects the highest-ranked match across title, body, comments,
labels, and string attributes; it collapses whitespace, retains the first
normalized match, and is at most 512 UTF-8 bytes. Title and excerpt use the
P09-S07 ASCII JSON-string grammar. The label column is exactly `[]` or the
normalized P09-S05.2 labels joined by commas without spaces inside the brackets.
The page emits `--cursor <cursor>` once and, only when needed, the canonical
P09-S04.3 `--next` line binding normalized filters, sort tuple, cursor, and
position. `issue_read` resolves attachment only after workspace authority,
returns complete current content/attributes/references, and never accepts a
caller-supplied path. Its `mutation_guard` is exactly
`{expected_issue_cursor,expected_revision}`.

Any intervening issue mutation makes a search or activity continuation retryably
`stale_generation`; the caller restarts at a first page. Normal domain failures
are closed as follows after P09-S04.4 admission:

| Condition | Failure/effect |
| --- | --- |
| malformed normalization, bounds, filter, continuation shape, or duplicate update ID | non-retryable `invalid_input`; no rows or mutation |
| no-op edit or illegal transition | non-retryable `coordination_rejected`; no mutation |
| authorized workspace has no matching issue | non-retryable `not_found`; no attachment detail leaked |
| changed mutation has stale workspace cursor or any stale revision | retryable `stale_generation` with only the current complete mutation guard; no mutation |
| pinned read cursor is no longer current | retryable `stale_generation` with a fresh-first-page recovery request; no rows |
| exact normalized mutation retry | original byte-equivalent success; no new event, revision, cursor, or ID |
| storage interruption before commit | retryable `backend_error`; exact original request is safe and transaction publishes nothing |
| malformed ledger/projection/receipt/search state | non-retryable `corrupt_ledger`; fail closed |

Search/read result accounting uses the same one-MiB response ceiling and excludes
the first omitted candidate or activity row.

## P09-S06. Central coordination loop

P09 retains the current status, next, prompt, verify, and submit names. Prompt
return contracts state allowed outcomes and required fields without choosing an
outcome. Verification distinguishes `passed`, `failed`, `incomplete`, and
`unsafe_cleanup`; incomplete cleanup never becomes an ordinary failed check or
exposes submission.

### P09-S06.1. Status concerns

`coordinator_status` accepts exactly one tagged concern. Default status no longer
embeds review pages, issue pages, Git spans, or every recovery record.

| Concern | Closed request | Canonical result and bound |
| --- | --- | --- |
| workspace | `{concern:"workspace"}` | concise workspace registration, allocation cursor, and at most 99 numeric project paths |
| scope | `{concern:"scope",path}` | concise meaning/attention/blockers/current assignments, counts, and current guards; at most 256 actions, 1,024 dependency edges, and a 128-row current-finding prefix |
| review records | `{concern:"review_records",path,page:{review_cursor,finding_after,evidence_after,limit}}` | concise independent finding/evidence pages, totals, the pinned cursor, and at most one complete continuation; `limit` is `1..=128`, defaults to 128 only when the entire `page` is omitted, and all four page fields are otherwise required with nullable cursors |
| recovery | `{concern:"recovery",path,page:{recovery_cursor,after,limit}}` | structured `{path,recovery_cursor,items,next}`; items are complete interrupted generation/publication/reconciliation recovery records in role-event order, `limit` is `1..=128`, defaults to 128 only when `page` is omitted, all page fields are otherwise required and nullable where applicable, and `next` is null or the complete next recovery concern |

A first review or recovery page has null cursor and item positions; a continuation
must repeat the returned cursor and normalized concern. A role mutation stales a
review page as `stale_review_cursor`; a mutation affecting interrupted-operation
state stales a recovery page as `stale_recovery_cursor`. Both are retryable and
return only the complete fresh-first-page request. The workspace and scope
concerns succeed only when their complete bounded result fits; they never truncate
an indivisible row.

### P09-S06.2. Work and cycle affordances

`coordinator_next` separates inspection from selection so the server exposes legal
work without choosing an agent's plan.

| Surface | Closed contract |
| --- | --- |
| request | exactly `{mode:"inspect",scope}` or `{mode:"checkout",scope,selection}`; `selection` is the byte-equivalent complete checkout affordance previously returned for one action |
| result | `{mode,checkout,assignment,prompt_request,affordance_cursor,scope_action,eligible_tasks,available_cycles}`; `checkout.disposition` is `inspected|existing|reserved|resumed` with closed reason `inspection_only|active_assignment|selected_action_reserved|selected_blocked_resumed`; assignment is null or `{path,title,objective_excerpt,generation,role,action,stage,state,context_digest,planning_snapshot_digest,repository_basis}`, its excerpt is at most 1,024 bytes, and prompt request is null unless one exact checkout exists |
| scope action | null or the complete checkout affordance for the exact submitted P/I/S/C/T scope, including `{path,generation,role,action,eligibility_digest,checkout_request}`; this preserves non-task author/review/generate/publish progress without selecting it during inspection |
| eligible task | `{path,generation,role,action,eligibility_digest,checkout_request}` for every dependency-eligible current `T/g`, in numeric path order; the embedded request is sufficient to claim exactly that action and contains no authored choice |
| available cycle | `{path,title,outcome,repository,specification_sections,entry_conditions,exit_evidence,handoff,sequence_path,sequence_generation,sequence_digest,predecessor_publications,availability_digest,materialize_request}` for every selectable current declaration in numeric path order; each text is at most 2,048 bytes, each authored list has at most 128 entries, predecessor receipts at most 256, and the embedded request is sufficient for P09-S06.3 |
| bounds/atomicity | each inventory has at most 256 entries and must be complete; exceeding either row maximum or the result byte ceiling returns `response_too_large` with a narrower-scope inspection request and no checkout, reservation, resume, event, receipt, cursor, or revision |

`inspect` never mutates. `checkout` revalidates the complete selection and
affordance cursor, preflights the complete result, then atomically returns an
existing assignment or reserves/resumes only that action. Affordances are
point-in-time legal operations, not ranking or recommendations.

### P09-S06.3. Creation and cycle materialization

`coordinator_create` is a tagged union. Receipt lookup precedes every live guard.

| Variant | Closed request | Closed structured success |
| --- | --- | --- |
| ordinary allocation | `{operation:"allocate",parent,title,expected_workspace_cursor,authorization}` with the existing rules: parent is null only for a project; authorization is forbidden for a project and is the complete frozen coordinator reference for a child | the existing five semantic fields `{kind,path,workspace_cursor,actor_workspace,target_workspace}`; parentless `P`, `P→I`, `I→S`, and `C→T` allocation retain P08 normalization, allocation, cursor, and exact-retry semantics |
| sequence-backed cycle | the exact `materialize_request` from `available_cycles`: `{operation:"materialize_cycle",path,expected_workspace_cursor,authorization,sequence_path,sequence_generation,sequence_digest,predecessor_publications,availability_digest}` | `{operation:"cycle_materialized",kind:"cycle",path,generation,workspace_cursor,actor_workspace,target_workspace,sequence_path,sequence_generation,sequence_digest,predecessor_publications,availability_digest}` |

Ordinary allocation whose inferred child is `C` is rejected: a cycle below a
sequence can only materialize its reserved declaration path. Materialization
atomically proves that the declaration is current and unmaterialized, the
sequence generation/digest and availability digest are exact, and every ordered
predecessor publication receipt is current, published, and remotely verified. It
creates only the cycle's authoring generation and advances the allocation cursor
once; it creates no cycle body, task, implementation action, or generated file.
Each predecessor basis entry is exactly
`{cycle_path,cycle_generation,publication_receipt_id,remote,remote_main_commit}`;
the list is duplicate-free, numerically ordered, and contains at most 256 rows.

### P09-S06.4. Reopen and submit receipts

| Tool | Closed request | Closed structured success |
| --- | --- | --- |
| `coordinator_reopen` | `{path,expected_generation,reason}` for one closed `P/I/S/C/T`; generation is positive and reason uses title normalization within `1..=2,048` bytes | `{operation:"reopened",path,kind,from_generation,to_generation,project_path,workspace_cursor,opened_reconciliation,invalidated_reviews,reseeded_actions,retained_sibling_receipt_count}`; the complete numeric-path-ordered collections are bounded to 4,096 rows each and constitute the invalidation receipt |
| `coordinator_submit` | `{path,generation,context_digest,outcome}` where `outcome` is exactly one row below | `{operation:"submitted",path,generation,assignment_id,outcome,before,after,workspace_cursor,review_receipt,invalidated,reseeded,prompt_request}`; before/after are closed role/action/stage/state values, optional fields are explicit null, and invalidated/reseeded entries are complete and ordered |

| Submit outcome | Required and forbidden report semantics |
| --- | --- |
| `{disposition:"blocked",summary}` | any checked-out assignment; nonempty normalized summary `1..=2,048` bytes; report forbidden |
| `{disposition:"returned_assignment",summary}` | non-review assignment only; same summary bound; this is an administrative return, not review judgment |
| `{disposition:"completed"}` | summary and report forbidden; non-review assignment only and valid only for a completion transition owned by the frozen assignment |
| `{disposition:"accepted",report}` | review-decision assignment only; report is planning or boundary `clean` and contains no findings |
| `{disposition:"changes_requested",report}` | review-decision assignment only; report is planning or boundary `changes_requested` with `1..=64` findings; summary is forbidden because the report owns meaning |

The report union is exactly `{kind:"planning",disposition:"clean"}`,
`{kind:"planning",disposition:"changes_requested",findings}`,
`{kind:"boundary",disposition:"clean"}`, or
`{kind:"boundary",disposition:"changes_requested",findings}`; unknown or null
fields are forbidden. `opened_reconciliation` rows are
`{path,document_generation,state:"open_reconciliation"}`;
`invalidated_reviews` rows are
`{path,action_generation,action_id,receipt_id,prior_state}` with explicit null
receipt only when no decision existed; and `reseeded_actions` rows are
`{path,action_generation,action_id,state:"pending",waits_for}` with a complete
ordered prerequisite-receipt list. Submit `invalidated` and `reseeded` use those
same review/action row shapes.

A planning finding is `{revision_path,section_id,severity,summary,detail}` and must
target one exact immutable revision/section in the frozen planning snapshot. A
boundary finding is `{task_path,task_generation,severity,summary,detail}` and must
target an exact current `T/g` inside the frozen task, cycle, initiative, or project
review basis; no boundary finding may target its parent as implementation scope.
Finding summary is `1..=512` bytes, detail is `1..=16,384` bytes, severity is
`low|medium|high|critical`, normalized findings use target/severity/text order, and
duplicate normalized findings are invalid. A review receipt records its kind,
disposition, frozen basis, evidence identity, ordered finding identities and
targets, and every resulting invalidation/reseed.

The five submit variants are a closed JSON union tagged only by `disposition`;
unknown, null, mixed, or inapplicable fields are invalid. A review checkout cannot
use `returned_assignment` or `completed`, and a non-review checkout cannot carry a
review report. The request's `path`, `generation`, and `context_digest` resolve one
frozen assignment because the context digest commits its immutable assignment ID
and action generation. The retry identity is that complete tuple plus the
normalized outcome; a later lifecycle action must carry a different context
digest even at the same hierarchy generation. Resuming after `blocked` or
re-checking out after `returned_assignment` creates a new assignment attempt,
action generation, and context digest. Every submission and reopen is
receipt-backed. Exact normalized retry returns the original byte-equivalent
result; changing outcome, reason, summary, report, or any occupied retry-identity
field is `coordination_rejected` without mutation.

### P09-S06.5. Closed control failures

| Condition | Failure and effect |
| --- | --- |
| malformed union, unknown field, illegal path/kind, zero/overflowing positive value, bound, duplicate, report/outcome mismatch, or non-current finding target | non-retryable `invalid_input`; no read rows or mutation |
| stale generation, context, allocation/affordance cursor, sequence digest, availability digest, or predecessor basis | retryable `stale_generation` with only the current safe inspect/status/prompt guard; no mutation |
| stale review or recovery continuation | retryable `stale_review_cursor` or `stale_recovery_cursor` with only a fresh-first-page request; no rows |
| no eligible selected action, declaration already materialized, predecessor not verified, entity not closed, active conflicting reconciliation, or transition not currently legal | retryable `action_unavailable`, `cycle_unavailable`, or `reopen_unavailable` as applicable, with one fresh inspect/status request; no mutation |
| normalized request exceeds one MiB | non-retryable `request_too_large`; no mutation |
| complete required result exceeds one MiB or a complete inventory exceeds its row maximum | non-retryable `response_too_large`; no partial result or mutation |
| exact normalized retry | original byte-equivalent success; no new event, receipt, identity, generation, reservation, cursor, or invalidation |
| interruption before atomic commit | retryable `backend_error`; exact request remains safe and publishes nothing |
| malformed ledger, projection, declaration, receipt, or replay disagreement | non-retryable `corrupt_ledger`; fail closed |

## P09-S07. Document discovery and read

Both operations return concise text only. Their exact JSON unions are:

```text
source = {"kind":"revision","revision_path":<revision-path>}
       | {"kind":"draft","path":<path>,"generation":<generation>,"basis_digest":<basis-digest>}
basis  = {"kind":"assignment","path":<path>,"generation":<generation>,"context_digest":<context-digest>}
       | {"kind":"accepted","project_path":<project-path>,"snapshot_id":<snapshot-id>,"snapshot_digest":<snapshot-digest>}
       | {"kind":"candidate","project_path":<project-path>,"snapshot_id":<snapshot-id>,"snapshot_digest":<snapshot-digest>}
       | {"kind":"drafts","scope":<scope>}
       | {"kind":"explicit_revisions","revision_paths":[<revision-path>,...]}
query  = {"kind":"literal","value":<value>}
```

Every shown member is required and unknown members are rejected. A section
locator is `outline`, an active display number, or `@<section_uuid>` only for an
archived section without a display number. Search emits the JSON `source` and
locator represented by its compact tokens in directly copyable `document_read`
arguments.

| Contract | Closed request, result, guards, and bounds |
| --- | --- |
| Search basis | `basis` uses the exact tagged union above. `explicit_revisions.revision_paths` contains 1..=128 distinct immutable paths. Assignment and snapshot guards must match exactly. A first draft page atomically derives one digest over the ordered `(path,generation)` basis; every returned draft source and continuation carries it, and read revalidates both that digest and the source generation. |
| `document_search` | A first page is `{basis,scope,query,fields,section_kinds,archived,limit}`. `query` has exactly the required tagged literal shape above; `query.value` is trimmed, nonempty normalized UTF-8 of 1..=256 bytes. Search treats it as one ASCII-case-insensitive literal substring, including literal `%` and `_` rather than SQL wildcards. `fields` is a nonempty duplicate-free subset of `title|heading|body`; `section_kinds` is an optional duplicate-free subset of the existing closed kinds; `archived` is `exclude` (default), `include`, or `only`; `limit` defaults to 32 and is 1..=128. A page contains zero or more `<source-token> <locator-token> <json-string-excerpt>` lines and at most one complete `--next` request. Title hits use `outline`; active sections use numbers; included archived sections use their number or UUID fallback. An excerpt retains the match and roughly five surrounding words, is at most 512 bytes, and uses leading/trailing `...` as its only clipping signal. Ordering is exact title, exact heading, other title, other heading, then body, followed by numeric document/section order. |
| Search work and continuation | One request considers at most 4,096 candidates, 512 KiB of candidate identities, and 8 MiB of selected title/heading/body bytes. The 1 MiB response ceiling charges only emitted UTF-8, not lookahead or scanned bodies. `--next` binds the normalized first-page request, exact basis guard, and last complete ordering tuple; immutable sources remain stable, while any draft-basis change makes the continuation stale. |
| `document_read` | A first page is `{selection:{kind:"outline",source},limit}` or `{selection:{kind:"sections",items},limit}` with `continuation` omitted. `items` contains 1..=128 distinct `{source,locator}` pairs copied from search; `limit` defaults to 32 and is `1..=128`. Outline rows use the one-line grammar below; section rows use its body frame. Repeated metadata, section kinds, dependencies, planning state, and internal IDs are absent. |
| Closed failures | Malformed or duplicate selectors, bounds, basis combinations, literal queries, locators, or continuations return non-retryable `invalid_input` and no rows. A changed assignment, accepted/candidate pointer, draft generation/basis, or mutable continuation returns retryable `stale_generation` with only a fresh-first-page or current draft-source guard. An authorized exact basis, source, or section that does not exist returns non-retryable `not_found`; a valid search with no hits succeeds empty. Exceeding any candidate, identity, or scanned-byte ceiling returns non-retryable `query_too_broad`; the caller must narrow scope, fields, revisions, or query. If even one indivisible locator/envelope cannot fit after page or body-chunk reduction, return non-retryable `response_too_large`, never partial or clipped semantic content. |

Compact rendering uses a bijective `source-token`: an immutable source is its
closed whitespace-free ASCII `revision_path`; a draft is
`draft:<path>/G<generation>@<basis-digest>`. `locator-token` is exactly
`outline`, an active display number, or `@<section_uuid>`. A search row is
`<source-token> SP <locator-token> SP <json-string-excerpt> LF`; an outline row
substitutes `<json-string-heading>`. Each JSON string is one ASCII JSON string:
quote and backslash use `\"` and `\\`; backspace, form feed, LF, carriage return,
and tab use `\b`, `\f`, `\n`, `\r`, and `\t`; remaining controls and non-ASCII
scalars use uppercase four-digit `\u` escapes and surrogate pairs where required.
Thus embedded LF or delimiter-looking text never creates another row.

Each selected section body, whether complete or chunked, has exactly this frame:

```text
@@ <source-token> <locator-token> <start>..<end>/<total> <json-string-heading>\n
<exactly end-start raw UTF-8 body bytes>\n
```

The header and its single-space separators are ASCII. Offsets and totals are
decimal UTF-8 byte counts with `0 <= start <= end <= total`, and both endpoints
are UTF-8 boundaries. An ordinary complete body uses `0..<total>/<total>`;
chunks use nonempty contiguous half-open ranges `<start>..<end>/<total>`; only an
empty complete body uses `0..0/0`. The single LF after the counted body is
framing, never body content, even when the body itself ends in LF. A body may
contain `@@`, arbitrary LF bytes, or an entire apparent header: the declared byte
count, not delimiter scanning, finds its end.

Document continuations use the canonical P09-S04.3 line; `tool-name` is
`document_search` or `document_read`. The line is never inserted between a body
header, its counted bytes, and its framing LF.

For `document_read`, outline rows use numeric section order and selected sections
preserve the caller's `items` order. The first page resolves every selector and
atomically derives `read_basis_digest` from the normalized first-page request,
the ordered resolved sources, every immutable revision identity, and every draft
generation/basis digest. A continuation repeats the complete normalized
`selection` and `limit` and adds exactly
`continuation:{read_basis_digest,next_item_index,body}`. `next_item_index` is the
zero-based index of the first unread outline row or requested item. `body` is
null for ordinary paging or
`{source,locator,body_digest,next_utf8_byte_offset}` while one oversized body is
being emitted. The concise result uses the continuation-line grammar above with
the complete JSON request containing those exact fields.

An ordinary page emits at most `limit` complete rows or body frames and stops
only between them. It reserves space for the complete continuation before adding
one. Exact UTF-8 response accounting includes every emitted token, heading,
delimiter, body byte, framing LF, range, and continuation byte; it excludes
lookahead and unread bodies. If the next complete section cannot fit on an
otherwise nonempty page, the continuation points to that section. If the first
unread section cannot fit by itself because of its body, that page emits exactly
one UTF-8-boundary-aligned body frame identified by the same source/locator,
heading, body digest, and exact byte range. Its continuation advances only
`next_utf8_byte_offset`; the final chunk advances `next_item_index` and either
returns to ordinary paging or ends. Repeating and concatenating the stated body
ranges in ascending order, excluding each framing LF, reconstructs the exact body
byte-for-byte without omission or duplication. A `--next document_read` line, if
present, follows the last complete row or frame and is never embedded within one;
chunk continuation therefore cannot split a UTF-8 scalar, header, or framing LF.
Every continuation revalidates the complete read basis and body digest; a changed
draft returns `stale_generation`, while immutable revision sources remain stable.

## P09-S08. Evidence and diagnostic reads

### P09-S08.1. Dependency topology

Every dependency line is displayed in execution order:

```text
<precedent> -> <dependent>
```

The arrow points at the dependent. Bare paths are roots. The parsed normalized
graph drives both display and eligibility, uses stable topological waves with
numeric path ordering, and fails closed on cycles, self-edges, missing endpoints,
illegal scope edges, or projection disagreement.

### P09-S08.2. Git evidence

`git_evidence` requires one selected aggregation: `direct` for the exact path or
`recursive` for the path and descendants. It no longer returns both.

Captured evidence adds commit subjects and path change kinds. Concise output is:

```text
<scope> <base-commit>..<head-commit>
<full-commit-sha> <json-string-subject>
<A|M|D|T> <json-string-repository-relative-path>
```

Span and commit topology order are preserved. Pagination occurs only between
complete commits and remains bound to the captured evidence snapshot. Rendering
never consults mutable Git to manufacture missing facts. Subject and
repository-relative path use the P09-S07 ASCII JSON-string grammar.

### P09-S08.3. Generated drift

Generation preview removes its format selector and leads every path with its
meaning:

```text
A <json-string-path>
M <json-string-path>
D <json-string-path>
? <json-string-path>
--basis <snapshot-digest> <candidate-digest>
```

`?` means unexpected content and never authorizes deletion. Apply remains a
structured destructive operation that revalidates the exact preview basis and
returns an atomic receipt with the resulting commit and ordered drift facts.
Every drift path uses the P09-S07 ASCII JSON-string grammar.

### P09-S08.4. Commit validation and help

`commit_validate` becomes one stateless concise result: `valid`, or `invalid`
followed by bounded `<code> <line-or-hyphen> <json-string-message>` diagnostics.
Every diagnostic message uses the P09-S07 ASCII JSON-string grammar. The result
does not echo the submitted message or return a JSON mirror.

`tool_help` becomes concise semantic help for one registered tool: purpose,
schema-valid minimal example, applicable precondition, effect, recovery, and
related tools. It omits recursive schemas, output descriptors, format
alternatives, and a prescriptive next action. `tools/list` owns discovery and
schema authority.

## P09-S09. Dependencies, reviews, sequences, and reuse

### P09-S09.1. Action and review graph

A task dependency is satisfied only by accepted task review, not implementation
completion. Independent tasks may be implemented and reviewed concurrently or
interleaved, subject to their own reservations and serialized mutations.

The action graph is:

```text
task implementation -> task review
all task reviews in cycle -> cycle review
all cycle reviews in initiative -> initiative review
all initiative reviews in project -> project review
project review -> generation -> publication
```

Sequences organize cycle dependencies but do not receive a redundant code-review
action. Review actions freeze their path, prerequisite review receipts, and Git
evidence basis. The MCP owns readiness and scope; tracked bundled guidance owns
the MCP-facing reviewer profile and evidence-selection contract.

One branch may progress while an independent branch is active. A
changes-requested review invalidates only the changed descendant closure and ancestor review chain;
unaffected accepted siblings retain their identities and evidence.

### P09-S09.2. Sequence authority and JIT cycles

A reviewed sequence generation is the authoritative graph of these two records:

| Record | Closed semantic model |
| --- | --- |
| cycle declaration | `{path,title,outcome,repository,specification_sections,entry_conditions,exit_evidence,handoff}`; `path` is a server-allocated child `C` path; the four scalar texts are each `1..=2,048` normalized bytes; each of the three authored lists has `1..=128` duplicate-free entries, each `1..=2,048` normalized bytes |
| predecessor edge | `{cycle_path,depends_on}`; both paths belong to declarations in the same sequence, are distinct, and the edge means `depends_on` must be published and remotely verified before `cycle_path` is selectable |

The accepted declaration/edge projection and its append-only semantic edit ledger
are authoritative. The ledger separately derives each path's current
`declared|materialized|removed` status; status changes do not mutate a reviewed
graph. Sequence Markdown is a deterministic review/export rendering, not a
second editable authority. One publishable candidate contains `1..=256` active
declarations and at most 1,024 distinct edges, denies unknown fields, references
only existing same-sequence paths, and is acyclic. Numeric path order is only the
canonical rendering and display tie-breaker; it never creates an edge.

P09 extends the existing `coordinator_edit` request for an `S` author assignment
to the closed top-level shape
`{path,expected_generation,document_operations,dependency_operations,sequence_operations,expected_workspace_cursor?}`.
The three operation lists are optional but at least one must be nonempty;
`sequence_operations`, when present, is an ordered `1..=128` union.
`expected_workspace_cursor` is required if any operation declares a cycle and
forbidden otherwise:

| Operation | Effect |
| --- | --- |
| `declare_cycle {title,outcome,repository,specification_sections,entry_conditions,exit_evidence,handoff}` | allocate and return the next server-owned `C` path, requiring the request's live `expected_workspace_cursor` |
| `revise_cycle {path,title,outcome,repository,specification_sections,entry_conditions,exit_evidence,handoff}` | replace all authored fields of one current unmaterialized declaration |
| `remove_cycle {path}` | tombstone one current unmaterialized declaration and remove all of its incident edges; its path is never reused |
| `add_predecessor {cycle_path,depends_on}` | add one absent edge whose target `cycle_path` is unmaterialized |
| `remove_predecessor {cycle_path,depends_on}` | remove one present edge whose target `cycle_path` is unmaterialized |

Document section edits and sequence operations in one request validate against
the same `S/g`, apply atomically in request order, and return exactly
`{operation:"sequence_edited",path,generation,workspace_cursor,allocated_paths,sequence_digest}`;
allocated paths use declaration-operation order and may be empty. A batch
advances the workspace cursor once per declared path. A malformed field, stale
generation or cursor, missing declaration/edge, duplicate edge, self-edge,
cycle, change to a materialized target, bound violation, or invalid final graph
writes no semantic edit, allocation, tombstone, revision, or cursor movement.

The public author/review lifecycle is closed:

1. Ordinary `coordinator_create` allocates `I→S` and creates an empty `S/g`
   authoring generation. A reopened sequence creates `S/(g+1)` by copying the
   prior reviewed declaration/edge graph as its editable basis.
2. The existing author checkout through `coordinator_next` and
   `coordinator_prompt` freeze `S/g`. The author uses `coordinator_edit` for
   structured document sections, declarations, and edges until the complete
   candidate satisfies the graph rules.
3. Existing `coordinator_publish` with
   `{command:{operation:"document_revision",path,expected_generation}}` freezes
   one immutable sequence document revision and the canonical declaration/edge
   digest. The author submits `outcome:{disposition:"completed"}`; the resulting
   planning-review assignment freezes exactly `S/g`, that revision path, and
   that digest.
4. The planning reviewer reads that frozen candidate. A
   `disposition:"changes_requested"` report keeps `S/g` in authoring, binds
   findings to the rejected immutable revision, and requires further semantic
   edits plus a new published revision/digest before a fresh review. A
   `disposition:"accepted"` clean planning report atomically marks that exact
   generation and digest reviewed and current.
5. Only the current reviewed generation feeds `available_cycles` and
   materialization. Draft, rejected, superseded, and removed declarations expose
   no selectable work.

Reauthoring may revise or remove only future unmaterialized declarations and may
change only edges whose target is future and unmaterialized. A removed path stays
as immutable history. Materialized declarations, their `C` generations, and the
sequence generation/digest recorded at materialization never change. Acceptance
of `S/(g+1)` supersedes only the prior future-declaration graph, recomputes
availability from the new edges, and enters the `S` ancestor-reconciliation flow
in P09-S09.3; prior generations and already materialized cycles remain
addressable and unaffected.

A declaration becomes selectable only when it is current, not already
materialized, and every declared predecessor cycle generation is published and
remotely verified.

The coordinator selects one of the `available_cycles` returned by a scoped
`coordinator_next` inspection. `coordinator_create` must consume that declaration's exact
path, sequence generation/digest, and predecessor publication basis; free-form
cycle creation below a sequence is rejected. Selection materializes only the
cycle's JIT planning generation. The coordinator then inspects current source and
authors the cycle and its tasks. Clean planning review creates implementation
actions.

No future cycle body, task, command, implementation action, or generated
cycle/task Markdown exists merely because the declaration exists. Independent
ready declarations may be planned and implemented concurrently; the one-writer
store serializes only their atomic control mutations.

### P09-S09.3. Reusable hierarchy generations

Every completed `P/I/S/C/T` is directly reopenable. A document generation belongs
only to its selected identity; an action generation identifies an attempt against
one frozen document/boundary basis. Planning review always targets one exact
`path/document-generation`, implementation remains task-scoped, and every
boundary review freezes its ordered child receipts and exact Git evidence basis.

One `coordinator_reopen` transaction performs this complete ancestor closure:

1. after receipt lookup, validate the selected `closed(g)` item and compute the
   affected descendant/ancestor receipt closure;
2. advance only the selected identity to document generation `g+1` in
   `authoring`; no existing descendant or ancestor document generation advances;
3. mark each containing current `C`, `I`, and `P` document generation
   `open_reconciliation` without changing its generation;
4. invalidate the current review action/receipt for the selected generation and
   each affected ancestor boundary, release only their live reservations, and
   seed the corresponding next action generations pending on their exact new
   prerequisites;
5. invalidate current project generation and publication actions/receipts and
   their currentness whenever the project closure is affected, then seed their
   replacements pending on a fresh project-review receipt; and
6. append the complete P09-S06.4 receipt and all state changes atomically.

Invalidation changes currentness, never stored content. Every prior document,
candidate, review finding/evidence record, Git span, action, receipt, generation,
and publication fact remains immutable and addressable. Accepted receipts for
unaffected sibling tasks, cycles, and initiatives remain current and keep their
identities; the closure neither invalidates nor reseeds them.

| Directly reopened kind | Selected generation and exact affected closure |
| --- | --- |
| `P` | only `P/g→P/(g+1)`; the new composed project basis identifies changed/new branches, and only their task work and C/I review chains join the fresh P review/generation/publication closure |
| `I` | only `I/g→I/(g+1)`; containing P stays at its document generation in `open_reconciliation`; changed/new task branches require their C reviews, then the fresh I and P chain |
| `S` | only `S/g→S/(g+1)`; containing I/P generations become `open_reconciliation`; clean planning may add, revise, or remove only future unmaterialized cycle declarations and their incoming edges, never rewrite or advance a materialized or published C generation; changing an existing C requires a separate direct C reopen |
| `C` | only `C/g→C/(g+1)`; containing I/P generations become `open_reconciliation`; clean planning seeds only changed/new exact T implementation work and the fresh C/I/P chain |
| `T` | only `T/g→T/(g+1)`; containing C/I/P generations become `open_reconciliation`; clean planning seeds the new exact T implementation and task review before the fresh C/I/P chain |

Planning `changes_requested` retains the selected new generation in authoring, binds its
findings to the rejected candidate, exposes no work from it, and seeds a fresh
planning-review action generation. A boundary `changes_requested` report names only exact
current `T/g` remediation targets; it invalidates those task receipts and only
their containing C/I/P review chain, then seeds fresh task work. It never creates
parent-scoped implementation.

Reclosure waits for the changed child checkpoint: each affected T must again have
accepted implementation and task-review receipts; then each affected C review,
each affected I review, and the P review become eligible in that order from fresh
exact prerequisite receipts. Only the fresh P review makes a new project
generation and explicitly authorized publication eligible. For a sequence-only
future-declaration change there is no affected C until a declaration is later
materialized, so the applicable fresh chain is S planning review, I review, P
review, generation, and publication. No ancestor may reuse its invalidated prior
receipt, and no unaffected sibling must repeat review.

Receipt lookup precedes live guards. An exact normalized retry of reopen or any
submission returns the original byte-equivalent receipt and creates no
generation, attempt, event, cursor movement, or invalidation. A changed or stale
retry fails without effect and never aliases that receipt. Reopen never changes
any `<=g` historical fact.

A T implementation action is eligible exactly when its planning generation is
clean, every task dependency has an accepted review for its current generation,
every containing sequence predecessor has a published remotely verified current
cycle generation, and the T has no active reservation or accepted review for the
same generation. Completion alone never satisfies a dependency.

Invalidation is state, not deletion, and closure is a repeatable reviewed
checkpoint rather than permanent retirement of a PISCT identity.

## P09-S10. Protocol, persistence, and compatibility

### P09-S10.1. MCP baseline

The manifest moves from RMCP `2.2.0` to a deliberate exact pin at RMCP `=3.1.2`,
the
[official release dated 2026-08-07](https://github.com/modelcontextprotocol/rust-sdk/releases/tag/rmcp-v3.1.2),
selected as the latest stable SDK target verified for P09 on 2026-08-11.
The official annotated `rmcp-v3.1.2` tag dereferences to
`02c62aef2e331e5cf79c06c744eb1eb052cc8ebd`; its workspace manifest declares
version `3.1.2`, Rust `1.88`, Apache-2.0, and the required `server`, `macros`,
`schemars`, and `transport-io` features. This is a dated P09 selection, not a
mutable claim that the pin remains latest; any later SDK upgrade requires a spec
revision. MCP `2026-07-28` becomes the only advertised and tested protocol. The
dependency declaration disables RMCP defaults and names exactly `server`,
`macros`, `transport-io`, and `schemars`; `transport-io` is the official
server-side stdio feature. P09 adds no RMCP client, HTTP, auth, elicitation,
Tasks, or other transport feature.

RMCP 3.1.2 declares the upstream SDK MSRV as Rust 1.88. The dependency-upgrade
cycle must verify the repository's declared Rust 1.97 floor against the resolved
graph, update and inspect the lockfile, account for every direct and transitive
dependency delta, and run the configured dependency, license, and advisory
audit. The cycle cannot accept an unreviewed feature, license, advisory,
lockfile, or MSRV change.

Production and conformance clients replace `initialize` and
`notifications/initialized` with modern discovery and self-describing requests.
The server does not advertise prompts, and `prompts/list` and the legacy `ping`
are unavailable well-formed methods with `MethodNotFound` (`-32601`). Every
request carries and validates the standard P09-S04.4 envelope before dispatch;
stateful tool calls then validate the custom workspace field. No request inherits
authority from an earlier request on the same stream.

`server/discover` has no parameters beyond the required standard `_meta`. The
server emits exactly this result, with field order immaterial:

```json
{
  "resultType": "complete",
  "supportedVersions": ["2026-07-28"],
  "capabilities": {
    "tools": {"listChanged": false},
    "resources": {"subscribe": false, "listChanged": false},
    "extensions": {
      "io.modelcontextprotocol/ui": {
        "mimeTypes": ["text/html;profile=mcp-app"]
      }
    }
  },
  "_meta": {
    "io.modelcontextprotocol/serverInfo": {
      "name": "surgeist-agent-coordination",
      "version": "0.8.0",
      "title": "Surgeist Coordination Plane",
      "description": "Local path-driven role coordination and verification"
    }
  },
  "instructions": "Use tools/list for operation schemas. Stateful coordination requires one trusted Codex workspace; carry returned guards across calls.",
  "ttlMs": 0,
  "cacheScope": "private"
}
```

The producer adds no other result or capability field and never adds a `prompts`
capability. Protocol decoding remains open exactly where the MCP types are open:
`Result`, `ClientCapabilities`, and `ServerCapabilities` accept unknown extension
fields; `_meta` accepts keys that satisfy MCP metadata naming and reservation
rules; extension settings are JSON objects. `Implementation` accepts its named
fields and prefixed protocol-valid extension fields, but not arbitrary misspelled
standard fields. The closed `server/discover` params object rejects any sibling
of `_meta` with `InvalidParams` (`-32602`). This exact discovery result, its
request schema, raw-stdio exchange, and matching README/MCP documentation are
acceptance evidence. P09 requires `serverInfo` here; it does not thereby require
that metadata on every other response.

Discovery, list, and resource-read cache hints remain private and immediately
stale (`ttlMs=0`, `cacheScope="private"`). Existing MCP Apps resources adapt to
the new extension/result model without gaining write authority. No P09 tool
returns `input_required` or creates a protocol Task.

### P09-S10.2. Runtime and storage

Protocol statelessness does not create per-request stores or writers. Direct and
authenticated follower requests use the same leader-owned coordination service.
Cancellation, shutdown, replacement, and request failure must leave no detached
peer, process, pipe reader, transaction, lease, or writable database owner.

P09 is greenfield. It may replace the canonical development schema and remove
obsolete migration code. Fresh databases initialize only the new exact catalog;
a pre-P09, partial, modified, unknown, future, or corrupt catalog fails explicitly
and is never silently reset or overwritten.

New issue search state, sequence declarations, action prerequisites, review
receipts, and reauthoring generations remain ledger-backed and deterministically
rebuildable. Purge removes their authoritative and projection state atomically.

### P09-S10.3. Compatibility effects

- MCP and public protocol Rust types change breakingly for the issue family,
  changed read/result models, coordinator cycle creation, and PISCT reopening.
- Existing central-loop tool names remain; issue tool names change as specified
  in P09-S05. Removing `CoordinatorIssue` and adding `IssueCreate`, `IssueSearch`,
  and `IssueUpdate` changes the public exhaustive `ToolName` enum and is therefore
  a breaking Rust API change for this crate.
- The direct RMCP dependency is pinned to `=3.1.2`, and its lockfile delta must be
  audited as part of the dependency upgrade.
- The RMCP dependency's MSRV change and the exact
  `server|macros|transport-io|schemars` feature boundary receive the audit in
  P09-S10.1; repository Rust 1.97 verification is required before acceptance.
- Generated sequence/cycle/task Markdown, compiled descriptors, fixtures,
  conformance clients, documentation, plugin metadata, and dashboard read models
  change where their source contracts change.
- `surgeist-agent` owns the MCP, persistence, dashboard, and tracked bundled
  guidance implementation. By explicit user authority, root `surgeist` does not
  integrate this standalone crate and has no P09 consumer, mutation, pointer, or
  acceptance obligation. Root owns any future root facade or API artifact only if
  a later request separately authorizes it; such work is not P09 acceptance.

### P09-S10.4. Implementation seams and proof outline

| Existing seam | Material P09 contract owned there |
| --- | --- |
| MCP/public models — `src/lib.rs`, `role.rs`, `mcp.rs`, `mcp_support.rs`, `read_output.rs`, `tool_registry.rs` | closed schemas/unions, one representation, tool inventory, canonical bounds/errors, context admission, control receipts, and public API classification |
| issue/document services — `issues.rs`, `issue_mutation.rs`, `issue_storage.rs`, `document.rs`, `planning_store.rs`, `search.rs` | issue normalization/preflight/atomic bulk receipts/search and document bases/locators/paging/body chunks |
| lifecycle/sequence/reauthoring — `lifecycle.rs` and its reducers, `planning_review.rs`, `parent_reauthoring.rs`, `parent_reauthoring_storage.rs` | declarations, eligibility, exact review prerequisites, cycle materialization, PISCT generations, ancestor reconciliation, and targeted invalidation |
| storage/replay — `schema.rs`, `schema_migration.rs`, `store/`, lifecycle reducers, issue/planning storage | exact greenfield catalog, ledgers, receipts, projections, replay/rebuild/purge, cursor currentness, and corruption closure |
| shared runtime/process — `runtime.rs`, `shared_runtime/`, `process/`, `request_workspace.rs`, `main.rs` | MCP 2026-07-28 per-request authority, one writer, follower parity, cancellation/replacement cleanup, and no surviving process/resource |
| dashboard — dashboard service/projection/transport plus `assets/` | bounded read-only issue, review, declaration, reconciliation, and recovery projection with no new write authority |
| Rust/direct/raw conformance — focused `src/` tests and `tests/conformance/` | model/service behavior, direct service and raw stdio parity, schemas, compact grammars, byte budgets, paging, retry, restart, rebuild, and concurrency |
| Node — existing `tests/*.test.cjs`, `tests/*.test.mjs`, and fixtures | executable discovery, shared-runtime/follower lifecycle, dashboard routing/rendering, cancellation, process cleanup, and protocol result shapes |
| docs/guidance — README, `docs/`, `skills/`, `agent-profiles/`, manifests | one final inventory and semantics, issue/sequence/review/reopen usage, protocol baseline, crate-only compatibility, and superseded P08 handoff text |

| Named test outline | Observable proof |
| --- | --- |
| `control_unions_are_closed_bounded_and_atomic` | status/next/create/reopen/submit accept only the specified variants and bounds; over-budget mutations publish no event, receipt, cursor, reservation, generation, or invalidation |
| `issue_bulk_preflight_accounts_complete_receipt_before_write` | the 388-row census succeeds when both byte budgets fit; request/result overflow exposes no candidate ID or partial issue state; exact retry is byte-equivalent |
| `document_locators_and_pages_round_trip_exact_content` | exact tagged unions and one-line escaped tokens copy into read; full and chunk frames parse by UTF-8 byte count, mutable bases stale, and concatenated chunk ranges reconstruct the body exactly |
| `concise_variable_tokens_are_bijective_and_line_safe` | quote, backslash, other-control, and LF fixtures for path, subject, diagnostic message, title, and excerpt either fail their source-domain normalization when forbidden or round-trip through the one P09-S07 ASCII JSON-string grammar without creating another row; labels retain only their exact safe ASCII bracket grammar, and every concise continuation is one canonical compact P09-S04.3 JSON line |
| `server_discover_matches_modern_closed_contract` | direct service, raw stdio, generated request/result schemas, README, and MCP reference agree on the exact discovery request/result, optional non-authoritative client info, open MCP extension points, absent prompts, unavailable ping, and protocol error partition |
| `sequence_declaration_materializes_once_from_exact_publication_basis` | next returns every legal declaration, stale/unverified bases fail without mutation, ordinary cycle allocation is rejected, and exact materialization retry returns its receipt |
| `direct_pisct_reopen_reconciles_only_affected_ancestors` | P/I/S/C/T cases advance only the selected document generation, retain sibling receipts/evidence, invalidate exact C/I/P and project currentness, and enforce ordered reclosure; S changes only future declarations and T reopens directly |
| `review_reports_target_frozen_planning_or_exact_tasks` | clean/changes unions reject mixed fields; planning targets frozen revision/section; every task/boundary finding targets a current exact T generation; retry and invalidation receipts are stable |
| `runtime_protocol_authority_and_cleanup_are_request_local` | direct and follower paths share one writer, every call validates required protocol/capabilities metadata, every stateful call revalidates the single worktree map independently of optional client info, and cancellation/shutdown/replacement leaves zero peers, readers, leases, writers, or child processes |
| `dashboard_is_bounded_current_and_read_only` | ordering/count/truncation and reconciliation/recovery indicators match service projection while dashboard routes cannot mutate or infer historical authority |
| `public_raw_node_and_guidance_contracts_agree` | Rust front door/tool descriptors, direct/raw conformance fixtures, Node clients, plugin manifests, README/docs, profiles, and bundled guidance expose the same inventory, result grammar, errors, and crate-only root boundary |

## P09-S11. Guidance effects

README, MCP reference, compiled help, conformance guidance, plugin metadata, and
bundled coordination guidance must describe the same final contracts.

The current README's P08 root-handoff prose is superseded for P09 and must be
corrected in the leaf documentation: P09 ends with the standalone crate contract
and does not request root integration or a root artifact. It must not instruct a
P09 implementer to promote a root pointer or refresh root API audits.

Issue guidance teaches search-before-create when duplicate risk matters, bulk
creation, retained mutation guards, expanded read on demand, atomic updates, and
the independence of issues from implementation authority.

Sequence guidance treats the reviewed semantic generation as authority. The
tracked bundled coordination skill replaces the linear "immediately preceding
cycle" rule with "every declared predecessor is published and remotely
verified." It allows independent ready cycles, retains the prohibition on
speculative future detail, and requires a cycle plan to cite the exact sequence
generation, digest, declaration, and predecessor publication bases.

The installed standalone development skill is not source, an artifact, or an
activation dependency of P09. Updating that external workflow, when separately
authorized, follows its own skill-maintenance authority and cannot change the
tracked MCP contract defined here.

## P09-S12. Acceptance

P09 is ready for implementation decomposition only when review confirms all of
the following:

1. every changed request is closed, bounded, authorized, and free of a
   caller-selected presentation mode;
2. every operation has one complete canonical representation, with copyable
   continuation/recovery only where mechanically determined;
3. one bulk issue call can atomically create the 388-row census, and every
   mutation result identifies its issues by meaning without a follow-up read;
4. issue search/read/update support the agreed content and guards while issue
   activity remains independent from planning and lifecycle authority;
5. document search and read share copyable source/section locators, explicit
   bases, stable paging, match-centered excerpts, and no silent body truncation;
6. dependency, Git, drift, validation, and help outputs obey their concise line
   contracts without duplicated structured mirrors;
7. independent eligible task paths and cycle declarations are discoverable,
   task dependencies require accepted review, and sequence predecessors require
   verified publication;
8. the task/cycle/initiative/project review graph and PISCT reopening preserve
   unaffected concurrent work and immutable prior generations;
9. RMCP/MCP migration preserves one-writer Turso ownership, request authority,
   cancellation cleanup, receipt retry, restart, rebuild, and corruption checks;
10. incompatible pre-P09 databases fail without destructive reset, and the new
    catalog rebuilds exactly from its authoritative ledgers;
11. direct service, raw stdio, authenticated runtime, restart/rebuild, compact
    grammar, paging, concurrency, dashboard, docs, plugin, and tracked bundled
    guidance agree on the changed contracts; and
12. configured offline checks pass at the repository MSRV with no root changes,
    unplanned dependency/feature surface, surviving test processes, or
    Surgeist-owned `unsafe`.

## P09-S13. Rejected alternatives

- Simultaneous text and JSON success output: duplicates tokens without adding
  authority.
- Human-readable or caller-assigned issue IDs: title-first summaries solve
  recognition while UUIDv7 already solves identity.
- A fixed issue-type taxonomy or automatic issue-to-task conversion: different
  issue logs need open classification and explicit planning decisions.
- Native local Turso regex is unavailable, so P09 does not add application-side
  regex, a custom parser or AST, or a second query engine.
- Pre-authored future cycles or free-form cycle creation below a sequence: loses
  JIT adaptation and bypasses reviewed dependency authority.
- A sequence code-review gate: duplicates initiative review over the same cycle
  closures.
- Per-request MCP database ownership: violates the established one-writer
  runtime architecture.
