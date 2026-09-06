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

## Install the native CLI

The plugin also distributes one native `pisct` executable for command cleanup
and commit validation. It is separate from the MCP host above. A source checkout
must explicitly package it for the current macOS/Linux architecture before the
plugin is distributed:

```sh
checks/build-cli
bin/pisct --version
```

The version must be `pisct 0.1.0`. Packaging uses the optimized, stripped
`native-cli` profile with locked offline dependencies, writes only `bin/pisct`
into the bundle, and removes its temporary Cargo target. Include that generated,
Git-ignored executable in the matching platform's plugin package.

Load or update the plugin through Codex's plugin-management interface and grant
explicit trust to its [hook declaration](../hooks/hooks.json). At a matching
session start, resume, or clear, the hook runs the bundled executable's
`self install --hook` command. It copies the executable directly to
`~/.local/bin/pisct` and is quiet when that installation is already healthy.
Plugin installation itself is not a hook event, so loading the plugin does not
immediately install the CLI. See the platform's
[hook trust and lifecycle documentation](https://learn.chatgpt.com/docs/hooks).

For explicit setup from a packaged checkout, run:

```sh
bin/pisct self install
pisct --version
```

Ensure `~/.local/bin` is on PATH and that `pisct` resolves to this installation.
An installation diagnostic reports a missing PATH entry or a shadowing command;
the installer never edits shell profiles or downloads dependencies. Follow that
diagnostic and restart the relevant shell/session before trying again. The
process and commit skills accept `pisct 0.1.x` and retain the resolved executable
for the workflow. A missing or incompatible executable blocks their use.

To remove it, first disable or remove the plugin so its next session hook cannot
reinstall the executable, then run `pisct self uninstall`. If PATH is unavailable,
use `~/.local/bin/pisct self uninstall`. The plugin has no uninstall hook.
