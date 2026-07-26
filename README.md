# Surgeist Agent Coordination

## Purpose

`surgeist-agent` is a local MCP coordination server and Codex plugin for
Surgeist development. It records coordination commands in an append-only event
ledger, maintains a rebuildable current-state projection, validates authored
commit messages, and serves a read-only dashboard.

The ledger owns execution coordination only. Plans and specifications remain
the semantic authority, Git remains authoritative for repository history, and
commit-message validation is stateless and read-only.

## Plugin And Server Quick Start

The plugin registers the local stdio server through [`.mcp.json`](.mcp.json) and
provides focused skills so a task loads only the policy it needs:

| Skill | Use |
| --- | --- |
| `$surgeist-agent:workflow` | Coordinate complete planning-to-publication or cross-repository work. |
| `$surgeist-agent:coordination` | Read or mutate the live hierarchy, queue, lifecycle, attribution, handoffs, or dashboard. |
| `$surgeist-agent:history-import` | Preview and apply retrospective repository-history imports. |
| `$surgeist-agent:worker` | Implement one bounded assignment. |
| `$surgeist-agent:review` | Perform one read-only planning or correctness review. |
| `$surgeist-agent:investigation` | Investigate or diagnose without implementation or coordination writes. |
| `$surgeist-agent:rust-modeling` | Design or review focused Rust domain models and APIs. |
| `$surgeist-agent:agents-template` | Create or normalize a Surgeist `AGENTS.md`. |
| `$surgeist-agent:git-commits` | Compose and validate authored commit messages. |
| `$surgeist-agent:clippy` | Evaluate or maintain crate-owned Clippy policy. |
| `$surgeist-agent:sprawl-review` | Review a completed initiative for mechanical refactor opportunities. |
| `$surgeist-agent:versioning` | Apply initiative-closing Cargo-led SemVer synchronization. |

Use the focused skill directly for bounded work; use `workflow` when the request
really spans the complete delivery lifecycle. Only the coordinator writes to
the coordination plane. Workers and reviewers return evidence to that
coordinator instead of acquiring coordination identities.

Plugin activation runs Cargo with `--offline --locked`, so Rust 1.97 or newer
and the dependencies pinned by `Cargo.lock` must already be available locally.
Activation does not fetch missing software.

## Work Model

Execution uses one deterministic hierarchy:

```text
Workspace (storage and concurrency partition)
└── Project (semantic and review scope)
    └── Initiative
        └── Sequence
            └── Cycle
                └── Task
```

Canonical paths use at least two digits per component:
`P01/I01/S01/C01/T01`. A workspace is the local storage and concurrency
partition; its registered projects remain autonomous. Specifications are
immutable revisions, while checkout, blocking, completion, review, publication,
and closure are current projection state.

See the [coordination model](docs/coordination-model.md) for path ordering,
revision binding, concurrency, task lifecycle, cycle closure, cross-project
handoffs, and Git review scopes.

## Local Storage

The server uses the native `turso` crate in local mode. It configures no cloud
URL, token, remote replica, synchronization call, or upload path.

| Platform | Default database |
| --- | --- |
| macOS | `${XDG_DATA_HOME}/surgeist-agent/telemetry.db` when set; otherwise `~/Library/Application Support/surgeist-agent/telemetry.db` |
| Linux and other Unix | `${XDG_DATA_HOME}/surgeist-agent/telemetry.db` when set; otherwise `~/.local/share/surgeist-agent/telemetry.db` |
| Windows | `%LOCALAPPDATA%\surgeist-agent\telemetry.db` when set; otherwise `%XDG_DATA_HOME%\surgeist-agent\telemetry.db` |

Set `SURGEIST_TELEMETRY_DB` to choose another local file, or run `print-path`
below to resolve the active default. The dashboard is also local-only and
rejects non-loopback bindings.

See [storage and history](docs/storage-and-history.md) for schema, replay,
migration, guarded purge, and history-import behavior.

## Build And Run

Build the binary and start the stdio MCP server with its loopback dashboard:

```sh
cargo build --release --locked --bin surgeist-agent-mcp
./target/release/surgeist-agent-mcp serve
```

Run only the dashboard and print its URL:

```sh
cargo run --offline --locked --bin surgeist-agent-mcp -- dashboard
```

Inspect the database path or command help:

```sh
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
```

`SURGEIST_DASHBOARD_ADDR` defaults to `127.0.0.1:0`; only loopback addresses
are accepted. See [dashboard and launcher](docs/dashboard-and-launcher.md) for
the HTTP surface, display behavior, and bounded platform launcher.

## Verification

Run the common repository checks with already-present locked dependencies:

```sh
node --test tests/widget_bridge.test.mjs
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
```

Surgeist-owned Rust forbids `unsafe` code.

## Durable Documentation

- [Coordination model](docs/coordination-model.md): hierarchy, revisions,
  concurrency, lifecycle, handoffs, and review scope.
- [Storage and history](docs/storage-and-history.md): local Turso storage,
  ledger/projection behavior, schema migration, purge, and history import.
- [MCP reference](docs/mcp-reference.md): transport modes, tool responsibilities,
  error behavior, and protocol-authority boundaries.
- [Dashboard and launcher](docs/dashboard-and-launcher.md): loopback server,
  read-only UI, MCP presentation, and operating-system launcher.

Exact MCP request and response fields are not duplicated in these documents.
The source types and the schemas generated and exposed by the running MCP server
are authoritative.
