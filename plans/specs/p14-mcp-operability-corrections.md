# P14 MCP Operability Corrections

## P14-S00 Outcome

Make the installed PISCT coordination surface usable for ordinary coordinator
planning revisions, issue intake, and dashboard observation without private
database access, source-only identities, embedded-browser assumptions, or
manual page refreshes.

The correction preserves the P/I/S/C/T hierarchy, the declarative lifecycle,
all 28 MCP operation names, request-local workspace authority, append-only
history, immutable planning revisions, and the loopback read-only dashboard.
It changes only the public result and error contracts needed to complete already
authorized operations and the dashboard's presentation behavior.

## P14-S01 Scope and non-goals

PISCT owns the affected MCP schemas and help, document and issue command
boundaries, event/projection readback, dashboard assets, distributed PISCT
guidance, conformance fixtures, and focused tests.

P14 corrects:

- public discovery of stable document section identities needed by mutation;
- project planning updates after an initial draft, candidate withdrawal, review
  return, or any other started nonterminal state;
- empty issue-search pagination and mutation-cursor acquisition;
- repository-file reference validation and actionable rejection evidence;
- the distinction between returning a dashboard URL and opening it in the
  system browser; and
- live dashboard refresh while preserving local viewing state.

P14 does not change path grammar, add or rename MCP operations, grant reviewers
write authority, weaken stale guards, make display locators mutation authority,
add server push, add a process supervisor, introduce a dependency or feature,
migrate an older database family, modify installed skills or `no-mcp/`, or
rewrite the P13 lifecycle.

Plane projects P01 and P02 and their issue rows are reproduction evidence only.
They are not authority for this specification, do not allocate P14 work, and
must not be used as a substitute for this reviewed planning packet.

## P14-S02 Evidence and defect register

Evidence base: repository `main` at
`4c42d1a7ccca2ec1d3bfaf1efd1ef7ebaf35308d`, installed plugin
`pisct/0.9.0+codex.20260828035442`, coordination catalog
`pisct:coordination:v10`, and workflow digest
`sha256:4ea7509734f026ff6b52925d20501a4f782dcc2f9f2a6436cbdaa76f10891fdc`.

| ID | State | Observed behavior | Required behavior | Impact/resolution |
| --- | --- | --- | --- | --- |
| `P14-D01` | open | `document_search` and `document_read` return ordinal locators such as `01`; `coordinator_edit` replace/move/archive requires a canonical UUIDv7 `section_id`. The only successful tests obtain that identity through private state. | Every authorized section read exposes the stable canonical section identity needed by the public edit schema, while retaining a readable locator. | A coordinator cannot revise existing planning through the 28-tool surface. This blocks the standing `planning_update` capability promised by P13. |
| `P14-D02` | open | An issue search with no matches returns `not_found` and no current issue cursor. | A valid search with zero matches returns an empty deterministic page and the current cursor. Missing identity remains `not_found` for exact issue reads. | Search-before-create cannot acquire its required mutation guard in an empty scope. |
| `P14-D03` | open | `issue_create` rejected existing tracked repository paths as nonexistent and did not identify which path/root check failed. | File references resolve against the request-authorized worktree root; Git-object references use canonical repository identity. Rejection identifies the offending reference and reason without disclosing unrelated host paths. | Real MCP admission stores the Git common directory as repository identity, but file preflight treats it as the worktree and looks below `.git`; direct store tests incorrectly supply `CARGO_MANIFEST_DIR` and miss the mismatch. |
| `P14-D04` | open | `dashboard_open` correctly returned a loopback URL, but current agent use opened that URL in Codex's embedded browser. The surface and guidance do not clearly distinguish URL retrieval from an explicit external-browser launch. | URL-only requests return the URL. An explicit open/show request uses the already-present system default browser facility and never the Codex embedded panel. | The dashboard opens in an unsuitable presentation surface despite valid server behavior. |
| `P14-D05` | open | `assets/dashboard.html` fetches the snapshot at startup and defines `refresh()`, but no timer, focus, visibility, or server event calls it. Changes appear only after manual refresh. | A visible dashboard refreshes bounded snapshots automatically, does not overlap requests, preserves local state, and degrades to its last good view during transient failure. | The dashboard is stale during live coordination and obscures state transitions. |
| `P14-D06` | resolved at `50353f581e5dc22ab2b943afbf8159662d5b462a` | The distributed plugin description still advertised the v8 workflow after the v10 declarative planning/sprawl/finalization cutover. | Installed metadata describes the compiled contract generation and lifecycle accurately. | The cachebuster and long description were updated to v10 before installation. Retain as regression history; no P14 implementation work remains. |
| `P14-D07` | resolved at `83fc8a0bf1cfcb445af6d99d838592d361ce2e61` | Plugin startup used `cargo run`'s debug profile, producing an approximately 2.4 GB build footprint and exceeding practical startup behavior. | The plugin builds/runs the optimized release binary with a bounded first-build allowance. | `.mcp.json` now uses `cargo run --release --offline --locked --quiet` and a 600-second startup timeout. Retain as distribution regression history. |
| `P14-D08` | resolved at `f855a76ff221aff0d1e3bd6a68fbea5f33d4176e` | Codex initialized with its stable default MCP protocol while PISCT admitted only `2026-07-28`; no plugin opt-in was set, so initialization failed after installation. | The plugin explicitly selects the protocol version its server declares and implements. | `.mcp.json` now sets `CODEX_MCP_PROTOCOL_VERSION=2026-07-28`. Retain as protocol-admission regression history. |

