# surgeist-agent Repository Guide

Use the installed standalone `surgeist-agent` skill for every task in this
repository. Select the task-appropriate role defined by that skill.

## Authority Split

This file is the leaf repository's committed discovery entry point. It owns the
mapping from mutable leaf facts to authoritative sources, the intended crate and
architecture boundary, and the configured local command inventory. The sources
named below own their current values.

The installed standalone `surgeist-agent` skill is the sole Surgeist workflow
authority. It owns scope control, planning, debugging and TDD, worker/reviewer
gates, external-software permission, the absolute unsafe prohibition, Git
landing and publication, and cross-repository handoffs. This file does not
redefine those workflows or grant authority to mutate, install, commit, or
publish.

Resolve an apparent conflict by domain: use this file and the sources below for
mutable repository facts; use the installed standalone skill for workflow.
Higher-priority user and system instructions still apply. Do not import another
general development workflow.

## Repository Identity And Ownership

`surgeist-agent` is an independent leaf repository. It owns its manifest,
local coordination MCP server, event ledger and rebuildable projection, local
Turso persistence, Git-attribution index, commit-message validator, loopback
dashboard, bundled plugin skills and custom agent profiles, public front door,
focused tests and docs, commits, and published `main` candidate.

Root `surgeist` owns the facade and public product composition, cross-crate
adapters, root integration tests and tools, gitlinks, and the product API
generator and artifacts. A parent workspace, Codex project, task, branch, or
worktree does not change repository ownership.

## Discover The Current Structure

Read these sources for current facts; do not substitute a cached root roster or
descriptive crate list for them.

| Fact | Authoritative source |
| --- | --- |
| Package identity, edition, MSRV, dependencies, features, and targets | `Cargo.toml` |
| Public front door | `src/lib.rs` and its reexports |
| Implemented behavior and crate boundary | `README.md` and `src/` |
| MCP and plugin registration | `.mcp.json` and `.codex-plugin/plugin.json` |
| Bundled skills, profiles, and local UI assets | `skills/`, `agent-profiles/`, and `assets/` |
| Rust and Clippy policy, settings, and check applicability | `Cargo.toml`, `clippy.toml`, and `.surgeist/checks.json` |
| Focused verification | Tracked `#[cfg(test)]` modules in `src/` |
| Additional local commands | Cargo targets in `Cargo.toml`, `src/main.rs`, and `README.md` |

`skills/` and `agent-profiles/` are MCP-facing product source under development,
not authoritative instruction for Codex development execution. Current
development uses the installed standalone skill, profiles, and processes.

When these sources disagree, report the exact paths and revisions. Do not guess,
silently update another document, or widen the task to reconcile them.

## Crate Boundary

`surgeist-agent` owns local coordination hierarchy and state transitions, MCP
transport contracts, the append-only audit ledger and current projection, local
Turso storage, deterministic work selection, Git commit attribution metadata,
stateless commit-message validation, the loopback dashboard, and its installed
plugin guidance and profiles. It does not own product-domain implementation,
root facade composition, sibling internals, Git objects or topology, semantic
authority for plans and specifications, authentication or authorization,
remote telemetry, cloud synchronization, CI, or repository hook policy.

Surgeist-to-Surgeist lowering and product adapters belong to root. Sibling
internals are not this repository's surface.

## API Artifacts

Source in this repository is authoritative. Root `surgeist` owns the only
product API generator and all generated product API audit artifacts. This leaf
carries no copies; its plugin manifests, skills, profiles, and UI assets are
owned source rather than generated root API artifacts.

## Command Inventory

These commands describe local verification capability; the standalone skill
determines their exact gate, order, feature matrix, and whether already-present
tooling can run without unauthorized acquisition. An adopted Advisory Clippy
command, when present, is read from committed lint policy rather than inferred
from this inventory.

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
```

There is no tracked task runner or CI configuration. The `serve` subcommand is a
long-running local operation, not a verification gate; it keeps the dashboard on
loopback as documented in `README.md` and enforced by source.

Discovery is complete when the owning repository, public front door, dependency
and feature facts, verification sources, plugin and API-artifact owners, and
applicable command inventory are identified from the sources above.
