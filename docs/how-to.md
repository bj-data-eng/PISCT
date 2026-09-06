# How-To

## Build And Package Committed Source

With the declared Rust toolchain and locked dependencies present, commit the
intended version and source first. From a clean checkout:

```sh
checks/release
```

This builds stripped Apple Silicon executables and creates a versioned archive
and checksum under Git-ignored `release/`. It performs no GitHub writes and cleans
its isolated Cargo storage. `checks/build-cli` remains the CLI-only packager.

## Publish The Exact Release

Complete applicable verification, commit the plugin version, and separately push
that exact source to remote `main` with authorization. Then explicitly run:

```sh
checks/release --publish
```

The script verifies remote `main`, creates or checks `v<version>`, uploads into a
draft, verifies assets, then publishes. It does not commit versions, push main,
move tags, or clobber conflicting assets. Retry interrupted publication unchanged.

## Install Or Update Codex

Use `checks/install-codex --archive <package-path>` with its adjacent checksum or
`checks/install-codex --version <exact-version>`. No implicit latest is selected.
The owned local catalog is `pisct@pisct`.

For the one-time legacy replacement, explicitly add `--replace pisct@personal`.
Ordinary updates remove no unrelated plugin and never delete database state.
Do not edit Codex's cache manually. An uncertain installation requires unchanged
retry/readback, not an assumed rollback.

## Use An Isolated Host

Create a private directory for an explicitly chosen test database, then run
packaged `pisct-host serve --state <absolute-path>` with an owned stdio session.
Use `pisct-dashboard --state <same-path>` to attach. MCP uses modern
`2026-07-28`; legacy `initialize` is unsupported. A shell without an MCP client
is not a complete protocol test.

## Generate Accepted Planning

Read project status and the selected logical repository's attachment revision.
Call `plan.generate` with those guards and repository name. Inspect the
written/unchanged acknowledgement and Git diff. The fixed
`plans/<workspace>/Pnn.md` overwrites local edits; commits and lifecycle
attestation remain separate authorized work.

## Remove The Plugin And CLI

Remove or disable `pisct@pisct` in Codex first so its hook cannot reinstall the CLI.
Then run `pisct self uninstall` to remove only the managed executable and receipt;
its tiny stable lock remains. There is no plugin uninstall hook. Neither operation
deletes planning data or source repositories.

## Verify A Source Change

In a source checkout, use its committed AGENTS.md and the applicable focused skill. Run
noninteractive commands through an already-present `pisct run`. Retain exact
owned handles and await cleanup; similarly named processes are not kill targets.
Use locked/offline tooling and reclaim owned build storage after validation.

After PATH/version preflight, invoke `pisct` by name; an absolute-path command is
not required. The [testing skill](../skills/testing/SKILL.md) owns applicable
test-only RED commits, GREEN descendants, review reproduction, and mechanical
exceptions. Include changed test targets and relevant feature configurations in
verification rather than treating a library-only lint run as their coverage.

Standalone coordination works inside the user's stated delivery envelope. Its
necessary implementation and blocker resolution need no repeated approval;
outside-envelope actions still do. Plane gates constrain plane transitions, not
separately authorized standalone review. Architectural review may use bounded
read-only evidence helpers, but its assigned reviewer owns complete coverage,
critical-source verification, and the sole verdict.
