# Surgeist Agent Coordination

`surgeist-agent` is a local MCP coordination server for agents. It records commands as an append-only event ledger, maintains a rebuildable current-state projection, validates authored commit messages, and serves a read-only loopback dashboard.

The ledger deliberately owns only execution coordination; commit-message validation is stateless and read-only. Plans and specifications remain the semantic authority.

## Plugin Skills

The plugin separates role prompts so a focused task does not load the complete delivery workflow:

| Skill | Scope |
| --- | --- |
| `$surgeist-agent:workflow` | End-to-end coordination, landing, publication, and root integration. |
| `$surgeist-agent:investigation` | Standalone read-only source investigation and diagnosis. |
| `$surgeist-agent:coordination` | Live MCP hierarchy, queue, task lifecycle, cycle review/closure, Git attribution, handoffs, and dashboard. |
| `$surgeist-agent:history-import` | Retrospective atomic hierarchy and Git-attribution migration. |
| `$surgeist-agent:worker` | One bounded implementation or fix assignment. |
| `$surgeist-agent:review` | One read-only planning, task, holistic, adjudication, or root review. |
| `$surgeist-agent:rust-modeling` | Focused Rust type, API, state, conversion, and error modeling. |
| `$surgeist-agent:agents-template` | Create or normalize a root or leaf repository `AGENTS.md`. |
| `$surgeist-agent:git-commits` | Compose and validate standardized Git commit messages. |
| `$surgeist-agent:clippy` | Evaluate and maintain per-crate Clippy policy and lint classifications. |
| `$surgeist-agent:sprawl-review` | Review a completed initiative's entire crate for mechanical refactor opportunities. |
| `$surgeist-agent:versioning` | Classify and apply the SemVer change that closes an initiative. |

Custom worker and reviewer profiles invoke their focused skills directly. Only
the coordinator writes to the coordination plane. The initiative sprawl parent
may partition read-only inspection across dedicated leaf reviewers and, only
when evidence must be retained, create one canonical report-only commit for the
coordinator to verify and publish unchanged.

## Work Model

Execution has one explicit hierarchy:

```text
Workspace (storage and concurrency partition)
└── Project (semantic and review scope)
    └── Initiative
        └── Sequence
            └── Cycle
                └── Task
```

Every MCP hierarchy interaction uses one canonical path:

```text
P01
P01/I01
P01/I01/S01
P01/I01/S01/C01
P01/I01/S01/C01/T01
```

The numeric suffix of each code is its ordinal. Codes use at least two digits, leading zeroes are canonical, gaps are valid, and each component must be unique within its parent. The canonical task order is the tuple:

```text
(project ordinal, initiative ordinal, sequence ordinal, cycle ordinal, task ordinal)
```

Changing an entity's path is limited to an unused path under the same parent and hierarchy kind. Its new numeric code determines its order without renumbering siblings. The server retains lifecycle identity internally; hierarchy UUIDs are never part of the MCP contract.

Specifications are immutable revisions owned by either a project or an initiative. Revision paths append a terminal version component: `P01/V01` or `P01/I01/V01`. A sequence adopts one exact revision owned by its own initiative or by its containing project, and every cycle records the revision it currently targets. `create_sequence`, `adopt_spec_revision`, and `rebase_cycle` all enforce this same ownership rule; revisions from sibling initiatives or other projects are rejected. Publishing a new revision does not recreate execution entities. `adopt_spec_revision` changes the sequence default; `rebase_cycle` updates an open cycle while retaining its cycle and tasks and invalidating any current holistic review. A closed cycle cannot be rebased.

Canonical initiative documents live under
`plans/Pnn-<project-slug>/initiatives/`. Every initiative has a telemetry
sequence entity; a separate sequence document is required only for multi-cycle
or cross-repository sequencing. Every P/I/S/C/T planning document has one
unnumbered H1 carrying its flattened owner identity and ISO 2145-numbered body
headings: one-based consecutive siblings, one component per heading depth, no
leading zero, and no terminal full stop. Planning and evidence cite exact
clause numbers; task identities remain cycle-plan headings and telemetry paths,
not separate task plan files.