### P14-S02.1 Reproduction details

For `P14-D01`, a candidate was published and withdrawn. Draft search/read
returned locators `01`, `05`, and similar tokens. Reusing `01` as
`section_id` failed with `invalid_input: section identity must be a canonical
UUIDv7`. Returning and reopening the planning session did not expose an identity
or editable continuation. Fresh read-only status now reports both P01 and P02 at
`planning_draft` with no session, candidate, accepted snapshot, or action.

Relevant current seams include `src/coordination/command_boundary.rs`,
`src/coordination/search.rs`, and
`src/coordination/mcp_tests/document_tools.rs`. Existing tests intentionally
prove that a locator cannot mutate and a private canonical ID can.

For `P14-D02`, a valid scoped `issue_search` with no matches returned
`not_found: issue does not exist in the authorized workspace`. Relevant seams
include `src/coordination/issue_status.rs` and `src/coordination/mcp.rs`.

For `P14-D03`, issue creation with tracked references including
`src/coordination/command_boundary.rs` returned
`invalid_input: issue reference is invalid: referenced file does not exist in
the actor repository`. Real caller inspection stores Git `common_dir()` as the
canonical repository identity and stores the checked-out worktree separately.
Issue preflight passes the former to `issue_file_exists`, whose parameter and
implementation treat it as a worktree root. It therefore checks below `.git` in
a normal checkout and below the shared Git directory in a linked worktree.
Retrying with hierarchy-only references succeeded.

For `P14-D04`, the embedded opening was caused by the caller choosing the Codex
panel after `dashboard_open`; the operation itself returned only
`http://127.0.0.1:<port>/dashboard`. The correction therefore spans guidance and
presentation routing, not business authority.

For `P14-D05`, the dashboard asset has one startup snapshot request and an
unused asynchronous `refresh()` function. It has no polling schedule or
visibility/focus refresh path.

The resolved distribution defects are proven by their exact commits: P14-D06
corrected v8-to-v10 metadata, P14-D07 selected release-mode execution and a
first-build timeout, and P14-D08 opted the Codex MCP client into the server's
sole supported protocol. They remain in the register so later packaging changes
cannot repeat them, but they allocate no current implementation scope.

The plane issue UUIDs created during diagnosis are trace evidence:

- `01a046a0-47ae-7910-ae55-d3e9f3033cb0` for `P14-D01`;
- `01a046a0-47ae-7910-ae55-d417035c02db` for `P14-D02`; and
- `01a046a0-47ae-7910-ae55-d44ffc738729` for `P14-D03`.

