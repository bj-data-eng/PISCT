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
| Six-tool host, wire contracts, startup | `crates/pisct-host/`, `crates/pisct-mcp/` |
| Native presentation and local runtime | `crates/pisct-dashboard/`, `crates/pisct-runtime/` |
| Passive Git and generated Markdown | `crates/pisct-git/`, `crates/pisct-generation/` |
| Unified CLI, process lifetime, commit grammar | `crates/pisct-cli/`, `crates/pisct-process/`, `crates/pisct-commit/` |
| Distribution and registration | `.codex-plugin/plugin.json`, `.mcp.json`, `hooks/hooks.json` |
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
Markdown as planning authority. Runtime owns election and authenticated local
follower transport, not project rules or remote consensus.

## Generated Artifacts

`plan.generate` owns `plans/<workspace>/Pnn.md` beneath an explicitly attached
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

Default and `json-schema` domain configurations have separate crate-level tests.
Keep dependencies locked/offline; a cached archive is not proof that its unpacked
build inputs are present. Apple Silicon is the validated dashboard/release target.

Publication and installation commands require explicit task authority. Validate
proposed and exact committed messages with `pisct commit validate`; independently
inspect semantic truth and logical grouping.

The host is long-running; the dashboard is attach-only. Retain exact owned
session handles, use their cancellation/EOF paths, and await closure. Never sweep
processes by name or kill an unknown owner. Reclaim owned Cargo storage after
authorized validation when requested.
