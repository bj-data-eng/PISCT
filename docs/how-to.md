# How-to guides

These procedures assume the [first-success proof](getting-started.md) already
passes. Run repository commands from the repository root.

## Inspect an MCP operation

Ask the compiled binary for one operation's current help:

```sh
cargo run --release --offline --locked --bin pisct-mcp -- coordinator_status --help
```

Replace `coordinator_status` with any exact operation from `pisct-mcp --help`.
The result should describe the operation, input shape, authority, and failure
behavior without opening the database or starting an MCP session.

## Locate the default database

Run:

```sh
cargo run --release --offline --locked --bin pisct-mcp -- print-path
```

The command prints the platform-local `pisct/coordination.db` path. Set
`PISCT_COORDINATION_DB` before host startup only when an exact override is
required. The runtime rejects an existing database that is not its exact v12
family; it does not migrate older families.

## Configure the dashboard binding

Set `PISCT_DASHBOARD_ADDR` before the host starts PISCT. The value must be a
loopback socket address. When absent, PISCT uses `127.0.0.1:0`, allowing the
operating system to choose an ephemeral port.

Use the MCP `dashboard_open` operation to obtain the actual URL. The dashboard
serves bounded current state and document/search views; it is not an alternate
write or review interface.

## Recover a closed plugin transport

A newly launched PISCT server reopens a valid v12 database, but the server cannot
write on or rebind an already-closed Codex stdio channel. Use the host's existing
MCP reload facility to establish a new connection in the same application
session. Do not add a PISCT process supervisor or expect the plugin process to
restart its own host transport.

## Choose coordinated work

These routes describe the current source bundle. Use them only when the matching
skills and, for plane work, the standalone host are actually available; source
changes do not update an installed plugin or activate the new host.

1. Use `$pisct:coordination` by default for standalone end-to-end delivery, or
   use the smallest focused `$pisct:<skill>` for bounded source work.
2. When the user explicitly selects the PISCT MCP plane, use
   `$pisct:plane-coordination`. Let it inspect ready actions and check out an
   exact guarded role offer through the MCP. Do not construct assignment state
   from generated files.
3. Launch the qualified plane attempt with only `$pisct:plane-protocols` and
   `{workspace, attempt}` in the handoff. Its
   [fixed role bindings](../skills/plane-protocols/references/role-bindings.md)
   select spawn settings and the neutral discipline the adapter loads itself.
   Outside the plane, focused skills receive ordinary caller-authorized briefs.
4. Have each plane role submit or return its own checked-out attempt. The plane
   coordinator inspects the result and current readiness before continuing.

The installed skills own the complete operating rules. The bundled copies under
[`skills/`](../skills/) are plugin product source, not a substitute for a live
MCP operation.

## Validate a focused Rust change

Use the smallest source-supported check that covers the change. Examples:

```sh
cargo fmt --check
cargo test --offline --locked --test coordination_runtime_contract
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
```

Lifecycle verification is registered in
[`.pisct/checks.json`](../.pisct/checks.json): tasks use focused evidence,
cycles cover affected unit and necessary integration boundaries, initiatives
run the complete repository gate, and project finalization handles release and
publication consistency.

## Validate the plugin bundle

Run:

```sh
checks/plugin-validation
```

This validates the plugin manifest and each bundled skill using the installed
Codex validators, along with the declared session hook and distribution paths.
A source checkout may omit the generated `bin/pisct`; this structural check does
not prove that a native package was built or installed. It does not run the Rust
or Node test suites.

## Run a command or validate a commit message

After [installing the native CLI](getting-started.md#install-the-native-cli),
use the process and commit skills for their full ownership and validation rules.
The direct command shapes are:

```sh
pisct run --timeout-seconds 900 -- cargo test --offline --locked -p package
pisct commit validate --file /absolute/message-file
```

Pass the complete program and arguments after `--`; no shell is implicit.
The process command closes child stdin and awaits process-group cleanup. Commit
validation takes a bounded regular file and does not read Git or write a commit.
For an authorized commit, validate the exact proposed message before creation
and the exact Git readback afterward. Keep semantic review separate from syntax
acceptance.

## Run the complete repository gate

Select checks proportionately from repository policy for standalone work. When
using the PISCT plane, use its initiative-level gate rather than treating every
edit as a full-gate event. Its registered required checks are defined in
[`.pisct/checks.json`](../.pisct/checks.json) and include formatting, Rust tests,
conformance, required Clippy, release build, Node tests, plugin validation, and
Git integrity.
