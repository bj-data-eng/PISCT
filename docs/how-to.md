# How-To

## Build And Package Committed Source

With the declared Rust toolchain and locked dependencies present, commit the
intended version and source first. From a clean checkout:

```sh
checks/release
```

This builds stripped Apple Silicon executables and creates a versioned archive
and checksum under Git-ignored `release/`. It performs no GitHub writes and cleans
its isolated Cargo storage. `checks/build-cli` packages the native CLI/dashboard
pair for local source validation without installing it.

## Publish The Exact Release

Complete applicable verification, commit the plugin version, and separately push
that exact source to remote `main` with authorization. Then explicitly run:

```sh
checks/release --publish
```

The script verifies remote `main`, creates or checks `v<version>`, uploads into a
draft, verifies assets, then publishes. It does not commit versions, push main,
move tags, or clobber conflicting assets. Retry interrupted publication unchanged.

## Install Codex

Use `checks/install-codex --archive <package-path>` with its adjacent checksum or
`checks/install-codex --version <exact-version>`. No implicit latest is selected.
The owned local catalog is `pisct@pisct`. A pre-stable update is a manual removal
followed by a fresh install: remove every existing PISCT plugin using its exact ID
from `codex plugin list`, then run `codex plugin marketplace remove pisct` when
that marketplace is registered. The installer stops on remaining PISCT identity
or unowned package, registration, staging, or transaction residue and provides a
manual-cleanup diagnostic. It never validates an old payload as current or
removes it automatically. Do not edit Codex's cache or any database directly.

Only retry an interrupted current-protocol transaction unchanged with the exact
same archive. Its recorded archive identity and owned artifacts bound recovery;
legacy, mismatched, unmarked, or ambiguous residue requires manual inspection and
cleanup. No unrelated plugin, configuration, or database is removed.

## Use An Isolated Workspace

Choose an absolute registry under an invocation-owned test directory and keep
`--registry PATH` on every command. `pisct --registry PATH workspace list` reads
without creating storage. With explicit creation authority, use
`pisct --registry PATH --workspace demo workspace create`; omit `--revision` only
when the registry read returned no revision, otherwise supply that exact guard.
The initialized database defaults to `workspaces/demo/state.db` beside the registry.

`pisct --registry PATH --workspace demo status` reads its project directory.
Use `plan create --help` to create an initially incomplete draft, then granular
editing commands or one atomic `plan patch` file. Missing parents/targets,
reference resolution, dependency cycles, and aggregate scopes are checked at
publication; intrinsic validity and issued-prefix restrictions apply during
editing. Publication freezes a review candidate, not accepted planning.

Launch `pisct --registry PATH dashboard` when a native view should outlive the
invoking terminal. The command returns after independent-session readiness, not
after the window renders; close the window before cleaning an isolated registry.
Use `pisct-dashboard --registry PATH` only when an attached foreground invocation
is wanted, and retain and await that exact process. Both read snapshots directly;
no host, port, election, or server lifetime exists.

## Reconcile A Repository

Read `pisct repository preview --help`, then preview the explicitly named
workspace-local repository with its absolute root and an owned output file.
Inspect the compact impact and blockers. Confirm separately with
`pisct --workspace demo repository confirm --preview preview.json`, preserving
any nondefault registry selection. Confirmation reobserves the source and checks
the file's original guards. The file grants no authority or reservation; never
edit it to conceal changed evidence.

## Generate Accepted Planning

Read project status and the selected logical repository's attachment revision.
Use `pisct plan generate --help` and supply those guards, the explicit workspace,
project, and repository name. Inspect the
written/unchanged acknowledgement and Git diff. The fixed
`plans/<workspace>/Pnn.md` overwrites local edits; commits and lifecycle
attestation remain separate authorized work. The response identifies the captured
planning revision even if another command later revises planning; rerun explicitly
when a newer export is wanted.

## Recover Without Changing A Request

Preserve original arguments, registry/workspace selection, and input files until
the outcome is known. Exit 4 means contention: rerun the original command
unchanged. The fresh invocation checks its original domain guards, so a later
exit 3 may require the exact status, assignment, or preview read. Do not silently
substitute an epoch. Exit 5 means uncertainty: reconcile through the reported
natural identity and unchanged retry, and report uncertainty if success cannot
be established. It is not permission to repeat an external push or other effect.

Role handoffs use an explicit workspace and W/R address. Read that exact role's
disposition before work; `return_only` permits only return, and `terminal` permits
neither submission nor replay. Candidate acceptance still needs separate
coordinator confirmation, and a Boolean attestation still describes externally
completed work rather than executing it.

## Remove The Plugin And CLI

Remove or disable `pisct@pisct` in Codex first so its hook cannot reinstall the CLI.
Then run `pisct self uninstall` to remove only the two managed executables and
ownership record; its tiny stable lock remains. There is no plugin uninstall
hook. Neither operation deletes planning data or source repositories.

## Verify A Source Change

In a source checkout, use its committed AGENTS.md and the applicable focused
skill. Invoke ordinary `pisct` plane commands, help/version, and commit validation
directly. Use the already-present `pisct run` for finite tests, builds, and other
subprocess-producing tools; do not nest it. Retain exact owned handles and await
cleanup; similarly named processes are not kill targets. Use locked/offline
tooling and reclaim owned build storage after validation.

After PATH/version preflight, invoke `pisct` by name; an absolute-path command is
not required. An explicitly needed diagnostic timeout may supervise an ordinary
command, but it does not change that command's recovery contract or make wrapping
the normal invocation. The [testing skill](../skills/testing/SKILL.md) owns applicable
test-only RED commits, GREEN descendants, review reproduction, and mechanical
exceptions. Include changed test targets and relevant feature configurations in
verification rather than treating a library-only lint run as their coverage.

Standalone coordination works inside the user's stated delivery envelope. Its
necessary implementation and blocker resolution need no repeated approval;
outside-envelope actions still do. Plane gates constrain plane transitions, not
separately authorized standalone review. Architectural review may use bounded
read-only evidence helpers, but its assigned reviewer owns complete coverage,
critical-source verification, and the sole verdict.
