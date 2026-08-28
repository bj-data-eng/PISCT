# Getting started

This guide proves that the checkout can build PISCT and expose its exact local
CLI and MCP operation catalog. The result is a verified development binary; the
repository does not define a standalone plugin-installation command.

## Prerequisites

- Git checkout of this repository.
- Rust 1.97 or newer, as declared by [`Cargo.toml`](../Cargo.toml).
- The dependencies in [`Cargo.lock`](../Cargo.lock) already available to Cargo,
  because every command below is locked and offline.

## Build the release binary

Run:

```sh
cargo build --release --offline --locked --bin pisct-mcp
```

Cargo should create `target/release/pisct-mcp` for the current platform.

## Inspect the contract

Run the shortest bounded proof:

```sh
cargo run --release --offline --locked --bin pisct-mcp -- --help
```

The command must exit successfully and report:

- `serve` and `print-path` as development commands;
- MCP `2026-07-28`, RMCP 3.1.2, and `server/discover`; and
- 28 operations, from `coordinator_start` through `admin_purge`.

The list comes from the compiled registry in
[`src/coordination/tool_registry.rs`](../src/coordination/tool_registry.rs), not
from a copied documentation catalog.

## Connect through the plugin host

The Codex bundle is described by
[`.codex-plugin/plugin.json`](../.codex-plugin/plugin.json). Its
[`.mcp.json`](../.mcp.json) registration starts the locked offline release
binary with the required protocol marker. Load that bundle through the host's
plugin-management interface; this repository intentionally supplies no
alternative installation command.

After the host exposes `pisct-coordination`, call the read-only
`coordinator_status` workspace concern. A fresh local plane should respond with
an unregistered workspace and zero projects. Registration happens only through
authorized coordination work.

Next, use the [how-to guides](how-to.md) for focused operations or read the
[architecture explanation](explanation.md) before coordinating a project.
