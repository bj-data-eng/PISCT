# Getting Started

## Prerequisites

Use Apple Silicon macOS with Codex and Python 3.11 or newer installed. Installing a
local archive needs no Rust compiler. Installing an explicit GitHub version also
requires an already-configured GitHub CLI (`gh`). The installer does not acquire
tools or bypass macOS security. Releases are developer packages, not Developer ID
signed or notarized.

## Install A Package

For a locally built 0.11.0 archive with its adjacent `.sha256` file:

```sh
checks/install-codex --archive release/pisct-0.11.0-aarch64-apple-darwin.tar.gz
```

Alternatively, after that exact version is published:

```sh
checks/install-codex --version 0.11.0
```

The script validates the package, registers the PISCT-owned local marketplace,
and installs `pisct@pisct` through Codex. It does not initialize, delete, or migrate
planning data. Restart Codex or start a new task to load the source-bundled skills
and startup hook. The package has no MCP registration.

Before installing, remove any existing PISCT plugin with the exact plugin ID
reported by `codex plugin list`, then remove an existing PISCT marketplace with
`codex plugin marketplace remove pisct`. The installer recognizes PISCT identity
without validating an older payload against the incoming release. It stops on
remaining registration, package, staging, or transaction residue and names the
manual cleanup required; it never removes an old installation automatically.
Only an unchanged retry of its own current transaction with the same archive is
recovered automatically.

Explicitly trust the bundled SessionStart hook to let it install both
`~/.local/bin/pisct` and `~/.local/bin/pisct-dashboard`. Installation grants no hook
trust. On a subsequent trusted startup, `pisct --version` reports component
version `0.2.0`, independently of distribution version `0.11.0`. Follow its
notices for missing or shadowed PATH entries; no shell profile is edited.

## Prove First Success

```sh
pisct workspace list
```

Expected result: registered workspace names, database locations, and the current
registration guard. A fresh installation returns an empty directory without
creating a registry or database. No host process is needed. Use `--json` for exact
machine-readable values, and `pisct workspace create --help` for authorized
creation using the returned guard.

Once a workspace is registered, `pisct --workspace demo status` lists its projects;
replace `demo` with its actual logical name. Never infer workspace from cwd.
Follow `pisct --help`, family help, then leaf help instead of memorizing a catalog.
Mutations remain explicit and noninteractive; current guards come from reads.

## Open The Dashboard

```sh
pisct dashboard
```

This launches the validated sibling dashboard in an independent session and
returns after the child validates configuration and acknowledges session
readiness. The acknowledgement does not prove that the window rendered. Direct
`pisct-dashboard` execution through PATH remains attached to its terminal. Both
read registered workspace databases without starting a service or owning
mutations. For an isolated registry, pass the same absolute `--registry` to each
command, or set the same absolute `PISCT_REGISTRY` for those invocations. There is
no `--state` interface. Closing the window ends only its own read work.

Next: [procedures](how-to.md) and [authority boundaries](explanation.md).
