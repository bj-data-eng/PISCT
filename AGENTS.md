# PISCT Repository Guide

Use `$pisct:workflow` for complete coordinated delivery and the smallest focused
`$pisct:<skill>` for standalone work. This guide supplies current repository
facts; it does not grant mutation, installation, commit, publication, or
cross-repository authority.

## Authority Split

This file is the repository's committed discovery entry point. It owns the
mapping from mutable repository facts to authoritative sources, the
evidence-backed product boundary, and the configured command inventory. PISCT
owns workflow and role behavior. Higher-priority user and system instructions
still apply.

## Repository Identity And Ownership

`pisct` owns the Rust library and `pisct-mcp` binary that implement the local
PISCT coordination runtime, plus the standalone `pisct-state-machine` library
and its private procedural-macro crate. It also owns the MCP contract,
persistence, Git evidence, verification boundary, loopback dashboard, Codex
plugin, bundled skills, and role profiles. Repository placement in a parent
workspace, project, task, branch, or worktree does not transfer ownership.

## Discover The Current Structure

Read the sources below for current facts. Do not substitute cached assumptions
about language, packages, workspace members, repository relationships,
generators, deployment, or hosting.

| Fact | Authoritative source |
| --- | --- |
| Workspace/package identity, versions, Rust edition, MSRV, license declarations, dependencies, lints, and targets | Root and member `Cargo.toml` files |
| Locked Rust dependency graph | `Cargo.lock` |
| Public Rust APIs | `src/lib.rs`, `crates/pisct-state-machine/src/lib.rs`, and their reexports |
| Compile-time state-machine DSL | `crates/pisct-state-machine-macros/` (private implementation) |
| Development CLI and MCP process entry point | `src/main.rs` |
| Coordination behavior and transport contract | `src/coordination/` |
| Declarative lifecycle and verification profiles | `src/coordination/workflow.rs` |
| Persistence schema and append-only state | `src/coordination/schema.rs` and `src/coordination/store/` |
| Plugin and MCP registration | `.codex-plugin/plugin.json` and `.mcp.json` |
| Bundled skills, role profiles, and dashboard assets | `skills/`, `agent-profiles/`, and `assets/` |
| Repository checks and their lifecycle applicability | `.pisct/checks.json` and `checks/` |
| Focused and conformance verification | Tests in `src/` and `tests/` |

When sources disagree, report exact paths and revisions. Do not guess, silently
rewrite another authority, or widen the task to reconcile them.

## Product Boundary

`pisct` owns local P/I/S/C/T coordination state and transitions, guarded role
contracts, MCP transport, local persistence, Git-attribution evidence,
registered verification, deterministic plan generation, issue tracking, and
read-only dashboard presentation. `pisct-state-machine` is a standalone,
domain-neutral compiled-rule engine and is not integrated into those PISCT
behaviors. The repository does not own a target repository's product
implementation, architecture, semantic planning decisions, authentication,
remote telemetry, cloud synchronization, CI, repository hosting, or Codex
installation policy.

For work involving another repository, resolve each repository's ownership from
its current committed policy and source. Inspecting another repository never
grants write authority there.

## Generated Artifacts

Generated `plans/Pxx-*` snapshots are deterministic projections of accepted
coordination data. The coordination ledger and accepted document revisions are
authoritative; `src/coordination/renderer.rs` and the guarded
`coordinator_generate` operation own refresh behavior. Never hand-edit a
generated snapshot.

## Command Inventory

These commands describe current local verification capability. PISCT determines
their exact gate and order and whether already-present tooling can run without
unauthorized acquisition.

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin pisct-mcp
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
checks/plugin-validation
```

The `pisct-mcp serve` command is a long-running host operation, not a
verification gate; the repository does not define a complete manual start,
stop, and audit command set for it.

Discovery is complete when ownership, product boundary, public entry points,
dependency facts, generated-artifact policy, verification sources, and the
applicable command inventory are established from current source.