## Cross-Project Coordination

Projects are autonomous. Ordinary hierarchy writes never require a root decision. A workspace is one self-contained storage and concurrency partition: every coordination-run owner and participant must be a project registered in that run's workspace. Root/intercrate coordination registers root and every participating leaf as separate projects in one shared coordination workspace. The same repository may be registered independently in different workspaces, but only once within each workspace.

Run and handoff states are explicit. Handoff blockers are orthogonal and reversible. A recipient publishes immutable candidates containing its registered repository, a full Git commit ID, and a report artifact reference. The same generic contracts can later support root-owned intercrate optimization and continuous integration without granting root authority over current crate-local work.

## Local Turso Storage

The server uses the native `turso` Rust crate with `Builder::new_local`. It has no cloud URL, token, remote replica, synchronization call, or upload path.

The default database path is:

| Platform | Path |
| --- | --- |
| macOS | `~/Library/Application Support/surgeist-agent/telemetry.db` |
| Linux and other Unix | `${XDG_DATA_HOME:-~/.local/share}/surgeist-agent/telemetry.db` |
| Windows | `%LOCALAPPDATA%\surgeist-agent\telemetry.db` |

Set `SURGEIST_TELEMETRY_DB` to select another local file.

Schema `9` is the local database contract. Fresh databases are created at `9`.
The schema-8-to-9 migration was one atomic transaction: it added terminal cycle
closure fields and the current cycle-review projection, preserved every ledger,
hierarchy, dependency, Git-attribution, run, handoff, and candidate row, left
every existing cycle open, verified replay, and changed the schema version only
at commit. Any failure rolled back the complete migration. This is migration
history; schema `9` is the only live contract.

The persistence inventory is:

- `telemetry_meta`: schema version and local store metadata.
- `coordination_events`: authoritative append-only events and idempotent command records.
- `coordination_projects`, `coordination_initiatives`, `coordination_spec_revisions`, `coordination_sequences`, `coordination_cycles`, and `coordination_tasks`: current hierarchy, revision binding, closure, status, checkout, blocker, and archive projection.
- `coordination_cycle_reviews`: the current holistic-review evidence and its validity; every earlier review remains in the event ledger.
- `coordination_task_dependencies` and `coordination_task_dependency_closure`: current same-cycle acyclic dependency edges and audited transitive closure.
- `coordination_git_commits`: current commit-to-entity attributions used to assemble review scopes.
- `coordination_runs`, `coordination_run_participants`, `coordination_handoffs`, and `coordination_candidates`: current cross-project coordination and handoff projection.
- `coordination_projection_meta`: the last event applied to the projection.

Events and projection changes commit in one Turso transaction. A repository-history import likewise commits as one event and one complete projection transaction. The projection can be rebuilt by replaying the event ledger without consulting Git.

## Concurrency

Every mutation includes `expected_workspace_sequence`. Use `get_workspace_cursor` for mechanical writes whose order was already decided against one validated projection; read `get_work_queue` again before scheduling, eligibility, dependency, recovery, or review-gate decisions. A stale command is rejected with the current sequence instead of applying a decision against outdated state. Within one workspace, reusing the same `command_id` with identical input returns the original event and its original workspace cursor; different input is rejected. The same `command_id` may be used independently in another workspace. Mutation responses contain only that immutable event and cursor, so retries remain identical after later state changes.

`check_out_next_task` reserves the first eligible pending task atomically.
Eligibility requires:

- Active project, initiative, sequence, cycle, and task.
- Pending state.
- Every declared dependency completed.
- Every declared dependency is another task in the same cycle.
- Deterministic hierarchy order.

Checkout produces status `checked_out`, records the stable coordinating
workspace domain in `checked_out_by_workspace_id`, and emits
`TaskCheckedOut` / `task_checked_out`. It has no timer, lease, expiration, or
transient worker identity and remains occupied through implementation, fixes,
task review, and coordinator acceptance. Blocking retains the checkout domain;
completion clears it. A failed assignment continues under the same checkout
after its resources and full commit SHAs are reconciled.

