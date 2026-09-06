# Reference

## Package

| Field | Value | Source |
| --- | --- | --- |
| Package and library | `pisct` | [`Cargo.toml`](../Cargo.toml) |
| Binary | `pisct-mcp` | [`Cargo.toml`](../Cargo.toml) |
| Version | 0.9.0 | [`Cargo.toml`](../Cargo.toml) |
| Rust edition | 2024 | [`Cargo.toml`](../Cargo.toml) |
| Minimum Rust version | 1.97 | [`Cargo.toml`](../Cargo.toml) |
| License declaration | MIT | [`Cargo.toml`](../Cargo.toml) |
| MCP protocol | `2026-07-28` | [`src/coordination/request_workspace.rs`](../src/coordination/request_workspace.rs) |
| RMCP dependency | 3.1.2 | [`Cargo.toml`](../Cargo.toml) |
| Database family | `pisct:coordination:v12` | [`src/coordination/schema.rs`](../src/coordination/schema.rs) |

The public Rust front door is [`src/lib.rs`](../src/lib.rs). It exposes runtime
configuration and ownership, read-only compiled operation discovery, the
default database-path resolver, and issue types. The development CLI is
[`src/main.rs`](../src/main.rs).

## CLI

The [`pisct-cli`](../crates/pisct-cli/) package owns the native `pisct` executable
(version `0.1.0`):

```text
pisct --help
pisct --version
pisct run [--timeout-seconds N] [--grace-seconds N] -- PROGRAM [ARG ...]
pisct commit validate --file PATH
pisct self install [--hook]
pisct self uninstall
```

[`pisct-process`](../crates/pisct-process/README.md) owns command supervision;
[`pisct-commit`](../crates/pisct-commit/README.md) owns syntax validation. Neither
ships a separate executable. `checks/build-cli` packages the optimized native
executable at `bin/pisct`. Installation copies it directly to `~/.local/bin/pisct`,
without symlinks, version directories, shell-profile edits, or network access.
Ownership is recorded in `${XDG_STATE_HOME:-$HOME/.local/state}/pisct/ownership.json`.
The installer preserves unrecognized or replaced executables and malformed
receipts instead of adopting or overwriting them. Uninstall removes only the
receipt-owned executable and receipt; the stable `pisct/install.lock` remains.
The default-discovered [`hooks/hooks.json`](../hooks/hooks.json) declares only a
trusted `SessionStart` command with a ten-second timeout. See
[CLI setup and removal](getting-started.md#install-the-native-cli).

The existing root MCP development CLI remains:

```text
pisct-mcp --help
pisct-mcp serve
pisct-mcp print-path
pisct-mcp <operation> --help
```

`serve` owns the stdio MCP session and loopback dashboard until the host closes
the session or the process fails. An MCP operation name by itself is rejected as
a CLI command; append `--help` to inspect it.

## Runtime configuration

| Environment variable | Effect | Default |
| --- | --- | --- |
| `PISCT_COORDINATION_DB` | Exact local database path override | Platform-local `pisct/coordination.db` |
| `PISCT_DASHBOARD_ADDR` | Loopback dashboard socket address | `127.0.0.1:0` |

The plugin registration also sets `CODEX_MCP_PROTOCOL_VERSION=2026-07-28`; that
is host compatibility configuration, not a PISCT data-path option.

## Canonical paths

Entity paths follow strict order and one-indexed canonical numeric codes:

```text
P01
P01/I01
P01/I01/S01
P01/I01/S01/C01
P01/I01/S01/C01/T01
```

Document revision paths append `Vxx` only where a document operation accepts a
revision. Action selection, prompts, verification, and submission use entity
paths, never revision paths.

## MCP operations

The compiled registry contains exactly 28 operations. Use `tool_help` or
`pisct-mcp <operation> --help` for the authoritative live schema.

| Group | Operations |
| --- | --- |
| Coordinator | `coordinator_start`, `coordinator_next`, `coordinator_prompt`, `coordinator_create`, `coordinator_reopen`, `coordinator_edit`, `coordinator_publish`, `coordinator_verify`, `coordinator_submit`, `coordinator_status`, `coordinator_generate` |
| Roles | `worker_prompt`, `worker_verify`, `reviewer_prompt`, `reviewer_verify` |
| Documents | `document_read`, `document_search` |
| Issues | `issue_create`, `issue_search`, `issue_read`, `issue_update` |
| Evidence and utilities | `git_evidence`, `commit_validate`, `dashboard_open`, `tool_help` |
| Administration | `admin_correct`, `admin_import`, `admin_purge` |

Stateful calls require one trusted Codex workspace and exact returned guards.
The server accepts no caller-provided shell command.

## Workflow stages and gates

The active lifecycle is declaration-driven in
[`src/coordination/workflow.rs`](../src/coordination/workflow.rs). Its stages are
planning draft, planning review, implementation, task review, holistic cycle
review, cycle publication, cycle cleanup, initiative review, sprawl review,
project finalization, project review, generated planning snapshot, authorized
publication, and complete.

Verification profiles are `task_focused`, `cycle_unit`, `initiative_full`, and
`project_finalization`. Concrete commands, roles, dispositions, timeouts, and
output limits are registered in
[`.pisct/checks.json`](../.pisct/checks.json).

The standalone core's six plane roles are implementation, planning review, task
review, holistic review, architectural review, and adjudication. Their neutral
focused skills own source discipline and accept ordinary briefs outside the
plane. [`plane-protocols`](../skills/plane-protocols/SKILL.md) is the sole plane
role adapter and owns the
[fixed role bindings](../skills/plane-protocols/references/role-bindings.md);
[`plane-coordination`](../skills/plane-coordination/SKILL.md) owns coordinator
lifecycle work. Plane roles launch as fresh default agents with only the adapter
and exact `{workspace, attempt}` in the handoff; the adapter loads its matching
focused skill itself. Custom Codex profiles are not required. Standalone repository work defaults to
[`coordination`](../skills/coordination/SKILL.md).

The standalone host also exposes `plan.generate` for one accepted project. It
resolves an explicitly named workspace repository and refreshes
`plans/<workspace>/Pnn.md`; local edits there are overwritten. The pure formatter
is [`pisct-generation`](../crates/pisct-generation/), and the
[standalone host contract](../crates/pisct-host/README.md#accepted-project-generation)
owns request guards and write behavior. This is separate from the root's 28
operations and legacy snapshot format.

## Dashboard

The runtime binds only a loopback address. `dashboard_open` returns its canonical
URL. The HTTP surface provides the dashboard assets, health, current snapshot,
bounded document reads, search, and status. It does not expose lifecycle or
review mutations.

## Repository structure

| Path | Responsibility |
| --- | --- |
| `src/coordination/` | Domain, lifecycle, MCP, persistence, Git, verification, process, and dashboard implementation |
| `tests/` | Runtime, transport, dashboard, and conformance tests |
| `checks/` | Repository-owned validation entry points |
| `crates/pisct-cli/` | Unified native command routing and receipt-based installation |
| `bin/pisct` | Generated native CLI included in matching-platform plugin packages |
| `hooks/hooks.json` | Default-discovered session hook for CLI installation |
| `skills/` | Namespaced Codex skill source distributed by the plugin |
| `assets/` | Dashboard and plugin presentation assets |
| `plans/` | Planning source and generated coordination snapshots |
