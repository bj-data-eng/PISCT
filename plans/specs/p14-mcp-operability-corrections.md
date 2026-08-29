# P14 MCP Operability Corrections

## P14-S00 Outcome

Make the installed PISCT coordination surface usable for ordinary coordinator
planning revisions, issue intake, and dashboard observation without private
database access, source-only identities, embedded-browser assumptions, or
manual page refreshes. Make every bounded local MCP operation return promptly,
remain cancellable, and make distributed worker/reviewer profile availability
truthful and fail-closed at the host boundary.

The correction preserves the P/I/S/C/T hierarchy, the declarative lifecycle,
all 28 MCP operation names, request-local workspace authority, append-only
history within the new fresh family, immutable planning revisions, and the
loopback read-only dashboard.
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
- installed custom-agent profile validation and exact host-unavailable dispatch;
- bounded verification behavior when a profile selects no configured checks;
- retryable stale-state and input-specific administrative error semantics; and
- millisecond-scale local command completion without retained locks after client
  timeout or cancellation; and
- workspace-scoped section identity that permits the same immutable planning
  packet in distinct authorized workspaces without cross-workspace collision;
  and
- repository check applicability that keeps the complete Rust suite at the
  initiative gate instead of applying it to every task and cycle.

P14 does not change path grammar, add or rename MCP operations, grant reviewers
write authority, weaken stale guards, retain numbered document-section selectors,
add server push, add a process supervisor, introduce a dependency or feature,
migrate an older database family, modify installed skills or `no-mcp/`, or
rewrite the P13 lifecycle.

Plane projects P01 and P02 and their issue rows are reproduction evidence only.
They are not authority for this specification, do not allocate P14 work, and
must not be used as a substitute for this reviewed planning packet.

## P14-S02 Evidence and defect register

Reviewed baseline: repository `main` at
`1691090ceec1a8b081fa2b1f80d1cb9f09fc2ed2`, installed plugin
`pisct/0.9.0+codex.20260828035442`, coordination catalog
`pisct:coordination:v10`, and workflow digest
`sha256:4ea7509734f026ff6b52925d20501a4f782dcc2f9f2a6436cbdaa76f10891fdc`.
Commit `4c42d1a7ccca2ec1d3bfaf1efd1ef7ebaf35308d` is historical evidence only:
it is the documentation rebuild before the later P14 revisions, distribution
corrections, and tracked smoke-fixture baseline.