`check_in_task` returns checked-out or blocked work to pending only after the
coordinator proves that no active assignment or unintegrated commit remains.
It emits `TaskCheckedIn` / `task_checked_in` and clears checkout and blocker
projection fields without deleting history. No reclaim or recovery command
exists.

Every mutation may omit `actor_workspace_id`; it then defaults to the target `workspace_id`. For an authorized cross-domain write, the coordinator supplies its own source workspace ID while the command still targets the owning workspace and project. This records which crate domain changed which project without treating a transient worker as an actor. The field is provenance, not authentication; authorization remains coordinator policy.

## Task Reopening And Cycle Closure

Task completion is a derived, reversible execution state; it does not close a
cycle. An open cycle derives `complete` only when it has at least one active task
and every active task is completed. `add_task` may append a pending task to an
open complete cycle. `reopen_task` requires a non-empty reason and returns one
completed task plus every active, transitively dependent completed task to
pending atomically. Either mutation makes the cycle incomplete and invalidates
its current holistic review in the same event/projection transaction.

Reopening rejects the complete mutation when an active transitive dependent is
`checked_out` or `blocked`; the coordinator must reconcile that active work
first. Pending dependents remain pending and archived dependents remain
unchanged. Task identities, dependency edges, immutable event history, direct
Git attribution, and every earlier holistic-review event remain intact.

The lifecycle mutations and immutable events are:

```text
add_task(
  command_id, workspace_id, actor_workspace_id?,
  expected_workspace_sequence, path, title, depends_on[]
) -> TaskAdded / task_added

reopen_task(
  command_id, workspace_id, actor_workspace_id?,
  expected_workspace_sequence, task_path, reason
) -> TaskReopened / task_reopened

record_cycle_review(
  command_id, workspace_id, actor_workspace_id?,
  expected_workspace_sequence, cycle_path, verdict,
  reviewed_commit_sha, artifact_uri, artifact_digest
) -> CycleReviewRecorded / cycle_review_recorded

close_cycle(
  command_id, workspace_id, actor_workspace_id?,
  expected_workspace_sequence, cycle_path, published_commit_sha,
  publication_attestation_uri, publication_attestation_digest
) -> CycleClosed / cycle_closed
```

`record_cycle_review` accepts exactly `clean` or `not_clean` after an active open
cycle has at least one active task and all active work is complete. It records
evidence only; it does not close the cycle. A later review replaces the current
projection while the ledger retains every review event.

`close_cycle` is allowed only after the canonical coordinator has a current
valid `clean` review of the exact head, publishes that head, proves through a
fresh authoritative remote-`main` readback that publication succeeded, and
retains the publication-attestation URI and canonical SHA-256 digest. The
published commit must equal the reviewed commit, and every task row, including
archived tasks, must be completed. Closure changes no task, dependency, event,
review, or Git-attribution history.

A closed cycle is immutable for execution: it rejects task addition or
reopening, rebasing, checkout/check-in/state changes, new direct Git
attribution, another review, and another close. Audited administration remains:
`update_entity` may correct a closed cycle or task identity, archive/restore may
change its presentation, and `supersede_git_commit` may correct an existing
attribution with its immutable reason trail. An archived closed cycle presents
as `archived` and returns to `closed` when restored. Later source work belongs
in a new cycle; no command reopens or appends to a closed cycle.

## Guarded Workspace Purge

`purge_workspace` permanently removes one exact workspace's complete event ledger
and every derived projection row. Use it only for an entire workspace known to
contain no work worth retaining. Real work remains in the ledger:
`set_entity_archived`, `update_entity`, and `supersede_git_commit` archive or
correct it without erasing its history. There is no project, initiative,
sequence, cycle, task, revision, event, or Git-attribution hard-delete tool.

The active coordinator prepares a purge in this order:

1. Read the target's complete `get_work_queue` and verify that no work is worth
   retaining.
2. Call `get_workspace_cursor` for the exact target with `format: "json"` and
   use its `workspace_incarnation` and `as_of_sequence`.
