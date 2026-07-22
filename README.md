# Surgeist Agent Coordination

`surgeist-agent` is a local MCP coordination server for agents. It records commands as an append-only event ledger, maintains a rebuildable current-state projection, and serves a read-only loopback dashboard.

The server deliberately owns only execution coordination. Plans and specifications remain the semantic authority.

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

Each entity has an immutable server-generated UUIDv7, a human code, and an explicit ordinal within its parent. The canonical task order is the tuple:

```text
(project ordinal, initiative ordinal, sequence ordinal, cycle ordinal, task ordinal)
```

Human paths such as `P01/I01/S02/C03/T04` are derived from current codes. Renaming or reordering an entity does not change its identity.

Specifications are immutable revisions owned by either a project or an initiative. A sequence adopts one exact revision owned by its own initiative or by its containing project, and every cycle records the revision it currently targets. `create_sequence`, `adopt_spec_revision`, and `rebase_cycle` all enforce this same ownership rule; revisions from sibling initiatives or other projects are rejected. Publishing a new revision does not recreate execution entities. `adopt_spec_revision` changes the sequence default; `rebase_cycle` updates an incomplete cycle while retaining its cycle and task identities. Completed cycles keep the revision they executed against.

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

Schema v3 contains:

- `coordination_events`: authoritative append-only events and idempotent command records.
- `coordination_*` projection tables: projects, current hierarchy, revisions, status, dependencies, leases, runs, handoffs, and candidates.
- `coordination_git_commits`: commit-to-entity attributions used to assemble review scopes.
- `coordination_projection_meta`: the last event applied to the projection.

Events and projection changes commit in one Turso transaction. The projection can be rebuilt by replaying the event ledger. The v3 server has no legacy migration path; an older telemetry database must be deleted.

## Concurrency

Every mutation includes `expected_workspace_sequence`, obtained from `get_work_queue.as_of_sequence`. A stale command is rejected with the current sequence instead of applying a decision against outdated state. Within one workspace, reusing the same `command_id` with identical input returns the original event and its original workspace cursor; different input is rejected. The same `command_id` may be used independently in another workspace. Mutation responses contain only that immutable event and cursor, so retries remain identical after later state changes.

`claim_next_task` selects and leases the first eligible task atomically. Eligibility requires:

- Active project, initiative, sequence, cycle, and task.
- Pending state.
- Every declared dependency completed.
- Deterministic hierarchy order.

Claims default to 15 minutes and may be set from 30 seconds through 24 hours. Lease expiry does not release ownership: an expired task remains visibly claimed with its owner and lease, never appears as ready work, and cannot be selected by `claim_next_task`. Blocking requires an active claim held by the acting agent. A blocked task retains that owner until the same agent returns it to ready; complete, release, and ready transitions clear the claim data.

`recover_task` is the only operation that replaces the owner of a claimed or blocked task. It is the explicit coordinator path for a failed or abandoned assignment: it atomically starts a fresh lease using the same default and 30-second-through-24-hour bounds as claiming, clears any blocker, and records the prior status, displaced actor, lease, and mandatory recovery reason. Recovery may occur before or after lease expiry once coordinator policy has established that the assignment failed. The request must name the exact displaced actor, and the replacement actor must differ.

`actor_id` is command attribution, not session-authenticated identity. Callers must not treat an accepted actor value as proof of authentication or authorization; coordinator policy and evidence remain outside this local ledger.

## Git Review Scopes

Agents attribute full 40- or 64-character Git object IDs with `record_git_commit`. Each record identifies the project's registered repository and one project, initiative, sequence, cycle, or task. Within one workspace and repository, a Git object ID may be attributed to only one hierarchy entity. Attribution remains append-only: distinct old and rebased object IDs are retained as separate records.

`get_review_commits` derives the requested review scope from the hierarchy:

- A task returns commits attributed directly to that task.
- A cycle returns its direct commits and commits from all of its tasks.
- A sequence returns its direct commits and commits from all descendant cycles and tasks.
- An initiative returns its direct commits and commits from every descendant.
- A project returns its direct commits and commits from every descendant initiative.

Results retain the attributed entity, actor, and ledger sequence for provenance and deterministic ordering. Git itself remains authoritative for commit topology and diff construction.

## MCP Tools

| Tool | Purpose |
| --- | --- |
| `create_project` | Register an autonomous project and a repository unique within its workspace. |
| `create_initiative` | Create an ordered initiative under a project. |
| `publish_spec_revision` | Publish an immutable artifact revision and digest. |
| `create_sequence` | Create a sequence bound to an exact specification revision. |
| `create_cycle` | Create a cycle, optionally with ordered tasks and dependencies. |
| `add_task` | Add a task to an incomplete cycle. |
| `update_entity` | Rename, retitle, or reorder an entity without changing its UUIDv7. |
| `set_entity_archived` | Archive or restore an entity while retaining history. |
| `adopt_spec_revision` | Change the revision a sequence adopts for future planning. |
| `rebase_cycle` | Rebind an incomplete cycle without recreating it. |
| `claim_next_task` | Atomically lease the next eligible task. |
| `recover_task` | Explicitly replace a failed or abandoned claimed/blocked assignment with a fresh lease. |
| `set_task_state` | Complete, block, unblock, or release a task. |
| `record_git_commit` | Attribute a full Git commit ID to any hierarchy entity. |
| `get_review_commits` | Aggregate commits for a task or a recursively inclusive parent scope. |
| `get_work_queue` | Read hierarchy, current work, ready work, blockers, and next work. |
| `get_timeline` | Read workspace or subject events in ledger order. |
| `create_coordination_run` | Create an optional run whose owner and participants share one workspace. |
| `set_coordination_run_state` | Advance an explicit run state. |
| `issue_handoff` | Issue a neutral handoff between run participants. |
| `publish_candidate` | Publish an immutable commit and report candidate. |
| `set_handoff_state` | Accept, reject, integrate, or supersede a handoff. |
| `set_handoff_blocked` | Set or clear a reversible handoff blocker. |
| `get_coordination_runs` | Read runs, participants, handoffs, blockers, and candidates. |
| `open_dashboard` | Return and present the loopback dashboard launcher. |

An initial registration normally takes five writes:

```text
create_project
create_initiative
publish_spec_revision
create_sequence
create_cycle
```

Each mutation response contains the immutable event, including its subject UUIDv7, and the event's workspace cursor. Claim and recovery responses intentionally do not embed a mutable task snapshot. Agents read a fresh queue after either mutation:

```text
get_work_queue → claim_next_task/recover_task → get_work_queue → set_task_state → get_work_queue
```

Agents read the projection through MCP. They do not query Turso or reconstruct current state from the raw ledger.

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

Non-loopback dashboard addresses are rejected. The dashboard exposes `/`, `/api/snapshot`, and `/healthz`, refreshes every two seconds, and renders all dynamic values through DOM `textContent`.

## Verification

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
```

Surgeist-owned Rust forbids `unsafe` code.