| ID | State | Observed behavior | Required behavior | Impact/resolution |
| --- | --- | --- | --- | --- |
| `P14-D01` | resolved at `15357d254a81c0bf25c2a6a3ba2e8660564c3d1c` | `document_search` and `document_read` return ordinal locators such as `01`; `coordinator_edit` replace/move/archive requires a canonical UUIDv7 `section_id`. The only successful tests obtain that identity through private state. | The built-in UUIDv7 section identity is the sole public section selector for read, edit, review, and planning references; no numbered section locator exists. | A coordinator cannot revise existing planning through the 28-tool surface. This blocks the standing `planning_update` capability promised by P13. |
| `P14-D02` | resolved at `e9d88b5788c031847b4266f920fba226c3d9b2b8` | An issue search with no matches returns `not_found` and no current issue cursor. | A valid search with zero matches returns an empty deterministic page and the current cursor. Missing identity remains `not_found` for exact issue reads. | Search-before-create cannot acquire its required mutation guard in an empty scope. |
| `P14-D03` | resolved at `88e877af069183d95b0d4261f8db240797367c13` | `issue_create` rejected existing tracked repository paths as nonexistent and did not identify which path/root check failed. | File references resolve against the request-authorized worktree root; Git-object references use canonical repository identity. Rejection identifies the offending reference and reason without disclosing unrelated host paths. | Real MCP admission stores the Git common directory as repository identity, but file preflight treats it as the worktree and looks below `.git`; direct store tests incorrectly supply `CARGO_MANIFEST_DIR` and miss the mismatch. |
| `P14-D04` | resolved at `c52e6954232bda95dc32a8ed1ea8652b4106b7c5` | `dashboard_open` correctly returned a loopback URL, but current agent use opened that URL in Codex's embedded browser. The surface and guidance do not clearly distinguish URL retrieval from an explicit external-browser launch. | URL-only requests return the URL. An explicit open/show request uses the already-present system default browser facility and never the Codex embedded panel. | The dashboard opens in an unsuitable presentation surface despite valid server behavior. |
| `P14-D05` | resolved at `824a156c18b750a941f997d6b7b438798811523c` | `assets/dashboard.html` fetches the snapshot at startup and defines `refresh()`, but no timer, focus, visibility, or server event calls it. Changes appear only after manual refresh. | A visible dashboard refreshes bounded snapshots automatically, does not overlap requests, preserves local state, and degrades to its last good view during transient failure. | The dashboard is stale during live coordination and obscures state transitions. |
| `P14-D06` | resolved at `50353f581e5dc22ab2b943afbf8159662d5b462a` | The distributed plugin description still advertised the v8 workflow after the v10 declarative planning/sprawl/finalization cutover. | Installed metadata describes the compiled contract generation and lifecycle accurately. | The cachebuster and long description were updated to v10 before installation. Retain as regression history; no P14 implementation work remains. |
| `P14-D07` | resolved at `83fc8a0bf1cfcb445af6d99d838592d361ce2e61` | Plugin startup used `cargo run`'s debug profile, producing an approximately 2.4 GB build footprint and exceeding practical startup behavior. | The plugin builds/runs the optimized release binary with a bounded first-build allowance. | `.mcp.json` now uses `cargo run --release --offline --locked --quiet` and a 600-second startup timeout. Retain as distribution regression history. |
| `P14-D08` | resolved at `f855a76ff221aff0d1e3bd6a68fbea5f33d4176e` | Codex initialized with its stable default MCP protocol while PISCT admitted only `2026-07-28`; no plugin opt-in was set, so initialization failed after installation. | The plugin explicitly selects the protocol version its server declares and implements. | `.mcp.json` now sets `CODEX_MCP_PROTOCOL_VERSION=2026-07-28`. Retain as protocol-admission regression history. |
| `P14-D09` | resolved at `150ffb90d43ddf66b01393ddbf63e2a22d6bb2d9` | Sequence declarations accept `specification_sections` as arbitrary normalized strings. During P03 authoring, labels such as `P03-S01` were accepted even though `S01` canonically means Sequence 01 and the labels resolve to no document-section identity. | A declaration binds exact server-owned specification sections from the candidate planning documents and rejects missing, ambiguous, cross-project, archived, or stale targets atomically. | Planning dependencies can appear precise while having no referential integrity. Combined with P14-D01, coordinators cannot discover the UUIDv7 identities needed to author a real binding. |
| `P14-D10` | external blocker | All nine `agent-profiles/pisct-*.toml` files exist in source and the installed plugin cache, but every exact profile dispatch is rejected as an unknown `agent_type`; current Codex plugin manifests register skills, MCP, apps, and hooks but no agent roles. | PISCT validates and ships the nine source profiles, reports their host-unavailable state exactly, and never substitutes a generic role. Callable installation requires a Codex-owned plugin profile-registration capability that does not exist in the reviewed host baseline. | The documented worker, review, adjudication, and sprawl workflow cannot execute through its required authority boundaries until the host adds that capability. P14 records but cannot implement the host change. |
| `P14-D11` | resolved at `201874e36cdcf8b06ffec5f08852364732ddcf1f` | `reviewer_verify` and `coordinator_verify` on the planning-review assignment returned `incomplete` with `required_check_count=0`, an empty omission list, and no submission despite selecting no checks. Coordinator verification also accepted a reviewer assignment instead of rejecting the role boundary. | A role-specific verifier rejects the wrong role. For the correct role, a profile with no applicable checks returns a closed, explicit not-applicable/pass result that can satisfy its gate; `incomplete` is reserved for named missing evidence. | Review completion is impossible or ambiguous even when repository policy configures no checks for that action. |
| `P14-D12` | resolved at `c84f2733539a53d0c65329a36a8be5320ccc95d3` | Replaying a cycle-materialization request after another allocation advanced the workspace cursor returned nonretryable `authorization_denied`. Fresh inspection and retry then succeeded. | A stale allocation cursor is a typed retryable stale-state result with the exact inspect/retry recovery; authorization denial is reserved for an invalid authority boundary. | Normal allocation races are misclassified as permanent authority failures. |
| `P14-D13` | resolved at `acf82b5277e42f3548125461c43f1d6a2a9d1313`; `P14-EXT02` remains external | A planning-session `coordinator_edit` containing a task dependency exceeded the 120-second transport timeout while the outer command held the global planning-transition mutex and the dependency primitive tried to reacquire it. Cancellation left the server future alive, later mutations queued indefinitely, and reads still returned in 17–28 ms. On an independent fresh database, the first document-only planning edit also failed to return within six seconds. Terminating the installed process left Codex's plugin transport closed rather than reconnecting in-session. | No edit path reacquires a non-reentrant guard it already owns or blocks on hidden background work. Local control meets the exact 500/750 ms deadlines, observes cancellation, rolls back, releases every guard, and permits later calls. A fresh server reopens durable state. In-session Codex transport rebind remains external blocker `P14-EXT02`. | A single schema-valid edit can permanently disable planning mutation and force an application restart; even an otherwise empty fresh plane cannot reliably author its first planning document. |
| `P14-D14` | resolved at `59967ffc9e630466cfc0e17e794fa43624157ec4` | `admin_import` for a missing source path returned retryable `backend_error` with an operating-system message. | Missing, malformed, wrong-kind, or unreadable import inputs return closed input-specific errors; only genuinely transient storage/runtime failures are retryable backend errors. | Automation cannot distinguish a corrected request from a retry and receives an unstable host diagnostic as the public contract. |
| `P14-D15` | resolved at `d97878ec27c44d9788d1d50c953dba42367810dd` | After two reviewed cycles were materialized and their cycle documents were legitimately edited, restarting the exact release server rejected durable event 29 as `corrupt_ledger: materialized cycle entity or document diverges`. | Every accepted event sequence reopens and rebuilds deterministically after later valid mutations. Historical materialization validation distinguishes immutable entity identity from the document's legitimate later generation and sequence. | Accepted coordination state is usable only for the lifetime of one process; a restart converts ordinary planning progress into an unrecoverable ledger-admission failure. |
| `P14-D16` | resolved at `cbd321a7edd4b0f4c1b35ef16707bd0beb7d0514` | The required all-targets gate imports the same canonical packet into two distinct authorized workspaces and deterministically fails `UNIQUE constraint failed: coordination_document_sections.section_id`. The v11 table makes `section_id` process-global even though every selector and parent/document check is request-workspace scoped. | A section UUID identifies one logical section within one document lineage. The same UUID is preserved between that lineage's mutable document and immutable revisions and may occur independently in distinct workspaces; reuse by a different document lineage in the same workspace fails closed. Every lookup binds the workspace and expected mutable-document or revision source. | A valid multi-workspace import crashes three existing isolation tests and blocks every configured task/cycle gate after C02. The schema correction requires a fresh v12 family with no migration or alias. |
| `P14-D17` | resolved at `a63873c562a9878b9377cc998f6bae9e33fd0de1` | The accepted P13 verification model and current public docs assign exact RED/GREEN to `task_focused`, affected unit/integration coverage to `cycle_unit`, and the complete repository gate to `initiative_full`, but `.pisct/checks.json` assigns `rust-test-all-targets` to all three profiles. | The complete all-targets suite is selected only by `initiative_full`. Reviewed task plans name exact focused tests, reviewed cycle plans name affected unit and necessary integration tests, and their ordinary format/Clippy/Git checks remain registered at those profiles. | Independent D16 and C04 defects mutually block each other's task/cycle all-targets gate even though each focused correction is green. The overbroad configuration defeats lifecycle test tiers and makes narrow serial correction cycles impossible to close. |

