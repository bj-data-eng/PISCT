# Getting Started

## Prerequisites

Use Apple Silicon macOS with Codex and Python 3.11 or newer installed. Installing a
local archive needs no Rust compiler. Installing an explicit GitHub version also
requires an already-configured GitHub CLI (`gh`). The installer does not acquire
tools or bypass macOS security. Releases are developer packages, not Developer ID
signed or notarized.

## Install A Package

From this checkout, with the archive and adjacent `.sha256` file present:

```sh
checks/install-codex --archive release/pisct-0.10.0-aarch64-apple-darwin.tar.gz
```

Alternatively, once that version has actually been published:

```sh
checks/install-codex --version 0.10.0
```

The script validates the package, registers the PISCT-owned local marketplace,
and installs `pisct@pisct` through Codex. It prints the version and exact dashboard
command. It does not initialize, delete, or migrate planning data. Restart Codex
or start a new task to load the new skills and MCP registration.

## Prove First Success

In the new task, select PISCT and ask for workspace status using `inspect.status`.
Fresh state returns an empty workspace directory. The available tools are
`inspect`, `plan`, `action`, `ledger`, `repository`, and `purge`. Use their
schemas and returned requests rather than reconstructing hidden guards.

Explicitly trust the bundled SessionStart hook if you want it to install the CLI
at `~/.local/bin/pisct`. Installation alone grants no hook trust. On a subsequent
trusted startup, `pisct --version` reports CLI component version `0.1.0`,
independently of distribution version `0.10.0`. Correct a missing or shadowed
PATH entry as instructed; no shell profile is edited automatically.

## Open The Dashboard

Run the exact packaged `pisct-dashboard` command printed by the installer.
Without arguments it uses the host's default state selection. For an isolated
host, supply the same explicit `--state <absolute-path>` to both executables.
The dashboard waits when no host exists. Closing it leaves the host alive.

Next: [procedures](how-to.md) and [authority boundaries](explanation.md).