3. For an installed database, obtain an explicit user instruction naming that
   exact workspace.
4. Submit `workspace_id`, `workspace_incarnation`,
   `expected_workspace_sequence`, and the byte-exact confirmation
   `purge:<workspace_id>#<workspace_incarnation>@<cursor>`.

The successful result reports only the purged identity, cursor, and bounded
ledger and projection deletion counts. It has no event, command ID, actor,
summary format, or replay contract. Prove the postcondition by calling
`get_workspace_cursor` for the exact workspace with `format: "json"`:
`unknown_workspace` means the purge committed. After an uncertain transport
result, the same incarnation and cursor permit retrying the identical request;
the same incarnation with a new cursor requires a fresh queue review and
confirmation; a different incarnation forbids retrying the old request against
the replacement workspace. A protocol failure is a server blocker.

Use only the MCP operation. Never query, edit, or delete the Turso database file
directly.

## Git Review Scopes

Coordinators attribute full 40- or 64-character Git object IDs with `record_git_commit`. Each record identifies the project's registered repository and one project, initiative, sequence, cycle, or task. Within one workspace and repository, a Git object ID may have only one current hierarchy attribution.

`supersede_git_commit` corrects an erroneous current attribution in one cursor-guarded transaction. It retires the identified repository and object ID, then optionally installs a corrected object ID and hierarchy target. Omitting the replacement voids the attribution. The event ledger retains the original command, correction, and reason; `get_review_commits` exposes only current attributions. A correction uses a new command ID, and may itself be superseded later.

`get_review_commits` derives the requested review scope from the hierarchy:

- A task returns commits attributed directly to that task.
- A cycle returns its direct commits and commits from all of its tasks.
- A sequence returns its direct commits and commits from all descendant cycles and tasks.
- An initiative returns its direct commits and commits from every descendant.
- A project returns its direct commits and commits from every descendant initiative.

Results retain the attributed entity, recording workspace, and ledger sequence for provenance and deterministic ordering. Git itself remains authoritative for commit topology and diff construction.

`get_work_queue` uses `direct_git_commits` at every hierarchy level and never duplicates descendant attributions into ancestors. `get_review_commits` uses `recursive_git_commits` for the explicitly inclusive review scope.

## Repository History Import

Manifest format `3` is the only accepted history-import contract. Every authored input object rejects unknown fields. The ordered manifest has this exact shape (fields shown in declaration order; nested arrays contain the named object):

```text
manifest: format_version, projects[project], git_commits[git_commit]
project: action, current_path, path, title, repository, archived,
         spec_revisions[revision], initiatives[initiative]
initiative: action, current_path, path, title, archived,
            spec_revisions[revision], sequences[sequence]
revision: action, revision_path, artifact_uri, artifact_digest
sequence: action, current_path, path, title, spec_revision_path, archived,
          cycles[cycle]
cycle: action, current_path, path, title, spec_revision_path, archived,
       tasks[task]
task: action, current_path, path, title, state, archived, depends_on[task_path]
git_commit: action, target_path, repository, commit_sha
```

A create operation omits `current_path`; match and update operations provide the existing `current_path` plus the desired `path`. Imported task state is only `pending` or `completed`. Git attributions support create or match and contain no authored timestamp or source metadata.

`preview_repository_history_import` validates the complete manifest without writing. It checks action preconditions, revision ownership, same-cycle task dependencies, and full 40- or 64-hex commit objects with one bounded local Git process per repository. Git supplies required `git_author_time_ms` from the commit author header and `git_committer_time_ms` from the committer header; both are signed Unix epoch milliseconds derived with checked conversion and appear on every Git plan operation. They are distinct from event `observed_at_ms`, which is the server time when apply records the import.

Preview returns `based_on_workspace_sequence`, a SHA-256 `preview_digest`, and a deterministic path-only effect plan. Apply requires the unchanged format `3` manifest, that exact cursor, and that exact digest; it repeats resolution and Git verification inside the write transaction, emits one `repository_history_imported` event containing the resolved timestamps, and applies the complete projection atomically. Ledger replay uses the persisted resolved event and never consults Git or the authored manifest.

