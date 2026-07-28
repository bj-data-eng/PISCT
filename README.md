# Surgeist Agent Coordination Plane

`surgeist-agent` is the local coordination plane for Surgeist work. It
serves typed MCP operations over stdio, stores structured PISCT documents and
current coordination state in local Turso, binds decisions to authoritative Git
observations, and serves one loopback dashboard and MCP widget.

The public Rust front door is [`src/lib.rs`](src/lib.rs). `CoordinationService`
and `CoordinationRuntime` are the only public server and runtime types. Backend types,
including the Turso store and `gix` integration, remain private.

## Authority

Turso owns:

- structured project, initiative, sequence, cycle, and task documents;
- immutable document revisions and generated planning snapshots;
- current lifecycle, assignment, dependency, finding, verification, generation,
  publication, and purge state;
- append-only coordination and Git event ledgers; and
- rebuildable current-state projections.

Git owns repository identity and topology, accepted-tree check policy, branch,
HEAD, trees and commits, worktree status, changed paths, and publication facts.
The coordination plane records typed Git bases, spans, operations, and
attestations without replacing Git as source of truth.

Generated plans are derived from the accepted structured documents and an exact
planning snapshot. A canonical `plans/Pxx-*` project folder is a strict
bootstrap packet; runtime state is created through `admin_import`, not by
editing Turso or maintaining a separate manual workflow.

See [coordination authority](docs/coordination-authority.md), the
[MCP reference](docs/mcp-reference.md), [storage](docs/storage.md), the
[dashboard](docs/dashboard.md), and the
[MCP conformance harness](docs/conformance.md).

## Tool Contract

The exact no-alias inventory is stated once in the
[MCP reference](docs/mcp-reference.md) and checked against the compiled router.

Requests and results are typed Rust models with generated, fully inlined MCP
schemas. Read operations default to compact text and accept `"format": "json"`
for complete structured output. `tool_help` reads the exact finalized router
descriptor for any operation; the development binary exposes the same contract
through `<operation> --help`. Role prompts and submissions retain their exact
generation and context digest.

## Installed Runtime

Normal users run `surgeist-agent` only as the installed Codex plugin. Codex
starts and owns the registered MCP process; users do not run Cargo, invoke the
binary or its subcommands, select ports, set runtime environment variables, or
manage a server process. If the installed tools are unavailable, that is a
plugin startup or registration failure rather than a reason to launch a
development checkout.

Only the coordinator may install or update the plugin or ask the user to
restart Codex. A required restart is the final action after reviewed
publication; workers and reviewers report that need as a blocker.

Codex may start one plugin process for each task or agent session. Processes
using the same database path converge automatically on one local runtime. The
first healthy process becomes the leader and exclusively owns Turso and the
dashboard. Later processes authenticate to that leader over a private loopback
connection and proxy MCP bytes between their own stdio transport and the shared
service. They do not open Turso or start another dashboard.

The leader publishes an owner-only runtime record containing a random token and
generation. If the leader disappears, connected followers terminate so Codex
can restart them; the next process removes the stale generation, elects one new
leader, and reopens the same database. No user process management is required.

The `dashboard_open` tool returns the service-owned URL, scoped with explicit
workspace, project, and path selectors when a project exists. The MCP widget is
the single resource `ui://surgeist/dashboard-launcher.html` and opens that URL
through the host link capability.

The installed runtime opens a fresh-schema database named
`coordination.db` under the platform user-data directory:

| Platform | Default |
| --- | --- |
| macOS | `~/Library/Application Support/surgeist-agent/coordination.db` |
| Linux and other Unix | `${XDG_DATA_HOME:-~/.local/share}/surgeist-agent/coordination.db` |
| Windows | `%LOCALAPPDATA%\surgeist-agent\coordination.db` |

The MCP process may start from an installed plugin cache or any other
non-repository directory. Path-based calls resolve exactly one caller worktree
from the request's Codex workspace metadata, validate it with `gix`, and map its
Git common directory to the logical workspace. Missing, malformed, non-Git, or
ambiguous caller metadata is rejected before mutation. Linked worktrees share
one workspace and remain distinct assignment resources.

### Development And Testing Only

Direct startup is reserved for explicitly authorized development or testing of
`surgeist-agent` itself. It is not an installation path, user runtime, or
fallback when the installed plugin is unavailable.

`SURGEIST_COORDINATION_DB` selects an explicit development database path.
`SURGEIST_DASHBOARD_ADDR` selects a loopback development bind address and
defaults to `127.0.0.1:0`; non-loopback addresses are rejected. `print-path`
reports the resolved database without opening it. The sole startup command,
`serve`, runs stdio MCP and the dashboard together through the same elected
shared-runtime owner. There is no implicit or standalone dashboard owner.

```sh
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo run --offline --locked --bin surgeist-agent-mcp -- serve
```

## Verification

All commands use the checked-in lockfile and already-present dependencies:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
node --test tests/*.test.cjs tests/*.test.mjs
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

Surgeist-owned Rust forbids `unsafe` code.

The ordinary Rust gate includes fast MCP conformance. Comprehensive and stress
tiers, exact reproduction filters, measured costs, failure-only fixture
retention, parity boundaries, and platform-specific repository-task behavior
are documented in the [conformance guide](docs/conformance.md).