All PISCT-owned defect entries are resolved. `P14-D10` and the `P14-EXT02`
portion of `P14-D13` remain explicit Codex-host capability blockers; neither is
represented as implementable PISCT work or covered by a generic fallback.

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

For `P14-D09`, P03 sequence authoring supplied human labels beginning with `S`
to mean specification sections. The plane accepted and hashed them even though
`Sxx` is the canonical sequence path component. Current normalization treats
`specification_sections` as a bounded text list; tests use free strings such as
`P09-S09.2`, and no publish or review boundary resolves them against the
candidate's document-section records. The pending P03 review reservation was
administratively released when the ambiguity was discovered.

For `P14-D10`, fresh exact-profile dispatches of `pisct-worker`, every planning,
task, holistic, root-integration, instruction, and sprawl reviewer, the sprawl
sub-reviewer, and the adjudicator all failed before agent creation with
`unknown agent_type`. The same host lists the installed PISCT skills but lists
only the transition-time Surgeist custom profiles as callable agent types.
Source ships nine PISCT profile TOMLs, while `.codex-plugin/plugin.json` has no
profile registration field or generated host-registration artifact.
The reviewed Codex source confirms that plugin manifests admit `skills`,
`mcpServers`, `apps`, `hooks`, and `interface`, while custom agent roles are
discovered from repository `.codex/agents/*.toml` or explicit `[agents.*]`
configuration. Plugin installation does not project a plugin-relative profile
directory into either source, and PISCT has no authority to edit global Codex
configuration as an install side effect. This is external blocker
`P14-EXT01`, not an unspecified PISCT implementation task.

For `P14-D11`, direct planning-review prompt retrieval succeeded, proving the
assignment and MCP role were current. Both verification entry points returned
the same zero-check `incomplete` bundle. The coordinator entry point did not
reject the reviewer role. A synthetic clean planning submission was used only
to continue the adversarial smoke; it is not valid review evidence.

For `P14-D12`, materializing `P03/I01/S01/C01` advanced the allocation cursor.
The already-inspected request for `P03/I02/S01/C01` then failed as
nonretryable authorization denial. Reinspection produced a new cursor and the
otherwise identical allocation succeeded, isolating stale-state
classification rather than authority as the cause.

For `P14-D13`, `mcp.rs::coordinator_edit` acquires
`planning_transition_guard` before dispatch. Its dependency branch reaches
`lifecycle.rs::edit_document_and_action_dependencies`, which acquires the same
Tokio mutex again. The mutex is not reentrant. The timed-out MCP request
remained alive after client cancellation while holding the outer guard. A
subsequent document-only edit waited more than 31 seconds and was terminated;
its draft remained generation zero. Read calls remained fast, proving the
database itself was responsive. A separate optimized server against a fresh
database completed create/start/prompt immediately but its first document-only
planning edit also produced no response within six seconds, proving the
ordinary edit boundary has another liveness failure beyond the dependency
branch's proven recursive acquisition. The exact installed `pisct-mcp serve`
process was terminated and reaped, after which the already-bound Codex tool
transport returned `Transport closed` in 11 ms and did not recreate the server.

For `P14-D14`, a missing import file was a complete deterministic input error,
but `admin_import` surfaced it as retryable backend failure rather than a
closed missing-input result.

For `P14-D15`, the exact optimized binary reopened the same durable database
after the wedged process was reaped and failed in 48 ms at event 29. The
materialization historical validator reads the current entity/document
projection and requires document generation zero plus the materialization event
sequence. Later accepted cycle-document edits legitimately advance both fields,
so restart validation compares final mutable projection state with an earlier
event's initial state and falsely declares corruption. This is a replay/projection
validation mismatch, not a SQLite failure.