A closed cycle is a read-only import subtree. Preview and apply permit only exact
reuse of that cycle, its tasks, dependency declarations, and current Git
attributions; any create or update in the subtree rejects the complete import.

For an uncertain apply result, reuse the workspace-scoped `command_id` only with a byte-identical request. The store checks that command before cursor or Git preparation, so an identical retry returns the original event, timestamps, digest, and cursor even if the repository was removed and the workspace cursor advanced. Reusing the command ID with any differing payload returns an idempotency conflict before Git or writes.

## MCP Tools

MCP transport remains JSON-RPC. The nine read tools accept an optional
`format: "summary" | "json"` field. Omitted `format` and explicit
`format: "summary"` return exactly one plain-text MCP content block and no
`structuredContent`. `format: "json"` returns the complete typed result as
`structuredContent` and no duplicate text content. Summary is the normal
low-context read; request JSON only when a required field is absent from the
summary.

Summary fields are tab-separated, records end with LF, and an empty collection
is an empty text block. Dynamic strings escape backslash, tab, carriage return,
and line feed as `\\`, `\t`, `\r`, and `\n`. A present empty string is `\E`;
an absent value or empty list is `\N` where shown. Leading or trailing ASCII
space is `\s`; other boundary Unicode whitespace and other Unicode controls use
`\u{HEX}` with uppercase scalar hex.

The exact summary records are:

```text
get_workspaces
W	<workspace-id>	@<as-of-sequence>	<project-paths-or-\N>

get_workspace_cursor
W	<workspace-id>	@<as-of-sequence>

get_work_queue
W	<workspace-id>	@<as-of-sequence>
P	<path>	<active-or-archived>	<repository>	<title>
I	<path>	<active-or-archived>	<title>
V	<revision-path>	<artifact-uri>	<artifact-digest>
S	<path>	<active-or-archived>	<adopted-revision-path>	<title>
C	<path>	<phase>	<review-state>	<active-or-archived>	<bound-revision-path>	<title>
T	<path>	<status>	<active-or-archived>	<queue-flags-or-\N>	<checkout-workspace-or-\N>	<dependencies-or-\N>	<title>
B	<task-path>	<blocked-reason>

get_review_commits
R	<workspace-id>	@<as-of-sequence>	<target-path>	<title>
G	<full-commit-sha>	<attributed-path>	<repository>

get_timeline
E	<sequence>	<kind>	<subject>	<actor-workspace-id>	<observed-at-ms>

get_coordination_runs
R	@<as-of-sequence>
RUN	<workspace-id>	<owner-project-path>	<status>	<code>	<kind>	<title>
NOTE	<note>
PART	<project-path>	<role>	<repository>
HAND	<issuer-project-path>	<recipient-project-path>	<status>	<code>	<objective>
BLOCK	<blocked-reason>
CAND	<project-path>	<full-commit-sha>	<repository>	<report-uri>	<report-digest>

preview_repository_history_import
W	<workspace-id>	@<based-on-workspace-sequence>
D	<preview-digest>
OP_ENTITY	<operation>	<entity-kind>	<path>	<archived>	<repository-or-\N>	<revision-path-or-\N>	<task-status-or-\N>	<title>
OP_REVISION	<operation>	<revision-path>	<artifact-uri>	<artifact-digest>
OP_DEPS	<operation>	<task-path>	<dependency-paths-or-\N>
OP_GIT	<operation>	<full-commit-sha>	<target-path>	<repository>	<git-author-time-ms>	<git-committer-time-ms>
FX	<nonzero-effect-name>=<count>	...

validate_commit_message
VALID	<subject>
INVALID	<subject>
ERR	<code>	<line-or-\N>	<message>

open_dashboard
URL	<dashboard-url>
```

The seven `C` fields are positional and exact. `review-state` is
`unreviewed`, `clean`, `not_clean`, or `invalidated`; phase independently
distinguishes `complete`, `closed`, and `archived`. Detailed lifecycle evidence
is JSON-only. In queue JSON, `holistic_review` and `closure` occur after
`phase` and are either `null` or have these exact shapes:

