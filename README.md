# PISCT

PISCT is a local coordination plane and Codex plugin for agents delivering work
through Project, Initiative, Sequence, Cycle, and Task paths. It gives
coordinators, workers, and reviewers guarded planning, assignments, review and
verification, Git evidence, issue tracking, deterministic plan generation, and
a read-only loopback dashboard through 28 MCP operations.

The bundled `pisct` CLI provides bounded command execution, commit message
validation, and installation of its native executable. See the
[CLI setup guide](docs/getting-started.md#install-the-native-cli).

This repository contains version 0.9.0. The runtime is fresh-only, uses MCP
`2026-07-28`, and accepts only its current v12 local database family. It does not
provide cloud coordination, remote telemetry, target-repository implementation,
or a repository-defined plugin-installation command.

## First success

From a checkout with the locked dependencies already available, run:

```sh
cargo run --release --offline --locked --bin pisct-mcp -- --help
```

The command exits after identifying the protocol, the `serve` and `print-path`
development commands, and all 28 MCP operations. Continue with the
[getting-started guide](docs/getting-started.md).

## Documentation

- [Getting started](docs/getting-started.md) — build and inspect the exact local contract.
- [How-to guides](docs/how-to.md) — perform common development and host-facing tasks.
- [Reference](docs/reference.md) — consult interfaces, configuration, paths, and checks.
- [Explanation](docs/explanation.md) — understand the authority model and architecture.

## Stewardship

- [Repository](https://github.com/bj-data-eng/pisct)
- [MIT license declaration](Cargo.toml)