For `P14-D16`, C04's first required `cargo test --offline --locked --all-targets`
gate passed 862 tests but failed three existing cross-workspace isolation tests.
Each failure reproduces alone before C04 behavior and stops at
`coordination_document_sections.section_id`. The strict bootstrap fixtures
intentionally reuse one canonical packet across separate repositories/workspaces;
the packet's immutable UUIDv7 section IDs are therefore equal while its workspace
authority is distinct. `section_id TEXT PRIMARY KEY` is the only global boundary:
document/revision selectors, parent validation, and public mutation already carry
workspace and source-document authority. The failed C04-T1 patch was committed as
`abc6c0acc5e9ae4161b69881817e21845e9f70f1` and reverted byte-for-byte at
`c91af76` so this schema correction can receive its own reviewed cycle before C04
resumes. Neither commit is accepted C04 implementation evidence.

`P14-C12` owns only D17 and is the immediate post-C02 check-policy correction.
`P14-C11` then owns only D16: workspace-scoped section identity and the fresh v12
family. C03 and C04 stay paused until C11 is published and remotely read back.
This ordering does not merge D16 into either cycle or create a semantic dependency
between their planning-mutation and replay work; it restores the declared gate
tier so each narrow cycle can prove its own affected boundary before the eventual
initiative-wide composition gate.

For `P14-D17`, C11-T1 made all three D16 regressions green, then the configured
task gate reached four already-isolated C04 direct-reopen failures. Reversing the
order cannot help: the unchanged D16 failures block C04's same all-targets task
gate. The deadlock is created by check applicability, not either correction.
P13-S03.2 and the repository's `docs/how-to.md` and `docs/explanation.md` already
define the intended lifecycle tiers. `P14-C12` therefore corrects only the
repository check-policy profile membership before C11 resumes; it neither waives
nor repairs any test failure.

The plane issue UUIDs created during diagnosis are trace evidence:

- `01a046a0-47ae-7910-ae55-d3e9f3033cb0` for `P14-D01`;
- `01a046a0-47ae-7910-ae55-d417035c02db` for `P14-D02`; and
- `01a046a0-47ae-7910-ae55-d44ffc738729` for `P14-D03`.

### P14-S02.2 Completed adversarial smoke coverage

The v10 smoke project `P03` reached two initiatives, one sequence per
initiative, and five ordered cycle declarations per sequence. Its accepted
planning decision was synthetic and is evidence only. Two first cycles and one
task per cycle materialized before edit deadlock and restart corruption made
further lifecycle closure impossible. A fresh temporary plane repeated project,
initiative, and sequence creation and reproduced the first-edit stall without
reusing P03 state.

Every public operation received at least one real request:

| Surface | Operations exercised | Result class |
| --- | --- | --- |
| coordination | `coordinator_start`, `coordinator_next`, `coordinator_prompt`, `coordinator_create`, `coordinator_reopen`, `coordinator_edit`, `coordinator_publish`, `coordinator_verify`, `coordinator_submit`, `coordinator_status`, `coordinator_generate` | success, modeled rejection, stale retry, role rejection, deadlock, and synthetic continuation paths observed |
| role | `worker_prompt`, `worker_verify`, `reviewer_prompt`, `reviewer_verify` | prompt success, role mismatch, unavailable profile, and zero-check incomplete behavior observed |
| document | `document_read`, `document_search` | bounded reads succeeded and exposed numeric/non-mutable locators |
| issue | `issue_create`, `issue_search`, `issue_read`, `issue_update` | create/read/update and stale guard succeeded; empty search and file-reference defects reproduced |
| evidence and utility | `git_evidence`, `commit_validate`, `dashboard_open`, `tool_help` | empty Git evidence, valid commit syntax, URL return, and authoritative help readback observed |
| administration | `admin_correct`, `admin_import`, `admin_purge` | reservation recovery and purge preview succeeded; missing import was misclassified; no purge executed |

All nine exact installed profile identities were dispatched and all nine were
rejected as unknown. No generic fallback counts as profile success. The tracked
fixture baseline is commit
`1691090ceec1a8b081fa2b1f80d1cb9f09fc2ed2`; the stalled lifecycle prevented
valid worker checkout/submission and Git-span attribution, which is the observed
product outcome rather than omitted smoke coverage.

No verification suite, destructive purge, publication push, generated-plan
apply, or unauthorized corrective source change was performed. All temporary
role-owned server processes were terminated and reaped. The original durable
database remains byte-preserved as failure evidence.

### P14-S02.3 External platform blockers

The reviewed Codex source baseline is
`6be2a6ca952ac9f70676ce4dd07fda27175aa9dd`. `P14-EXT01` is the absence of a
plugin-to-agent-role registration path: the plugin manifest parser has no agent
field, custom-role discovery reads repository `.codex/agents`, user/system
`agents/` directories, or explicit `[agents.*]` configuration, and spawn rejects
names absent from that host registry. None of those sources is plugin-relative.

`P14-EXT02` is the absence of automatic general stdio restart-on-EOF and of a
rebind interface callable by the plugin server. Codex already exposes the
host-driven `config/mcpServer/reload` endpoint and an internal forced-refresh
operation; either can replace a closed connection in the same application
session when the host invokes it. Once Codex observes EOF from the configured
stdio child, however, PISCT cannot write on that closed channel or request the
reload itself. Neither blocker authorizes PISCT to edit Codex, global user
configuration, a target repository, or installed plugin cache. P14 completes
its owned work by preserving exact fail-closed diagnostics and server restart
correctness; callable profiles and automatic or plugin-initiated rebind remain
host work at this baseline.

