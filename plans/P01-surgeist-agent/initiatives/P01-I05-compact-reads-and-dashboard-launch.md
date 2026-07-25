# I05 Compact Reads And Reliable Dashboard Launch

- Workspace: `surgeist-agent`
- Project: `P01` Surgeist Agent
- Initiative: `P01/I05`
- Owning repository: `surgeist-agent`

## I05-O1 Outcome

Read-only MCP operations return concise, deterministic plain-text summaries by
default so routine coordination does not spend model context on repeated JSON
keys and historical detail. Every read-only tool accepts one common
`format: "json"` request parameter that returns its complete typed JSON result
when exact fields are required.

The workspace discovery tool is named `get_workspaces`. The old
`list_workspaces` tool and corresponding Rust type names do not remain.

The MCP Apps dashboard widget opens the running local dashboard when its
`Open dashboard` button is pressed in Codex. A successful status means the
operating system accepted the launch request. The ordinary Codex
`Web preview` link remains a separate host-owned way to open the same URL.

## I05-N1 Non-Goals

- No cloud relay, remote telemetry, public listener, TLS termination, redirect
  service, deep link, or non-loopback dashboard URL.
- No persistence, hierarchy, event, command, eligibility, attribution, import,
  commit-validation, or coordination-run semantic change.
- No arbitrary URL input, shell execution, added third-party process helper, or
  new Rust crate dependency. The named operating-system URL opener is the only
  permitted process boundary.
- No compatibility alias, deprecated route, dual tool name, or response-shape
  negotiation outside the exact `format` parameter.
- No JSON-shaped text, Markdown table, decorative heading, explanatory prose,
  color code, locale-sensitive rendering, or duplicated text-plus-JSON success
  result.

## I05-E1 Current Evidence

All nine registered read-only tools currently return `Json<T>`:

```text
validate_commit_message
preview_repository_history_import
get_review_commits
get_work_queue
list_workspaces
get_workspace_cursor
get_timeline
get_coordination_runs
open_dashboard
```

`get_work_queue(scope: "P01")` returns the complete nested project hierarchy,
including completed initiatives, revisions, cycles, tasks, and every direct Git
attribution. A path-existence and scheduling read therefore emits historical
objects unrelated to the immediate decision. Scoping helps only after the
desired child path is known.

`list_workspaces` and `get_workspace_cursor` already return small data models,
but their JSON keys still provide no value for the default agent-facing read.
Other readers vary in size as timelines, commit scopes, import plans, and
coordination runs grow.

The production widget currently sends:

```text
ui/open-link { url: "http://127.0.0.1:<ephemeral-port>/" }
```

Codex initializes the bridge with `openLinks` and resolves that request, so the
widget reports `Dashboard opened`. The installed Codex MCP-app host validates
only `https:` at its `openExternal` boundary. It discards the loopback `http:`
URL without returning an error. The neighboring host-owned `Web preview`
control opens the same URL, proving the dashboard and Codex's ordinary
local-link path are healthy.

## I05-B1 Ownership And Trust Boundaries

`surgeist-agent` owns tool names, request schemas, success representations,
summary formatting, full typed results, the widget, the dashboard URL, and the
local process launch. MCP remains JSON-RPC on the wire; "plain text" means the
successful tool result contains one MCP text content block and no
`structuredContent`.

Canonical plans remain semantic authority, the projection remains current-state
authority, the ledger remains audit evidence, and Git remains commit authority.
Summary mode changes representation only. It must be derived from the same
validated request and result object used by JSON mode; it is never a second
query or alternate state interpretation.

The server creates `DashboardInfo` only after binding `DashboardServer` to a
loopback socket. The launch operation accepts no URL, program, or argument from
the caller and opens only `TelemetryService`'s stored `dashboard_url`.

## I05-F1 Common Read Format

Add one public enum:

```text
ReadFormat = "summary" | "json"
```

Every read-only tool request exposes:

```text
format?: ReadFormat
```

Existing read request types gain that field. `open_dashboard` gains a typed
`OpenDashboardRequest` containing only `format`; an empty argument object still
selects summary mode.

The field is optional and defaults to `summary`. `ReadFormat` remains the
deserialized request field type, so a value outside its two schema-enumerated
variants is rejected by RMCP as protocol invalid parameters before a handler
runs; it is not a domain `invalid_input` result. Existing request fields retain
their current validation. No environment variable, server default, client
capability, or tool-specific flag changes the selected format.