## P14-S03 Document identity contract

### P14-S03.1 Stable mutation identity

Document search and read retain one concise-text representation and no
structured output schema. Every section-bearing row or frame adds one canonical
ASCII identity token `id:<lowercase-uuidv7>` immediately after its existing
locator token. Title rows use the exact sentinel `id:-` because `outline` has no
section. The grammars become:

```text
search:  <source-token> <locator-token> <identity-token> <json-string-excerpt>\n
outline: <source-token> <locator-token> <identity-token> <json-string-heading>\n
body:    @@ <source-token> <locator-token> <identity-token> <start>..<end>/<total> <json-string-heading>\n
```

The following body bytes and framing newline remain exactly as defined by the
existing counted-body contract. `locator-token` remains the readable lookup
selector (`outline`, active display number, or archived `@<section_uuid>`).
`identity-token` is the stable section identity copied, without the `id:`
prefix, into `coordinator_edit.section_id`; it never replaces the guarded edit
request or authorizes mutation by itself.

Search and read continuations continue to use locator/rank/source ordering and
existing request shapes. Their basis/request digests bind the revised rendering
contract, but they do not carry a second semantic identity selector. Exact
response accounting charges the identity token and its separating space for
every emitted row or frame. Page reduction, body chunking, and the one-MiB
ceiling otherwise remain unchanged.

The server must not accept a numeric locator as a mutation identity or infer a
section from heading/body text. Such selectors are unstable under insertion,
move, duplicate headings, and revision changes.

### P14-S03.2 Guard composition

A valid UUIDv7 is necessary but insufficient. `coordinator_edit` continues to
require the exact project path, planning-session identity, generation, context
digest, workspace cursor when applicable, and operation-specific ownership.
The section must belong to the guarded mutable document generation. A stale,
archived, cross-project, wrong-generation, or immutable-revision identity fails
closed and writes nothing.

Errors distinguish malformed identity, unknown identity, wrong source/generation,
and stale session without revealing unrelated sections. An exact retry of an
accepted batch remains deterministic.

### P14-S03.3 Planning-update availability

When `coordinator_prompt(planning)` yields a current `drafting` session, the
public round trip is:

```text
coordinator_prompt(planning)
-> document_search/read on the returned draft basis
-> coordinator_edit with returned section_id and session guards
-> document_search/read showing the new immutable draft generation
```

This applies to initial planning, concurrent replacement drafting, a candidate
after eligible withdrawal returns the same session to drafting, a session after
planning-review changes requested, and a direct-reopen session. Opening or
editing a session does not change the active lifecycle stage.

While a published candidate awaits planning review, the session is
`candidate_review`: prompt/status and the already-modeled eligible withdrawal
remain available, but allocation, document edit, and republication fail with
the existing closed action-unavailable result. Candidate publication still
requires project-wide quiescence. Reviews remain read-only, materialized path
identities remain immutable, and accepted replacement planning still
reconciles through the P13 engine.

Returning an unpublished session archives session-only allocations as already
specified, but the next valid planning prompt must produce a usable session and
publicly discoverable identities. It must not strand the project in
`planning_draft` without a canonical next operation.

## P14-S04 Issue read and reference contract

### P14-S04.1 Empty searches

`issue_search` treats a valid scope with zero matching rows as success. The
result contains:

- the current workspace issue cursor;
- an empty issue array/text body;
- no continuation; and
- the normalized request basis needed for deterministic retry.

`not_found` remains reserved for an exact issue identity absent from the
authorized workspace or an absent canonical hierarchy target. Filters that
exclude all rows are not absence of the authorized scope.

### P14-S04.2 File references

Issue file references are repository-relative normalized paths. Resolution uses
the request's trusted worktree map and the repository bound to the referenced
canonical P/I/S/C/T path. It never uses process current-directory coincidence,
an actor-supplied root, a display label, or a planning document as repository
authority.