## P14-S03 Document identity contract

### P14-S03.1 Stable mutation identity

Document search and read retain one concise-text representation and no
structured output schema. The built-in lowercase UUIDv7 `section_id` replaces
the numbered locator everywhere; it is not duplicated by another identity or
display-number field. Title rows use `outline` because a document title is not a
section. The grammars become:

```text
search section: <source-token> <section-id> <json-string-excerpt>\n
search title:   <source-token> outline <json-string-excerpt>\n
outline title:  <source-token> outline root <json-string-title>\n
outline section:<source-token> <section-id> <parent-section-id|root> <json-string-heading>\n
body:           @@ <source-token> <section-id> <start>..<end>/<total> <json-string-heading>\n
```

The following body bytes and framing newline remain exactly as defined by the
existing counted-body contract. Outline order remains authored document order;
the explicit parent identity preserves hierarchy without ordinal encoding.

Public request and continuation fields named `locator` become `section_id` for
section selection and body continuation. Search continuation ordering binds the
rank, source, section identity, and server-owned document order. The identity is
copied unchanged into `coordinator_edit.section_id` and every typed planning
reference. Archived sections retain the same identity and are selected only
when the request's archived policy permits them; they receive no alternate
`@uuid` syntax.

Basis/request digests bind the revised request and rendering contract. Exact
response accounting charges each UUID and parent token. Page reduction, body
chunking, and the one-MiB ceiling otherwise remain unchanged. Numeric locators,
`S01`-style authored section labels, headings, and body text never identify a
section.

Section identity is scoped by the request-authorized workspace and owning
document lineage. Import preserves the packet's canonical UUIDv7 bytes, so the
same packet may carry the same `section_id` values in distinct workspaces without
collision or cross-workspace visibility. Within one workspace, one section UUID
may appear in the lineage's mutable document and every immutable revision derived
from it, preserving the frozen target identity required by P14-S03.4; the UUID
cannot be reused by a different document lineage. Every read, continuation,
binding, parent lookup, edit, replay, and purge query includes the workspace and
expected mutable-document or revision source guard rather than relying on
process-global UUID uniqueness.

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
-> document_search/read on the returned draft basis using section_id
-> coordinator_edit with the same section_id and session guards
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

### P14-S03.4 Typed specification-section bindings

`specification_sections` ceases to be authored prose. Each declaration input is
the closed object `{path,section_id}` where `path` is either the exact project
document or the declaring sequence's owning initiative document and
`section_id` is the lowercase UUIDv7 returned by document authoring or readback.
Sequence, cycle, task, sibling-initiative, and external-project documents are
not specification owners and cannot be targeted.

During the sequence-edit transaction, the server resolves every target and
captures a server-owned binding containing document identity, exact draft
generation, draft basis digest, section identity, and section content/placement
digest. The request does not author those guards. Duplicate targets,
title/outline targets, archived sections, wrong-owner paths, stale drafts, and
unknown identities reject the entire edit batch without allocation or mutation.

Every insert receipt returns its server-generated `{path,section_id,generation}`
so a coordinator can author a later sequence edit without reading private
state. Replace, move, archive, and restore receipts identify their affected
sections using the same shape. No client supplies a new section identity.

Candidate publication requires each bound source document to be included as a
revision produced from the exact captured generation and basis. It revalidates
the section as active with the exact captured content/placement digest, then
atomically freezes `{revision_path,section_id}`. Any intervening insert,
replace, move, archive, restore, source revision, or draft-basis change makes
the declaration stale; the coordinator must rebind it through a fresh guarded
sequence edit. There is no subjective “same meaning” comparison.

Planning-review prompts, available-cycle results, generated plans,
status/dashboard projections, replay, and renderers carry the frozen target
rather than authored prose. `PromptSection` removes `number`; its only section
reference is `{revision_path,section_id}` alongside kind, heading, and body.
Prompt ordering may use server-owned document order internally but serializes no
ordinal. Generated Markdown never prefixes a heading with a section number; if
round-trip identity is required, it emits the section UUID in renderer-owned
metadata rather than inventing another label. A heading remains human prose and
never becomes identity. The sequence digest covers ordered typed targets and
captured source bindings.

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

## P14-S07 Profile, runtime, and public contracts

### P14-S07.1 Installed profile registration

`agent-profiles/` remains the one PISCT-owned source set for worker, planning
reviewer, task reviewer, holistic reviewer, adjudicator, root-integration
reviewer, instruction reviewer, sprawl reviewer, and sprawl sub-reviewer.
Plugin validation proves the set is exact and that each TOML preserves its
model, reasoning effort, sandbox, focused skill, MCP prompt/verify entry point,
read/write boundary, process cleanup, and delegation rule.

The reviewed Codex host has no plugin-manifest field or plugin-loader path for
agent profiles. It discovers repository-local `.codex/agents/*.toml` and
explicit `[agents.*]` configuration only. PISCT does not copy profiles into a
target repository, edit global Codex configuration, add an installer hook, or
claim generic fallback as profile execution. Its workflow and plugin metadata
state the exact host-unavailable blocker when dispatch rejects a shipped name.

