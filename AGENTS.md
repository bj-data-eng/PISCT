# PISCT Repository Guide

Use `$pisct:coordination` for standalone delivery by default. Use
`$pisct:plane-coordination` only when explicitly selected, and the smallest
focused skill for technical work. This file maps current repository facts; it
does not grant mutation, installation, publication, or cross-repository authority.

## Ownership And Discovery

PISCT is a virtual Rust workspace. There is no legacy root package or alternate
plane. Repository placement does not transfer another repository's ownership.

| Fact | Authoritative source |
| --- | --- |
| Members, versions, features, MSRV, dependencies, profiles | `Cargo.toml`, member manifests, `Cargo.lock` |
| Public APIs and component boundaries | Each `crates/*/src/lib.rs` and crate README |
| Coordination authority and compiled rules | `crates/pisct-core/`, `crates/pisct-state-machine/` |
| Ledger and storage authority | `crates/pisct-ledger/`, `crates/pisct-db/` |
| Workspace registration and direct application composition | `crates/pisct-host/` |
| Native read-only presentation | `crates/pisct-dashboard/` |
| Passive Git and generated Markdown | `crates/pisct-git/`, `crates/pisct-generation/` |
| Unified CLI, process lifetime, commit grammar | `crates/pisct-cli/`, `crates/pisct-process/`, `crates/pisct-commit/` |
| Distribution and startup-hook registration | `.codex-plugin/plugin.json`, `hooks/hooks.json` |
| Engineering and plane guidance | `skills/coordination/`, `skills/plane-coordination/`, `skills/plane-protocols/` |
| Packaging, publication, installation | `checks/build-cli`, `checks/release`, `checks/install-codex` |
| Verification and shared lint policy | Crate-local tests, `checks/tests/`, `checks/plugin-validation`, `clippy.toml` |

Read current source when these facts matter. Report conflicts rather than guessing.

## Product Boundary

The host composes domain owners; it never executes agents, tests, cleanup, Git
mutations, or remote publication. Its constrained generation operation writes
only the accepted project's fixed document. The dashboard owns presentation,
not readiness or persistence. Skills perform externally authorized work;
Boolean completion is attested, not independently verified by the plane.

Core and ledger own facts and immutable documents. Derived state is rebuilt,
not separately persisted. Do not directly edit database bytes or treat generated
Markdown as planning authority. The registration database owns workspace names
and locations; each bound workspace has its own database. CLI commands are
short-lived, and dashboard reads use query-only owner projections. There is no
MCP transport, leader election, or service to start.

One snapshot supplies facts, immutable documents, guards, and allocation basis.
Domain preparation happens outside transactions; a short revision-checked write
commits atomically. The nonblocking `<database>.open.lock` covers only Turso
startup, including readers; it is released before snapshots or domain work.
Preserve that stable file. Contention is an explicit unchanged-retry outcome,
not permission to serialize whole commands or silently refresh domain guards.

## Generated Artifacts

`pisct plan generate` owns `plans/<workspace>/Pnn.md` beneath an explicitly attached
repository. It overwrites local edits; identical bytes are a no-op. Never
hand-edit the output. Generation does not commit, publish, or attest completion.

Native `bin/` executables and `release/` archives are generated and Git-ignored.
Release version comes from the plugin manifest, not a timestamp. Installation
copies a validated package; it never builds dependencies or resets a database.

## Command Inventory

Select focused evidence for the authorized change. A complete cutover may use
the surviving workspace gate; prose-only work does not require Rust retesting.
Use `$pisct:process` with already-present tooling for noninteractive commands.

```sh
cargo fmt --all --check
cargo test --offline --locked --workspace
cargo clippy --offline --locked --workspace --all-targets -- -F unsafe-code -D warnings
cargo metadata --offline --locked --filter-platform aarch64-apple-darwin --format-version 1
checks/plugin-validation
python3 -m unittest discover -s checks/tests
```

Keep dependencies locked/offline; a cached archive is not proof that its unpacked
build inputs are present. Apple Silicon is the validated dashboard/release target.

Use `pisct --help`, family help, and leaf help for current command syntax.
Workspace-scoped operations require `--workspace`; registry selection is an
absolute `--registry`, then absolute `PISCT_REGISTRY`, then the XDG-first/platform
default. Never infer a workspace from cwd or open existing user databases merely
to validate source changes. Help, version, process supervision, and commit
validation do not open coordination storage.

Publication and installation commands require explicit task authority. Invoke
ordinary plane commands, help/version, and `pisct commit validate` directly after
PATH/version preflight. Use `pisct run` for finite tests, builds, and other
subprocess-producing tools; never nest the wrapper. Validate proposed and exact
committed messages and independently inspect semantic truth and logical grouping.

`pisct dashboard` launches its validated companion into an independent session
and returns after session readiness, before rendered-window readiness is known.
Direct `pisct-dashboard` stays attached to its terminal. Both use the registry,
not a host port or `--state`. Do not supervise an intentionally independent app
as a finite helper. Retain exact handles for attached invocations, close the
window or use the documented cancellation path, and await closure. Never sweep
processes by name or kill an unknown owner. Reclaim owned Cargo storage after
authorized validation when requested.
