# PISCT Repository Guide

Use the installed transition-time development workflow selected by the active
environment for work in this repository. The bundled PISCT skills and profiles
are product source under development; this file does not claim that PISCT is
installed or authorize installation.

## Authority Split

This file is the repository's committed discovery entry point. It owns the
mapping from mutable repository facts to authoritative sources, the product
boundary, and the configured local command inventory. The installed
transition-time workflow owns execution policy for this cutover, including
scope, testing, review, safety, Git landing, and publication. Higher-priority
user and system instructions still apply.

## Repository Identity And Ownership

This repository owns PISCT: a project-agnostic local coordination plane for
Project, Initiative, Sequence, Cycle, and Task work. It owns its Cargo package,
MCP server, append-only event ledger and rebuildable projection, local Turso
persistence, deterministic work selection, Git-attribution index,
commit-message validator, loopback dashboard, plugin manifest, bundled skills,
committed agent profiles, public Rust front door, focused tests, and current
documentation.

Repository placement in a parent workspace, Codex project, task, branch, or
worktree does not transfer ownership. Work in another repository requires an
explicitly scoped assignment for that repository.

## Discover The Current Structure

Read these sources for current facts; do not substitute cached product or
workspace assumptions for them.

| Fact | Authoritative source |
| --- | --- |
| Package identity, edition, MSRV, dependencies, features, and targets | `Cargo.toml` |
| Public Rust front door | `src/lib.rs` and its reexports |
| Implemented behavior and product boundary | `README.md` and `src/` |
| MCP and plugin registration | `.mcp.json` and `.codex-plugin/plugin.json` |
| Bundled skills, profiles, and local UI assets | `skills/`, `agent-profiles/`, and `assets/` |
| Rust and Clippy policy, settings, and check applicability | `Cargo.toml`, `clippy.toml`, and `.pisct/checks.json` |
| Focused verification | Tracked tests in `src/` and `tests/` |
| Additional local commands | Cargo targets in `Cargo.toml`, `src/main.rs`, and `README.md` |

When these sources disagree, report the exact paths and revisions. Do not guess,
silently update another document, or widen the task to reconcile them.

## Product Boundary

PISCT owns local coordination hierarchy and state transitions, MCP transport
contracts, audit persistence, deterministic selection, Git evidence metadata,
stateless commit-message validation, loopback dashboard presentation, and its
distributed guidance and profiles. It does not own a target repository's
product implementation, architecture, semantic planning decisions,
authentication or authorization, remote telemetry, cloud synchronization, CI,
repository hosting, or hook policy.

PISCT derives target-repository facts from that repository's committed policy,
manifests, source, and configured checks. It does not assume a particular
language, package layout, workspace topology, dependency graph, integration
model, generator, or hosting arrangement.

## API Artifacts

Source in this repository is authoritative. This repository carries no
generated product API audit artifact; its plugin manifest, skills, profiles,
documentation, and UI assets are owned source.

## Command Inventory

These commands describe local verification capability. The installed
transition-time workflow determines their exact gate and order and whether
already-present tooling can run without unauthorized acquisition.

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin pisct-mcp
cargo run --offline --locked --bin pisct-mcp -- --help
cargo run --offline --locked --bin pisct-mcp -- print-path
```

There is no tracked task runner or CI configuration. The `serve` subcommand is a
long-running local operation, not a verification gate; it keeps the dashboard on
loopback as documented in `README.md` and enforced by source.

Discovery is complete when the owning repository, product boundary, public
front door, dependency and feature facts, verification sources, plugin sources,
and applicable command inventory are identified from the sources above.