`P14-EXT01` blocks callable installed profiles until Codex owns a plugin-relative
agent-profile registration capability. That future host contract must preserve
plugin namespacing and expose the exact registered names through the same agent
registry used by `spawn_agent`. P14 contains no speculative host patch or local
parallel registry.

### P14-S07.2 Local latency, cancellation, and recovery

PISCT commands perform bounded local validation, SQLite/Turso transactions, Git
reads, or already-configured process work. Two hard constants own timing:
`LOCAL_CONTROL_DEADLINE_MS = 500` for server-controlled work and
`LOCAL_E2E_DEADLINE_MS = 750` for the complete local transport. The release
harness observes the first as the **server-control proxy** from the client's
completed request write and flush through complete response arrival at its
stdout reader. It observes end to end from immediately before that request
write through the same arrival. Any breach is a concrete performance/liveness
failure, never ordinary background work described as “in flight.”

The deadlines apply to all 25 operations other than `coordinator_verify`,
`worker_verify`, and `reviewer_verify`, covering every legal operation variant
and at least one malformed, stale, or inapplicable path per operation. “Every
legal variant” means every leaf of a mandatory closed top-level request union,
including required wrappers and required nonempty item paths; optional or
zero-length collection unions and ordinary field-value combinations do not
expand the matrix. The semantic top-level generation `mode` is also closed.
The release conformance fixture derives this inventory from the compiled input
schemas, runs 1,000 total requests with 32 in flight, and requires every
individual request to meet both observable deadlines.
Malformed closed-enum input may fail at transport deserialization before a
semantic `structuredContent` result exists; that case must retain the public MCP
error envelope and an exact schema-boundary diagnostic. Maximum-bound
cases include a 10,000-line body below the one-MiB request limit, 128 edit
operations, 512 stored sections, 4,096 search/graph candidates, and maximum
bounded result pages where applicable. Import timing covers the largest
canonical packet jointly admissible under the four-MiB per-entry bound and the
manifest's required copy of section content, plus deterministic rejection of an
authored 64-MiB packet that violates the per-entry invariant. Git evidence uses
two jointly admissible maxima under its one-MiB aggregate input bound: 512
minimal commits and one admitted commit with 1,024 changed paths. Their
512-by-1,024 Cartesian product is not a legal maximum and must reject at the
aggregate bound. The harness never raises a source-owned limit or duplicates
data differently to manufacture an impossible state. A case uses only the
limits owned by its operation; inapplicable maxima are not fabricated.

For the three verification operations, request validation, policy selection,
process spawn, and post-process persistence each meet the 500 ms control
deadline. Only the configured repository subprocess interval may exceed it and
remains bounded by that check's declared timeout. Cancellation is observed
within 500 ms; owned subprocess termination/reaping retains its existing bounded
cleanup deadline and is reported separately from command correctness.

Lock ownership is single-layer and explicit. A command boundary may hold a
planning-transition guard and call only `_under_planning_transition` primitives
that never reacquire it, or delegate acquisition wholly to the primitive. The
same rule applies to writer and repository-mutation guards. Lock order is fixed,
covered by concurrent adversarial tests, and contains no recursive acquisition.

Every wait before a database commit's point of no return observes request
cancellation. Cancellation before that point rolls back the active transaction,
terminates and reaps only request-owned subprocesses, releases all guards, and
leaves the next request able to complete. Once the final cancellation check
admits commit, the commit future exclusively owns the transaction: it is awaited
without cancellation and its exact committed or failed outcome is reported. A
client timeout cannot leave an orphaned mutation future or an ambiguous
cancelled/no-write response for a commit that may land. A newly launched server
reopens the durable ledger and serves an independent client. Rebinding Codex's
already-closed plugin transport is
`P14-EXT02`: the reviewed host exposes no automatic stdio recovery or
restart/rebind interface to PISCT. The host may invoke its existing same-session
MCP reload endpoint; PISCT reports the immediate transport blocker rather than
promising server-owned recovery or adding a supervisor.

Startup validation and projection rebuild are prefix-correct. A historical
event is validated against the state at its event prefix or against immutable
identity fields only; it is never compared to a later mutable projection as if
no valid successor event existed. Later document edits may advance generation,
content, title, and last-event sequence without invalidating the entity and
document identities established by materialization. Reopening after every
accepted event prefix yields the same current projection and receipts.

### P14-S07.3 Verification and error classification

Worker and reviewer verification entry points require their exact assignment
role. Coordinator verification accepts only coordinator-owned verification
actions. Wrong-role calls fail before executing or persisting checks.

Each verification profile has a closed empty-applicability result. When no
check applies, the verifier records why and returns gate-satisfying
`not_applicable` evidence. When required named checks are missing, it returns
`incomplete` with those exact omissions. Empty omissions and zero required
checks cannot produce `incomplete`.

Repository check applicability follows the declared lifecycle tiers. The exact
task RED/GREEN commands come from the reviewed task packet; the affected unit and
necessary integration commands come from the reviewed cycle packet. Registered
format, required Clippy, and Git-integrity checks remain applicable at those
boundaries. The repository-wide `cargo test --offline --locked --all-targets`
check belongs only to `initiative_full`, alongside the other complete-gate
backstops. Removing it from task and cycle profiles is not a waiver: every named
focused/affected command remains mandatory, and the initiative full gate must
eventually compose all corrections without exclusions.