```text
holistic_review:
  verdict: clean | not_clean
  reviewed_commit_sha: string
  artifact_uri: string
  artifact_digest: string
  recorded_sequence: integer
  valid: boolean
  invalidated_sequence: integer | null

closure:
  published_commit_sha: string
  publication_attestation_uri: string
  publication_attestation_digest: string
  review_sequence: integer
  closed_sequence: integer
```

`open_dashboard` only presents the service-owned loopback URL and supplies the
dashboard widget. The separate `launch_dashboard` tool accepts exactly an empty
object (`{}`), carries no widget metadata, and asks the operating system to open
that same stored URL. It returns one exact text block on success:

```text
OPENED	<dashboard-url>
```

The launcher invokes `/usr/bin/open <URL>` on macOS, `xdg-open <URL>` on Linux,
or `explorer <URL>` on Windows. It never accepts a URL, program, or arguments
from the caller. The opener has 10 seconds to finish; on timeout the service
requests cancellation and allows at most one additional second for cleanup.
Its annotations are exactly `readOnlyHint=false`, `destructiveHint=false`,
`idempotentHint=false`, and `openWorldHint=false`.

Failures use code `dashboard_launch_failed` with these stable contracts:

| Condition | Retryable | Message and details |
| --- | --- | --- |
| Thread start, spawn, poll, channel, or nonzero exit | Yes | `failed to open the local dashboard with the platform URL opener`; `dashboard_url` |
| 10-second timeout | Yes | `local dashboard URL opener timed out`; `dashboard_url`, `timeout_ms: 10000`, and cleanup as `reaped`, `background_reaper`, or `launcher_disconnected` |
| Unsupported operating system | No | `local dashboard launch is unsupported on this operating system`; `dashboard_url` and `platform` |

Queue flags are emitted in `current,ready,blocked,next` order. Queue summaries
omit direct Git arrays; use `get_review_commits` for recursive review scope or
request queue JSON when direct attribution fields are required. Run records are
nested by order: `NOTE`, `PART`, and `HAND` belong to the preceding `RUN`, while
`BLOCK` and `CAND` belong to the preceding `HAND`. Import `operation` is
`create`, `reuse`, or `update`; zero effects produce exactly `FX`.

| Tool | Purpose |
| --- | --- |
| `validate_commit_message` | Validate an authored commit message without reading Git or coordination state. |
| `create_project` | Register an autonomous project and a repository unique within its workspace. |
| `create_initiative` | Create an ordered initiative under a project. |
| `publish_spec_revision` | Publish an immutable artifact revision and digest. |
| `create_sequence` | Create a sequence bound to an exact specification revision. |
| `create_cycle` | Create a cycle, optionally with ordered tasks and dependencies. |
| `add_task` | Add a pending task to an open cycle, including an open complete cycle, and invalidate its current review. |
| `update_entity` | Move an entity to an unused same-parent canonical path, retitle it, or both. |
| `set_entity_archived` | Archive or restore an entity while retaining history. |
| `adopt_spec_revision` | Change the revision a sequence adopts for future planning. |
| `rebase_cycle` | Rebind an open cycle without recreating it and invalidate its current review. |
| `reopen_task` | Return one completed task and its active completed transitive dependents to pending atomically. |
| `record_cycle_review` | Record `clean` or `not_clean` holistic-review artifact evidence for a complete open cycle. |
| `close_cycle` | Explicitly close a fully completed cycle against its current valid clean review and publication attestation. |
| `check_out_next_task` | Atomically reserve the next eligible pending task. |
| `check_in_task` | Return checked-out or blocked work to pending. |
| `set_task_state` | Complete or block a checked-out task. |
| `record_git_commit` | Attribute a full Git commit ID to any hierarchy entity. |
| `supersede_git_commit` | Retire a current Git attribution and optionally replace its SHA or hierarchy target. |
| `get_review_commits` | Aggregate commits for a task or a recursively inclusive parent scope. |
| `get_work_queue` | Read hierarchy, current work, ready work, blockers, and next work. |
| `get_workspaces` | Discover workspace IDs, cursors, and compact project metadata. |
| `get_workspace_cursor` | Read one workspace cursor without loading hierarchy data. |
| `purge_workspace` | Permanently remove one exact workspace ledger and projection with incarnation-and-cursor confirmation. |
| `preview_repository_history_import` | Validate and resolve a complete history manifest without writes. |
| `apply_repository_history_import` | Apply an exact preview atomically as one event. |
| `get_timeline` | Read workspace or subject events in ledger order. |
| `create_coordination_run` | Create an optional run whose owner and participants share one workspace. |
| `set_coordination_run_state` | Advance an explicit run state. |
| `issue_handoff` | Issue a neutral handoff between run participants. |
| `publish_candidate` | Publish an immutable commit and report candidate. |
| `set_handoff_state` | Accept, reject, integrate, or supersede a handoff. |
| `set_handoff_blocked` | Set or clear a reversible handoff blocker. |
| `get_coordination_runs` | Read runs, participants, handoffs, blockers, and candidates. |
| `open_dashboard` | Return and present the loopback dashboard URL without launching it. |
| `launch_dashboard` | Open the service-owned loopback dashboard through the bounded platform URL opener. |