Preflight rejects absolute paths, traversal, paths outside the bound repository,
missing files, directories where a file is required, and files belonging only
to another repository. The atomic error names the exact input reference and one
closed reason: malformed, escapes root, missing, wrong kind, or wrong repository.
It may identify the canonical repository/worktree label but does not expose an
unrelated absolute host path.

Valid tracked files and valid present untracked files are treated according to
the existing issue-reference policy; P14 does not silently redefine whether
tracking is required. The implementation must make that current policy explicit
in help and test both states.

## P14-S05 Dashboard presentation contract

`dashboard_open` remains a read-only MCP operation returning the bound loopback
URL, local-only marker, and optional canonical focus. It never launches a
browser process inside the server and gains no mutation or session authority.

The focused PISCT coordination guidance owns caller behavior:

| User intent | Required behavior |
| --- | --- |
| obtain/copy dashboard URL | call `dashboard_open`; return the URL only |
| open/show dashboard | call `dashboard_open`; use the host's already-present system default-browser opener |
| open in Codex panel | do so only when the user explicitly requests the Codex panel |

If no safe system-browser facility is callable, return the URL and the exact
presentation blocker. Do not install software, invent a shell opener, or fall
back to the embedded browser.

## P14-S06 Dashboard live-refresh contract

The existing bounded `/api/snapshot` endpoint remains the only live data source.
No WebSocket, server-sent event, background daemon, or new route is introduced.
Named client constants are: successful visible polling every 2,000 ms and
failure delays of 2,000, 4,000, 8,000, 16,000, then 30,000 ms for every later
consecutive transient failure.

The client owns one non-overlapping refresh loop:

1. fetch immediately after initial route/focus setup;
2. while the document is visible, schedule the next refresh 2,000 ms after the
   current successful request settles;
3. pause scheduled polling while hidden;
4. refresh promptly on return to visible or window focus;
5. use the declared backoff after transient failure and reset it after success;
6. abort or ignore superseded responses so older data cannot replace newer data.

Fetch rejection, HTTP 408, HTTP 429, and HTTP 5xx are transient. Other HTTP
4xx responses, a non-JSON response, or a payload that violates the dashboard
snapshot contract are fail-closed errors: retain the last good view, show the
specific bounded error, and stop timer retries until a focus/visibility event
or full page reload requests one recovery attempt.

If focus or visibility changes to active while a request is in flight, set one
boolean pending-refresh flag. When that request settles, consume the flag with
one immediate request before scheduling any timer. Further focus/visibility
events coalesce into the same flag; no request overlaps another. Hiding the page
cancels a pending timer but does not need to abort an already in-flight fetch;
its result may update the last-good snapshot, and becoming visible then follows
the same coalesced immediate-refresh rule.

Refresh preserves the selected project/path, active tab, route, scroll position
where practical, and last good snapshot. It updates summary/list/detail regions
from the new snapshot without resetting user choice. A selected document body is
reloaded only when its source revision/generation changes or disappears.

During a transient failure, the last good view remains visible with a concise
stale indicator. Recovery clears that indicator. Malformed or unauthorized data
continues to fail closed. Timers and listeners are installed once and are
released on unload; tests must prove no overlapping fetch and no duplicate loop.

The polling interval and backoff bounds are asset constants. They are not MCP
schema, persistence, or public Rust API.

## P14-S07 Public contract and compatibility

The MCP tool count and names remain exact. Changes are additive or corrective:

- document read/search retain concise text and add the exact `id:<uuidv7>` token
  to their row/body-frame grammar;
- issue search maps valid empty results to success;
- issue reference errors become path-specific and source-authoritative;
- dashboard guidance gains explicit external-presentation routing; and
- dashboard assets refresh existing snapshot data automatically.

The concise text grammar change is behavior-breaking for closed consumers even
though the operations retain no structured output schema. Update the compiled
catalog/contract digest and use the repository's breaking-commit convention.
Plugin cachebuster/version synchronization remains project-finalization work;
do not create a second output representation for compatibility.

