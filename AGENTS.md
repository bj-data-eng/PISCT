# PISCT Repository Guide

Use `$pisct:coordination` for complete standalone delivery and the smallest
focused `$pisct:<skill>` for focused work. Use `$pisct:plane-coordination` only
when the user explicitly selects delivery through the PISCT MCP plane. This guide
supplies current repository facts; it does not grant mutation, installation,
commit, publication, or cross-repository authority.

## Authority Split

This file is the repository's committed discovery entry point. It owns the
mapping from mutable repository facts to authoritative sources, the
evidence-backed product boundary, the configured command inventory, and this
repository's explicit coordination default. PISCT skills supply reusable
coordination and engineering guidance. Higher-priority user and system
instructions still apply.

Bundled `$pisct:plane-coordination` and `$pisct:plane-protocols` guidance and the
fixed role bindings target the standalone six-tool host. That source alignment
does not replace the installed server or the root application; their cutover
remains separate. Do not treat the root command inventory below as the standalone
host's tool surface or infer plane selection from the plugin's presence.

## Repository Identity And Ownership

`pisct` owns the Rust library and `pisct-mcp` binary that implement the current
local PISCT coordination runtime. The workspace also owns the standalone
`pisct-cli`, `pisct-commit`, `pisct-core`, `pisct-db`, `pisct-generation`, `pisct-git`, `pisct-host`, `pisct-ledger`, `pisct-mcp`,
`pisct-process`, `pisct-runtime`, and `pisct-state-machine` crates plus the state
machine's private procedural-macro crate. Together the repository owns the MCP contracts,
persistence kernels, Git evidence, verification boundary, local runtime,
loopback dashboard, Codex plugin, and bundled skills. Repository
placement in a parent workspace, project, task, branch, or worktree does not
transfer ownership.

## Discover The Current Structure

Read the sources below for current facts. Do not substitute cached assumptions
about language, packages, workspace members, repository relationships,
generators, deployment, or hosting.

| Fact | Authoritative source |
| --- | --- |
| Workspace/package identity, versions, Rust edition, MSRV, license declarations, dependencies, lints, and targets | Root and member `Cargo.toml` files |
| Locked Rust dependency graph | `Cargo.lock` |
| Public Rust APIs | `src/lib.rs`; `crates/pisct-core/src/lib.rs`; `crates/pisct-db/src/lib.rs`; `crates/pisct-git/src/lib.rs`; `crates/pisct-host/src/lib.rs`; `crates/pisct-ledger/src/lib.rs`; `crates/pisct-mcp/src/lib.rs`; `crates/pisct-runtime/src/lib.rs`; `crates/pisct-state-machine/src/lib.rs`; and their reexports |
| Compile-time state-machine DSL | `crates/pisct-state-machine-macros/` (private implementation) |
| Standalone crate responsibilities and exclusions | `crates/pisct-core/README.md`, `crates/pisct-db/README.md`, `crates/pisct-git/README.md`, `crates/pisct-host/README.md`, `crates/pisct-ledger/README.md`, `crates/pisct-mcp/README.md`, `crates/pisct-runtime/README.md`, and `crates/pisct-state-machine/README.md` |
| Development CLI and MCP process entry points | `src/main.rs` and `crates/pisct-host/src/main.rs` |
| Unified native CLI, installation, and packaging | `crates/pisct-cli/`, `checks/build-cli`, and `hooks/hooks.json` |
| Agent-operated process ownership and cleanup | `crates/pisct-process/README.md`, `crates/pisct-process/src/lib.rs`, and `skills/process/` |
| Standalone commit syntax validation | `crates/pisct-commit/README.md`, `crates/pisct-commit/src/lib.rs`, and `skills/git-commits/` |
| Standalone accepted-plan presentation and constrained file generation | `crates/pisct-generation/src/lib.rs`, `crates/pisct-generation/README.md`, and `crates/pisct-host/README.md` |
| Coordination behavior and transport contract | `src/coordination/` |
| Declarative lifecycle and verification profiles | `src/coordination/workflow.rs` |
| Persistence schema and append-only state | `src/coordination/schema.rs` and `src/coordination/store/` |
| Plugin and MCP registration | `.codex-plugin/plugin.json` and `.mcp.json` |
| Bundled skills and plane role launch bindings | `skills/` and `skills/plane-protocols/references/role-bindings.md` |
| Dashboard assets | `assets/` |
| Repository checks and their lifecycle applicability | `.pisct/checks.json` and `checks/` |
| Focused and conformance verification | Tests in `src/` and `tests/` |

When sources disagree, report exact paths and revisions. Do not guess, silently
rewrite another authority, or widen the task to reconcile them.

## Product Boundary

The root `pisct` package owns the current local P/I/S/C/T coordination state and
transitions, guarded role contracts, MCP transport, persistence, Git-attribution
evidence, registered verification, deterministic plan generation, issue
tracking, and read-only dashboard presentation. The standalone `pisct-core`
crate composes `pisct-state-machine`, `pisct-db`, and `pisct-git` as a separate
declarative domain authority; `pisct-ledger` owns typed tabular authority, and
`pisct-host` composes those domains with the independent `pisct-mcp` and
`pisct-runtime` kernels. None is a cutover of the root coordination
implementation. The repository does not own a target
repository's product implementation, architecture, semantic planning
decisions, authentication, remote telemetry, cloud synchronization, CI,
repository hosting, or Codex installation policy.

For work involving another repository, resolve each repository's ownership from
its current committed policy and source. Inspecting another repository never
grants write authority there.

## Generated Artifacts

Generated `plans/Pxx-*` snapshots are deterministic projections of accepted
coordination data. The coordination ledger and accepted document revisions are
authoritative; `src/coordination/renderer.rs` and the guarded
`coordinator_generate` operation own refresh behavior. Never hand-edit a
generated snapshot.

The standalone host's `plan.generate` separately owns
`plans/<workspace>/Pnn.md` in the explicitly selected attached repository.
`pisct-core` owns its accepted input, `pisct-generation` its deterministic Markdown,
and the host its constrained file write. Regeneration overwrites local edits;
never hand-edit these files. It does not refresh the legacy snapshots above,
commit Git changes, or complete a lifecycle attestation.

`checks/build-cli` owns the generated, Git-ignored native `bin/pisct` executable.
It builds with the `native-cli` profile into an isolated temporary Cargo target
and atomically replaces only that packaged binary. The plugin's trusted
`SessionStart` hook invokes its `self install --hook` command to copy it directly
to `~/.local/bin/pisct`. Source editing and packaging do not install a plugin or
change MCP startup. Skills require a supported `pisct` already resolvable from
PATH; they do not build, download, or install it during use.

## Command Inventory

These commands describe current local verification capability. The selected
workflow and focused skills determine their exact gate and order and whether
already-present tooling can run without unauthorized acquisition.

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