Stale generations, cursors, contexts, and retry tokens use retryable stale-state
errors with exact current-inspection recovery. Authority errors identify a real
scope, role, repository, or capability violation and are nonretryable until
authority changes. Administrative file inputs distinguish missing, malformed,
wrong-kind, unreadable, and transient backend failure without exposing unrelated
absolute host paths.

### P14-S07.4 Compatibility

The MCP tool count and names remain exact. Changes are additive or corrective:

- document read/search replace numeric locator request/result fields with the
  built-in UUIDv7 `section_id` and expose parent identity in outline rows;
- sequence declaration inputs replace free-text specification-section labels
  with guarded `{path,section_id}` targets, and accepted/readback surfaces use
  frozen `{revision_path,section_id}` targets;
- review prompt/readback schemas remove numeric section fields, and generated
  planning renderers emit no numbered section headings;
- issue search maps valid empty results to success;
- issue reference errors become path-specific and source-authoritative;
- dashboard guidance gains explicit external-presentation routing;
- dashboard assets refresh existing snapshot data automatically;
- shipped exact PISCT profiles are validated as a complete source set and their
  current host-unavailable state is reported without fallback;
- verification exposes role-correct zero-applicability evidence;
- stale and administrative failures have actionable typed classification; and
- command cancellation cannot strand coordination locks or the host transport.

The concise text grammar change is behavior-breaking for closed consumers even
though the operations retain no structured output schema. Update the compiled
catalog/contract digest and use the repository's breaking-commit convention.
Plugin cachebuster/version synchronization remains project-finalization work;
do not create a second output representation for compatibility.

P14's final exact fresh database family is `pisct:coordination:v12`. It retains
v11 typed draft bindings and frozen revision targets, and replaces the v11
process-global section primary key with workspace-scoped section identity. No
persisted declaration field accepts a legacy string label. There is no migration,
compatibility decoder, alias, reset, or best-effort resolution. A v10, v11,
partial-v12, extra-object, or digest-mismatched store is rejected byte-preserved
before MCP publication. The live P03 reproduction, intermediate v11 state, and
all v10 state remain evidence only and are not imported.

Append-only history, immutable candidates, replay, rebuild, retry, purge, and
readback guarantees apply inside v12. Because a v12 server never admits v10 or
v11 records, legacy numeric/prose labels and global-section-key assumptions cannot
reappear through status, dashboard,
candidate, available-cycle, generated-plan, or renderer paths. Dependencies,
features, MSRV, public Rust front-door modules, and `unsafe` policy remain
unchanged. Package/plugin version and cachebuster synchronization occurs only at
project finalization under existing versioning authority.

## P14-S08 Error and behavior matrix

| Case | Result | Write |
| --- | --- | --- |
| mutable section read | canonical `section_id` selector | none |
| immutable revision read | canonical `section_id` selector; immutable source remains read-only | none |
| edit with current returned ID and guards | new draft generation/receipt | one atomic batch |
| edit with numeric label, malformed ID, archived/stale ID, or wrong project/generation | closed specific error | none |
| same canonical packet imported into distinct authorized workspaces | both imports preserve the same UUID bytes under separate workspace authority | one atomic batch per workspace |
| same section identity in one lineage's mutable document and derived immutable revisions | identity preserved; each access binds the expected mutable-document or revision source | only the authorized revision/publication write |
| duplicate section identity in a different document lineage within one workspace | closed lineage/identity collision | none from rejected import/edit |
| sequence declaration with current project-local section targets | declaration stores typed targets; publication freezes revision targets | one atomic batch |
| sequence declaration with prose, missing, archived, duplicate, stale, or cross-project target | closed specific error | none |
| bound specification source changes before candidate publication | stale binding; coordinator must rebind against current draft | none from publication |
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
| exact PISCT profile dispatch on reviewed host | exact `P14-EXT01` host-capability blocker; no generic fallback | none |
| missing, duplicate, or invalid shipped profile source | PISCT plugin validation fails closed | none |
| wrong-role verification call | role error before check selection | none |
| correct role with no applicable checks | explicit gate-satisfying not-applicable evidence | evidence only as owned by that boundary |
| task or cycle verification policy selection | exact plan-owned focused/affected tests plus registered ordinary boundary checks; no repository-wide all-targets selection | evidence only |
| initiative verification policy selection | complete repository all-targets check selected | evidence only |
| stale allocation cursor | retryable stale result with inspect/retry recovery | none |
| missing import source | closed missing-input error | none |
| cancelled request before commit ownership | rollback, owned-process cleanup, all guards released | none retained |
| cancellation after commit ownership | await commit and report its exact outcome | committed mutation on success |
| non-verification request within declared bounds | server control ≤500 ms and local release round trip ≤750 ms | operation-specific |
| request after prior cancellation | meets the same independent 500/750 ms deadline | operation-specific |
| restart after materialization followed by document edits | ledger admits and rebuilds the exact current projection | none beyond deterministic rebuild |

## P14-S09 Code and proof outline

Implementation should reuse current command boundaries, document projections,
planning-session engine, issue preflight, dashboard snapshot renderer, and
browser-neutral asset code. It must not introduce a parallel planner, issue
store, dashboard transport, or stage-specific lifecycle branch.

