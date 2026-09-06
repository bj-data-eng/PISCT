# Reference

## Executable Interfaces

| Executable | Interface |
| --- | --- |
| `pisct` | `--help`, `--version`, `run`, `commit validate`, `self install`, `self uninstall` |
| `pisct-host` | `serve [--state <absolute-path>]`, `--help`, `--version` |
| `pisct-dashboard` | `[--state <absolute-path>]`, `--help`, `--version` |

In a source checkout, CLI contracts are in `crates/pisct-cli/README.md` and the
complete typed host contract is in `crates/pisct-host/README.md`.

## Six Tools

Requests use `{op, request}`; successful structured content uses `{op, value}`.

| Tool | Operations |
| --- | --- |
| `inspect` | `status`, `read`, `preview` |
| `plan` | `create_project_draft`, `start_draft`, `patch_draft`, `rebase_draft`, `abandon_draft`, `publish_draft`, `establish_lifecycle_basis`, `resolve_finding`, `confirm_candidate`, `abandon_candidate`, `set_project_archived`, `generate` |
| `action` | `checkout_role`, `submit_role`, `return_role`, `answer_attestation` |
| `ledger` | `create`, `apply_batch` |
| `repository` | `confirm` |
| `purge` | `confirm` |

Reads return exact selectors, guards, continuations, and recovery. Offers are not
reservations. Role addresses include workspace and exact W/R attempt.
No legacy command aliases exist.

## State And Package Locations

Host and dashboard share state selection: explicit absolute `--state`, absolute
`PISCT_STATE`, absolute `XDG_DATA_HOME/pisct/state.db`, then macOS
`~/Library/Application Support/pisct/state.db`. Only the host creates its private
default directory; explicit state parents must exist. The dashboard never creates
a database or enters leader election.

Runtime derives lock/discovery sidecars from that path. The port may change;
clients use current authenticated discovery. `PISCT_COORDINATION_DB` and
`PISCT_DASHBOARD_ADDR` are retired.

The installer owns `${XDG_DATA_HOME:-~/.local/share}/pisct/marketplace`.
Codex owns its installed cache. The trusted hook installs `~/.local/bin/pisct`;
CLI receipts/lock use `${XDG_STATE_HOME:-~/.local/state}/pisct`.

Distribution version is plain SemVer in the plugin manifest; tags use
`v<version>`. Components use their member-manifest versions. Release archives
contain native executables, skills, registration, hooks, usage docs, and licenses,
not Cargo caches, source trees, databases, or debug symbols.

The root `NOTICE.md` and `licenses/` are maintained together with
`$pisct:attribution` and copied into each release unchanged. The notice covers
immediate production dependencies of the shipped applications and their
PISCT-owned libraries, linking to bundled license files and upstream homepages.
Files are grouped by upstream project when their actual license and attribution
material is identical. This is not an exhaustive transitive inventory. Release
assembly does not crawl dependencies or acquire licenses. PISCT's own license and
the separately retained Lemmalog adaptation notice/license remain included.

## Component Ownership

| Concern | Owner |
| --- | --- |
| Coordination and lifecycle | `pisct-core` |
| Typed tabular ledgers | `pisct-ledger` |
| Compiled rules | `pisct-state-machine` and its private macro crate |
| Immutable documents/facts | `pisct-db` |
| Passive repository evidence | `pisct-git` |
| Protocol/local authority | `pisct-mcp`, `pisct-runtime` |
| Composition/presentation | `pisct-host`, `pisct-generation`, `pisct-dashboard` |
| Supervision/commit grammar | `pisct-cli`, `pisct-process`, `pisct-commit` |