Persistence changes are allowed only when necessary to expose identity already
owned by the ledger/projection. No new database family or migration is expected.
Dependencies, features, MSRV, package/plugin versions, public Rust front-door
modules, and `unsafe` policy remain unchanged.

## P14-S08 Error and behavior matrix

| Case | Result | Write |
| --- | --- | --- |
| mutable section read | locator plus canonical `section_id` | none |
| immutable revision read | locator plus canonical `section_id`; mutation still rejected by source/generation guard | none |
| edit with current returned ID and guards | new draft generation/receipt | one atomic batch |
| edit with locator, malformed ID, stale ID, or wrong source | closed specific error | none |
| planning prompt in drafting-capable returned/withdrawn/review-return state | usable drafting session or exact modeled blocker | only session event when specified |
| prompt/edit while candidate review remains current | prompt/status or eligible withdrawal only; edit is action-unavailable | none from rejected edit |
| valid issue search, zero matches | empty success page plus current cursor | none |
| exact missing issue read | `not_found` | none |
| issue create with valid repository file | accepted atomic issue receipt | one batch |
| issue create with invalid file | exact reference/reason error | none |
| dashboard URL request | URL returned, no browser launch | none |
| explicit dashboard open request | system browser launch or exact blocker | no plane write |
| dashboard refresh success | current view updated, selection retained | none |
| dashboard refresh failure | last good view retained and marked stale | none |

## P14-S09 Code and proof outline

Implementation should reuse current command boundaries, document projections,
planning-session engine, issue preflight, dashboard snapshot renderer, and
browser-neutral asset code. It must not introduce a parallel planner, issue
store, dashboard transport, or stage-specific lifecycle branch.

Named proof obligations:

- `public_document_read_exposes_editable_section_identity`;
- `public_section_identity_round_trips_through_guarded_replace_move_archive`;
- `locator_never_authorizes_document_mutation`;
- `planning_update_round_trip_from_each_drafting_capable_state`;
- `candidate_review_remains_immutable_until_withdrawal_or_review_return`;
- `returned_or_withdrawn_session_has_canonical_next_operation`;
- `empty_issue_search_returns_cursor_and_no_rows`;
- `exact_missing_issue_read_remains_not_found`;
- `issue_reference_resolves_against_authorized_repository_root`;
- `issue_reference_error_names_rejected_input_and_reason`;
- `dashboard_open_guidance_routes_explicit_open_to_system_browser`;
- `dashboard_refresh_never_overlaps_requests`;
- `dashboard_refresh_preserves_selection_and_last_good_state`; and
- `dashboard_visibility_and_backoff_use_one_refresh_loop`.

Transport tests exercise the compiled MCP schemas and actual public calls rather
than private service IDs. Dashboard tests use deterministic fake time/fetch and
the existing Node/browser asset harness. Planning-state cases cover initial
draft, active implementation, candidate withdrawal, changes requested, and
direct reopen without expanding reviewer authority.

## P14-S10 Initiative acceptance

P14 is complete only when:

1. an authorized coordinator can discover stable section identities and revise
   planning through public MCP operations in every specified drafting-capable
   state while candidate review remains immutable;
2. stale, cross-source, and locator-based document mutation still fail closed;
3. empty issue search returns a usable current cursor and exact missing issue
   read retains `not_found`;
4. valid repository file references succeed and invalid references produce
   actionable, bounded errors;
5. URL-only and explicit external dashboard-open intent are unambiguous in
   source-owned PISCT guidance;
6. a visible dashboard refreshes without overlap, retains selection and last
   good state, pauses while hidden, and recovers from transient failure;
7. all 28 MCP operation names, the P/I/S/C/T grammar, declarative lifecycle,
   request-local authority, immutable history, and read-only dashboard boundary
   remain intact;
8. focused and complete repository gates required by the eventual cycle plans
   pass without network acquisition; and
9. installed skills, `no-mcp/`, unrelated plans, dependencies, features, MSRV,
   versions, migrations, and public Rust front-door ownership remain unchanged.