### Summary Mode

Summary mode returns exactly one MCP text content block and no
`structuredContent`. The text is UTF-8, uses LF, has no trailing whitespace,
and has one final newline when nonempty. A genuinely empty collection returns
an empty text block. Fields are separated by one tab.

Every dynamic string field uses the following lossless encoding before it is
inserted into a record:

| Input value or scalar | Encoded text |
| --- | --- |
| present empty string | `\E` |
| `\` | `\\` |
| TAB | `\t` |
| CR | `\r` |
| LF | `\n` |
| U+0020 SPACE in a leading or trailing field run | `\s` |
| any other Unicode whitespace in a leading or trailing field run | `\u{HEX}` |
| any other Unicode control scalar | `\u{HEX}` |
| any other scalar | unchanged |

`HEX` is uppercase, has no leading zeroes, and contains the scalar value.
Leading and trailing runs are determined from the original field's Unicode
scalar sequence before any scalar is encoded; a field containing only spaces
encodes every space as `\s`. The whole-field token `\E` decodes only as a
present empty string and is invalid when embedded in another encoded field.
Decoding recognizes exactly those escape forms and rejects malformed or
unknown escapes. Every dynamic string is encoded, including a trailing
free-text field. Fixed record tags, numeric values, booleans, and documented
snake-case enum values are emitted directly. `\N` is the absent-value sentinel;
a present literal `\N` therefore encodes as `\\N`, and a present literal `\E`
encodes as `\\E`. Canonical hierarchy paths cannot contain commas, so
comma-separated path lists are unambiguous after each member receives the same
encoding. An absent scalar or empty list is `\N` where an exact grammar permits
that sentinel.

Summary output is:

- deterministic for one result object;
- ordered by the result's canonical deterministic order;
- limited to fields needed to identify state, make the tool's normal decision,
  or request a precise follow-up;
- free of UUIDs except a timeline event's existing public subject when that
  non-hierarchy object has no canonical path, free of event IDs, command IDs,
  derived counts, and direct Git arrays outside `get_review_commits`;
- limited to the self-identifying scope fields required by the exact contracts
  below;
- stable public API covered by exact-output tests.

### JSON Mode

`format: "json"` returns the complete current typed object as
`structuredContent`, with no summary text duplicate. Apart from the workspace
rename, every full JSON field and meaning remains the current contract.

Tool discovery retains a fully inlined input schema including `format`, and a
fully inlined output schema describing the JSON-mode object. A dynamic text
default must not regress the existing no-`$ref`, no-unknown-schema guarantee.

Successful output follows the selected format. Existing structured domain and
protocol errors retain their stable codes, retryability, and details regardless
of format; errors are not successful read payloads.

## I05-F2 Exact Summary Contracts

The following line grammars are normative. Angle-bracket names describe values
and are not emitted. All dynamic string fields use the common encoding, and
`\N` represents absence only where a grammar explicitly permits it.

### `get_workspaces`

Rename the tool, handler, request type, result type, reexports, descriptions,
tests, README references, server instructions, and bundled skills from
`list_workspaces` to `get_workspaces`. Remove the old name completely.
`GetWorkspacesRequest` replaces `ListWorkspacesRequest`, and
`WorkspacesResult` replaces `WorkspaceList`.

Default line, one per workspace:

```text
W	<workspace_id>	@<as_of_sequence>	<comma-separated-project-paths-or-\N>
```

Project count is omitted because it is derivable from the paths.

### `get_workspace_cursor`

Default output is one line:

```text
W	<workspace_id>	@<as_of_sequence>
```

### `get_work_queue`

Default output begins with:

```text
W	<workspace_id>	@<as_of_sequence>
```

It then flattens the requested hierarchy in canonical numeric path order:

```text
P	<path>	<active-or-archived>	<repository>	<title>
I	<path>	<active-or-archived>	<title>
V	<revision-path>	<artifact-uri>	<artifact-digest>
S	<path>	<active-or-archived>	<adopted-revision-path>	<title>
C	<path>	<phase>	<active-or-archived>	<bound-revision-path>	<title>
T	<path>	<status>	<active-or-archived>	<queue-flags-or-\N>	<check-in-workspace-or-\N>	<comma-separated-dependencies-or-\N>	<title>
B	<task-path>	<blocked-reason>
```

Task queue flags use canonical order `current,ready,blocked,next` and include
only applicable flags. The summary omits every direct Git attribution; callers
use `get_review_commits` for Git scope. It includes every entity in the
requested scope, including completed or archived entities when the existing
request permits them, so path discovery never depends on a full JSON read.
The `B` line appears immediately after a task only when its blocked reason is
present. Project repository makes queued work actionable in a multi-project
workspace. Raw task and cycle archive state remains independent of task status
and derived cycle phase, including when an ancestor alone is archived.

### `get_review_commits`

The first line is:

```text
R	<workspace_id>	@<as_of_sequence>	<target-path>	<title>
```

Each recursive current attribution follows in deterministic order:

```text
G	<full-commit-sha>	<attributed-path>	<repository>
```

Recorded sequence, actor workspace, and entity kind are omitted because review
requires the current SHA, narrowest path, and repository; path syntax determines
kind. An empty commit scope emits only the `R` line.

### `get_timeline`

Each event is one line in ledger order:

```text
E	<sequence>	<kind>	<subject>	<actor-workspace-id>	<observed-at-ms>
```

Workspace, event ID, and command ID are omitted. Workspace is fixed by the
request, while IDs are available through JSON mode for audit diagnosis.

### `get_coordination_runs`

The first line is:

```text
R	@<as_of_sequence>
```

Runs and descendants follow in existing deterministic order:

```text
RUN	<workspace-id>	<owner-project-path>	<status>	<code>	<kind>	<title>
NOTE	<note>
PART	<project-path>	<role>	<repository>
HAND	<issuer-project-path>	<recipient-project-path>	<status>	<code>	<objective>
BLOCK	<blocked-reason>
CAND	<project-path>	<full-commit-sha>	<repository>	<report-uri>	<report-digest>
```

Records are structurally nested by order instead of carrying UUID relationships:
each `RUN` owns the following `NOTE`, `PART`, and `HAND` records until the next
`RUN`; each `HAND` owns the following `BLOCK` and `CAND` records until the next
`HAND` or `RUN`. `NOTE` appears immediately after its run only when present, and
`BLOCK` appears immediately after its handoff only when present. Participants
precede handoffs within a run, and candidates retain their existing order within
a handoff. UUIDs, ordinals, last-sequence fields, published sequence, and
repeated workspace identity are omitted. A participant repository is retained
because a cross-project coordinator must be able to locate that participant's
work without a second full JSON read. JSON mode remains available for omitted
fields.

### `preview_repository_history_import`

The first two lines are:

```text
W	<workspace-id>	@<based-on-workspace-sequence>
D	<preview-digest>
```

One line follows for each resolved plan operation in plan order:

```text
OP_ENTITY	<operation>	<entity-kind>	<path>	<archived:true-or-false>	<repository-or-\N>	<spec-revision-path-or-\N>	<task-status-or-\N>	<title>
OP_REVISION	<operation>	<revision-path>	<artifact-uri>	<artifact-digest>
OP_DEPS	<operation>	<task-path>	<comma-separated-dependency-paths-or-\N>
OP_GIT	<operation>	<full-commit-sha>	<target-path>	<repository>	<git-author-time-ms>	<git-committer-time-ms>
```

`operation` is `create`, `reuse`, or `update`. Exactly one record is emitted for
each corresponding `RepositoryHistoryImportPlanOperation` variant. The final
line contains all nonzero effect counters in this declaration order:

1. `entities_created`
2. `entities_reused`
3. `entities_updated`
4. `revisions_created`
5. `revisions_reused`
6. `dependency_sets_created`
7. `dependency_sets_reused`
8. `dependency_sets_updated`
9. `git_commits_created`
10. `git_commits_reused`

```text
FX	<name>=<count>	...
```

When every effect counter is zero, the final line is exactly `FX`.
The summary preserves the exact digest and resolved operation roster needed to
decide whether to apply. Entity titles and revision artifact metadata remain
because they are import decisions. Git author and committer times are signed
Unix milliseconds read from the corresponding Git commit headers; internal
resolved IDs remain available in JSON mode.

### `validate_commit_message`

A valid message returns:

```text
VALID	<subject>
```

An invalid message begins with:

```text
INVALID	<subject>
```

Each violation follows in validation order:

```text
ERR	<code>	<line-or-\N>	<message>
```

Parsed type, scope, breaking flag, and trailers remain available in JSON mode.

### `open_dashboard`

Default output is only:

```text
URL	<dashboard-url>
```

`format: "json"` returns the complete `DashboardInfo`. Widget hydration accepts
only the exact `URL` record or JSON-mode `dashboard_url`, then applies its
existing strict HTTP-loopback validation.

## I05-A1 Explicit Dashboard Launch

The existing `open_dashboard` remains a read-only presentation operation and
retains MCP Apps output-template metadata.

Add a separate no-argument tool:

```text
launch_dashboard() -> text
```

Its request type is an empty struct with `serde(deny_unknown_fields)`. Its
inlined schema has no properties and sets `additionalProperties: false`; any
supplied argument, including `url`, `program`, or `arguments`, is rejected as
protocol invalid parameters.

Its MCP annotations are exactly:

```text
readOnlyHint: false
destructiveHint: false
idempotentHint: false
openWorldHint: false
```

It reads the service-owned dashboard URL. A private launcher starts a dedicated
standard-library thread, and that thread alone owns the
`std::process::Command`, child, `try_wait`, kill, and blocking reap lifecycle.
The async handler communicates with it through bounded channels, so no process
wait runs on the async executor. It returns:

```text
OPENED	<dashboard-url>
```

only when the helper exits successfully within 10 seconds. A thread-start,
process-spawn, poll, channel, or nonzero-exit failure returns:

```text
code: dashboard_launch_failed
retryable: true
message: failed to open the local dashboard with the platform URL opener
details.dashboard_url: <service-owned-dashboard-url>
```

If the helper remains active for 10 seconds, the handler sends cancellation.
The launcher thread kills and blocks while reaping its owned child. The handler
waits at most one additional second for the cleanup result before returning:

```text
code: dashboard_launch_failed
retryable: true
message: local dashboard URL opener timed out
details.dashboard_url: <service-owned-dashboard-url>
details.timeout_ms: 10000
details.cleanup: reaped | background_reaper | launcher_disconnected
```

`reaped` means the launcher acknowledged kill and reap inside the one-second
cleanup window. `background_reaper` means the deadline elapsed and the launcher
thread still owns the child and continues the blocking reap after the MCP call
returns. `launcher_disconnected` means the owned launcher channel closed before
it acknowledged cleanup. A kill or reap error is retained in structured details
when available but does not change the stable timeout code, retryability, or
message. After successful thread creation, the handler returns in at most 11
seconds; it never blocks the async executor, drops a live owned child from the
handler, or starts an unowned cleanup process.

The tool is non-destructive, does not mutate coordination state, is not
idempotent because repeated calls may create repeated views, carries no widget
metadata, and accepts no arbitrary URL.

| Platform | Program | Arguments |
| --- | --- | --- |
| macOS | `/usr/bin/open` | exact dashboard URL |
| Linux | `xdg-open` | exact dashboard URL |
| Windows | `explorer` | exact dashboard URL |

An unsupported target returns:

```text
code: dashboard_launch_failed
retryable: false
message: local dashboard launch is unsupported on this operating system
details.dashboard_url: <service-owned-dashboard-url>
details.platform: <compile-time-target-os>
```

## I05-W1 Widget Contract

The widget continues to initialize through MCP Apps. It hydrates from
`open_dashboard` summary text by default and also accepts the JSON-mode object.
HTTPS, non-loopback, credential-bearing, malformed, and unrecognized text
cannot enable the button.

One click sends exactly:

```json
{
  "method": "tools/call",
  "params": {
    "name": "launch_dashboard",
    "arguments": {}
  }
}
```

While pending, later clicks send nothing. The widget reports
`Dashboard opened` only after the tool returns a valid `OPENED` record for the
same normalized dashboard URL. JSON-RPC errors, MCP `isError` results, malformed
success text, or a different URL produce
`Could not open dashboard: <message>` and re-enable the button. Structured
launcher errors surface the exact stable message specified above.

The widget contains no `ui/open-link`, `window.open`, direct anchor navigation,
HTTPS redirect fallback, or caller-supplied launch URL.

## I05-S1 Skill And Documentation Contract

Bundled skills and server instructions use `get_workspaces` exclusively. They
state that summary is the normal low-context read and request
`format: "json"` only when a required field is absent from the summary. The
coordination skill maps each decision to the smallest sufficient reader and
forbids requesting full JSON merely for convenience.

README documents:

- the common `format` contract and the fact that MCP transport remains JSON-RPC;
- all exact summary records;
- `get_workspaces` with no old-name reference;
- JSON mode as the complete typed diagnostic/audit representation;
- the distinct presentation and explicit-launch responsibilities of
  `open_dashboard` and `launch_dashboard`.

Historical immutable planning artifacts are not rewritten merely because they
name the API that existed in their reviewed revision.

## I05-T1 Executable Proof

Rust front-door tests call every read-only tool in both modes and prove:

- omitted `format` equals explicit `summary`;
- summary returns one text block and no structured content;
- `format: "json"` returns the complete current typed object and no duplicate
  summary;
- exact line grammar, field omission, sentinel, ordering, LF, and empty behavior;
- protocol invalid-parameters rejection for an unknown `format` value;
- lossless summary-field round trips for TAB, CR, LF, backslash, literal `\N`,
  literal `\E`, a present empty string, leading and trailing ASCII space,
  boundary Unicode whitespace, and another Unicode control scalar, plus
  malformed-escape rejection;
- both modes derive from equal underlying results;
- input and JSON-mode output schemas remain fully inlined;
- `list_workspaces` is absent and `get_workspaces` is present;
- tool descriptions and annotations match behavior.

Fixtures include a large completed hierarchy, multiple project repositories,
active and archived pending tasks, direct Git attributions, revisions,
dependencies, independently and ancestor-archived cycles, checked-in and blocked
tasks, empty results, multiple runs and handoffs, timeline events, valid,
invalid, and empty commit messages, and an import preview with create, reuse,
update, dependency, and Git operations.

The dependency-free Node widget test executes the exact production script and
proves summary and JSON hydration, loopback rejection, one launch call per
click, no URL launch argument, success correlation, visible failure, retry, and
complete removal of `ui/open-link`.

Rust launcher tests use a private typed double and prove exact service-owned URL
use, successful `OPENED` text, the exact retryable opener-failure message, the
exact retryable timeout message and all three cleanup classifications under
short private test deadlines, the 11-second production bound, the exact
non-retryable unsupported-target message, argument rejection, exact annotations,
and absence of widget metadata on `launch_dashboard`. No production-visible
test hook is introduced.

Repository searches prove the old tool name remains only in immutable historical
planning artifacts. README and each affected bundled skill pass their
deterministic validators. The configured Rust, Node, plugin, format, Clippy,
release-build, and no-unsafe checks remain green.

## I05-C1 Acceptance

1. Every registered read-only tool defaults to its exact deterministic
   plain-text summary and returns no successful JSON payload.
2. Every read-only tool returns its complete typed JSON object only for
   `format: "json"`.
3. Routine workspace discovery and project-scoped queue reads no longer emit
   nested historical JSON or direct commit arrays.
4. Summary mode retains every field required for its normal coordination,
   validation, preview, review, timeline, run, or dashboard decision.
5. `get_workspaces` is the only workspace-discovery tool and public Rust naming
   is internally consistent.
6. The supplied Codex widget button opens the current loopback dashboard and
   cannot report success from the HTTPS-only host link acknowledgment.
7. Callers cannot launch an arbitrary URL or command.
8. Launch failures remain visible and bounded; opener and timeout failures are
   retryable, while unsupported targets are not.
9. README, server instructions, focused skills, schemas, and tests describe the
   exact final API without compatibility guidance.
10. Existing persistence, hierarchy, eligibility, Git attribution, import,
    dashboard, Turso, loopback, Rust `1.97`, and no-unsafe behavior remains
    unchanged.

## I05-X1 Selected Design

A common explicit format parameter keeps the tool roster small and makes compact
reads the zero-friction path. Stable tagged text provides Git-like scanability
without sacrificing deterministic parsing, while JSON mode preserves complete
typed diagnostics and audit access.

The server-owned launch action is the narrowest reliable workaround for the
confirmed Codex boundary. It preserves the deliberate HTTP loopback server,
keeps arbitrary URLs out of the tool schema, and makes widget success depend on
a real launch result.