An initial registration normally takes five writes:

```text
create_project
create_initiative
publish_spec_revision
create_sequence
create_cycle
```

Each ordinary coordination mutation response contains the immutable event, actor workspace, and workspace cursor. Hierarchy and revision events expose a canonical subject path; coordination runs, handoffs, and candidates retain their own opaque IDs. Checkout and check-in responses intentionally do not embed a mutable task snapshot. Expected domain failures are visible tool results with stable `code`, `message`, `retryable`, and `details` fields; protocol errors are reserved for internal failures. Only the coordinator writes coordination state. It reads a fresh scoped queue, verifies dependency eligibility, hierarchy scope, and assignment isolation, and rereads after every state-dependent decision:

```text
get_work_queue → check_out_next_task → get_work_queue → set_task_state/check_in_task → get_work_queue
```

Coordinators and read-only agents read the projection through MCP. They do not query Turso or reconstruct current state from the raw ledger.

## Build And Run

The crate requires Rust 1.97 or newer. Plugin activation starts Cargo with `--offline --locked`, so the dependencies pinned by `Cargo.lock` must already be available in the local Cargo cache. Provision Rust and the locked dependencies before activating the plugin; activation never fetches them silently.

```sh
cargo build --release --locked --bin surgeist-agent-mcp
./target/release/surgeist-agent-mcp serve
```

`serve` runs the stdio MCP server and starts the dashboard on an ephemeral loopback port. Run only the dashboard and print its URL with:

```sh
cargo run --offline --locked --bin surgeist-agent-mcp -- dashboard
```

Other commands:

```sh
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
```

Environment variables:

| Variable | Default | Purpose |
| --- | --- | --- |
| `SURGEIST_TELEMETRY_DB` | Platform data directory above | Local Turso database path. |
| `SURGEIST_DASHBOARD_ADDR` | `127.0.0.1:0` | Loopback dashboard address and port. |

Non-loopback dashboard addresses are rejected. The dashboard's read-only HTTP
surface is `/` and `/dashboard` for the page, `/dashboard-routing.js` for its
static dependency-free routing helper, `/api/snapshot` for projection data, and
`/healthz` for health checks. The page refreshes every two seconds and renders
all dynamic values through DOM `textContent`. Its dense read-only hierarchy
distinguishes `complete`, valid `clean` and `not_clean` reviews, invalidated
reviews, `closed`, and archived-closed state. Closed cycles remain inspectable
with their tasks, Git review scope, holistic-review evidence, and publication
attestation; the dashboard provides no lifecycle mutation controls.

## Verification

```sh
node --test tests/widget_bridge.test.mjs
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
```

Surgeist-owned Rust forbids `unsafe` code.
