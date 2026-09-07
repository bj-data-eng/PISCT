# Reference

## Commands And Output

`pisct --help` lists families; `pisct FAMILY --help` and leaf help describe the
selected operation, required guards, and focused input formats. Coordination
families are `workspace`, `status`, `read`, `plan`, `action`, `ledger`, `repository`,
and `purge`. `dashboard` launches the companion; `run`, `commit validate`, and
`self install`/`self uninstall` retain their utility boundaries.

Workspace-scoped commands require `--workspace NAME`. Ordinary identities and
choices use arguments and flags; Markdown and genuinely structured content use
focused files, not complete internal command envelopes. Explicit `-` uses stdin;
at most one file input may consume it. Use a real file when an input must survive
for unchanged retry. Invoke ordinary coordination commands, help/version, and
commit validation directly. `pisct run` owns bounded process-group cleanup for
finite tests, builds, and other subprocess-producing tools and closes child
stdin; never nest it. Default output is concise text; `--json` retains exact typed
values and continuation data. Responses supply addresses and guards; copy-ready
commands do not reserve work or grant authority.

| Coordination exit | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Operational failure |
| 2 | Invalid invocation or input |
| 3 | Domain rejection or stale authority |
| 4 | Retryable contention |
| 5 | Uncertain outcome |

Utilities retain their own documented statuses; use `pisct run --help` and
`pisct commit validate --help`. Help, version, supervision, and commit validation
do not open coordination databases.

The [CLI README](../crates/pisct-cli/README.md) owns executable detail;
[host composition](../crates/pisct-host/README.md) owns direct application access.
`pisct-host` is library-only. No MCP command catalog or transport is maintained.

## Registry And Package Locations

CLI and dashboard select one absolute registry using:

1. `--registry PATH`;
2. absolute `PISCT_REGISTRY`;
3. absolute `XDG_DATA_HOME/pisct/registry.db`, when configured;
4. macOS `~/Library/Application Support/pisct/registry.db`, otherwise.

Other supported CLI platforms use `~/.local/share/pisct/registry.db` for the final
fallback. Invalid relative environment locations fail rather than falling back.
`--state` and `PISCT_STATE` are retired.

Default workspace databases live at `workspaces/<workspace-name>/state.db` beside
the selected registry. A registered explicit absolute database location overrides
that placement. One database is bound to one workspace; the registry contains
only names, locations, and its registration guard. Relocation changes the location
record, not files; unregistration preserves storage. Missing databases are not
recreated by reads. An absent registry lists as empty without initialization.

Turso may maintain WAL sidecars. A persistent empty `<database>.open.lock` admits
one nonblocking database startup at a time, including readers, then releases
before snapshots and normal work. It is not a service lease or a command lock;
do not delete it as routine cleanup.

The installer owns `${XDG_DATA_HOME:-~/.local/share}/pisct/marketplace`.
Codex owns its installed cache. The trusted hook copies two fixed executables,
`~/.local/bin/pisct` and `~/.local/bin/pisct-dashboard`. Ownership records and the
stable installer lock use `${XDG_STATE_HOME:-~/.local/state}/pisct`. No shell-profile
editing, automatic downloads, hook-trust grant, or plugin-uninstall event is added.
Before a fresh pre-stable install, every existing PISCT plugin and marketplace
registration must be removed manually. The installer retains automatic recovery
only for an unchanged retry of its own current transaction with the same archive
and exact owned artifacts; all legacy, mismatched, or ambiguous residue requires
manual cleanup.

Distribution version is plain SemVer in the plugin manifest; tags use
`v<version>`. Components use their member-manifest versions. The CLI-first source
targets distribution `0.11.0` and CLI/dashboard `0.2.0`. Archives contain the two
native executables, skills, registration, hooks, usage docs, and licenses—not
Cargo caches, source trees, databases, or debug symbols.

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
| Immutable documents, snapshots, short guarded commits | `pisct-db` |
| Passive repository evidence | `pisct-git` |
| Registry and direct application composition | `pisct-host` |
| Deterministic Markdown and native presentation | `pisct-generation`, `pisct-dashboard` |
| CLI, supervision, commit grammar | `pisct-cli`, `pisct-process`, `pisct-commit` |