Named proof obligations:

- `public_document_read_exposes_editable_section_identity`;
- `public_section_identity_round_trips_through_guarded_replace_move_archive`;
- `numeric_section_labels_are_rejected_across_read_edit_and_declaration`;
- `same_section_identity_is_scoped_by_workspace_and_document_lineage`;
- `section_identity_survives_mutable_to_immutable_revision_freeze`;
- `duplicate_section_identity_across_same_workspace_lineages_fails_atomically`;
- `planning_update_round_trip_from_each_drafting_capable_state`;
- `candidate_review_remains_immutable_until_withdrawal_or_review_return`;
- `section_insert_receipt_supplies_sequence_binding_identity`;
- `sequence_declaration_rejects_unresolved_specification_section_text`;
- `candidate_publication_freezes_revision_section_targets`;
- `sequence_binding_rejects_non_specification_document_paths`;
- `sequence_binding_stales_after_any_bound_source_generation_change`;
- `candidate_publication_rejects_archive_replace_move_and_revision_races`;
- `review_prompt_and_generated_plan_emit_no_numeric_section_labels`;
- `v12_rejects_v10_and_v11_families_byte_preserved`;
- `v12_replay_and_rebuild_preserve_typed_targets_and_workspace_scoped_sections`;
- `returned_or_withdrawn_session_has_canonical_next_operation`;
- `empty_issue_search_returns_cursor_and_no_rows`;
- `exact_missing_issue_read_remains_not_found`;
- `issue_reference_resolves_against_authorized_repository_root`;
- `issue_reference_error_names_rejected_input_and_reason`;
- `dashboard_open_guidance_routes_explicit_open_to_system_browser`;
- `dashboard_refresh_never_overlaps_requests`;
- `dashboard_refresh_preserves_selection_and_last_good_state`;
- `dashboard_visibility_and_backoff_use_one_refresh_loop`;
- `shipped_pisct_profile_source_set_is_exact_and_valid`;
- `unavailable_host_profile_dispatch_fails_without_generic_fallback`;
- `verification_rejects_wrong_assignment_role`;
- `repository_all_targets_check_is_initiative_only`;
- `zero_applicable_checks_return_explicit_gate_satisfying_evidence`;
- `stale_materialization_cursor_is_retryable_and_recoverable`;
- `admin_import_classifies_missing_source_as_input_error`;
- `planning_edit_never_recursively_acquires_transition_guard`;
- `cancelled_edit_releases_all_guards_and_rolls_back`;
- `all_non_verification_operations_meet_500ms_control_deadline`;
- `release_transport_1000_request_contention_meets_750ms_each`;
- `verification_control_segments_meet_500ms_around_configured_process`;
- `maximum_bounded_payload_variants_meet_local_deadlines`;
- `concurrent_bounded_edits_complete_without_head_of_line_stall`;
- `fresh_server_reopens_durable_ledger_after_runtime_loss`;
- `restart_after_materialized_cycle_document_edits_preserves_ledger`; and
- `every_accepted_event_prefix_rebuilds_to_its_exact_projection`.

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
2. stale, archived, cross-project, wrong-generation, and numeric-label document
   mutation still fail closed, while the same immutable section UUID may exist
   independently in distinct authorized workspaces without collision;
3. sequence declarations bind exact candidate section records and cannot accept
   plausible free-text labels or stale/cross-project identities;
4. empty issue search returns a usable current cursor and exact missing issue
   read retains `not_found`;
5. valid repository file references succeed and invalid references produce
   actionable, bounded errors;
6. URL-only and explicit external dashboard-open intent are unambiguous in
   source-owned PISCT guidance;
7. a visible dashboard refreshes without overlap, retains selection and last
   good state, pauses while hidden, and recovers from transient failure;
8. all 28 MCP operation names, the P/I/S/C/T grammar, declarative lifecycle,
   request-local authority, immutable history, and read-only dashboard boundary
   remain intact;
9. every shipped PISCT profile source is valid and exact, unavailable host
   dispatch reports `P14-EXT01`, and no generic role is accepted as coverage;
10. verification rejects wrong-role calls, represents zero applicability without
   an impossible incomplete state, and classifies stale and administrative
   failures with exact recovery semantics;
11. every non-verification operation and variant meets the 500 ms server and
   750 ms release round-trip deadlines, including the specified 1,000-request
   contention and maximum-bound payload cases; verification control segments
   meet 500 ms around only their configured repository-process interval;
12. adversarial concurrent, cancelled, stale, and large bounded requests complete
   without recursive locking, retained guards, orphaned mutation futures, or
   transport-wide head-of-line blocking;
13. restart and rebuild after every accepted event prefix preserve later valid
   document generations and exact current state without false corruption;
14. server restart reopens durable state while in-session Codex transport rebind
   remains explicit external blocker `P14-EXT02` rather than PISCT-owned work;
15. task-focused and cycle-affected commands pass without network acquisition,
   `rust-test-all-targets` is selected only by `initiative_full`, and the final
   complete repository gate passes without exclusions; and
16. installed skills, `no-mcp/`, unrelated plans, dependencies, features, MSRV,
   versions, migrations, and public Rust front-door ownership remain unchanged.
