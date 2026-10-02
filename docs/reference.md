# Reference

This page collects command and compatibility contracts. For a complete first
write, use [Getting started](getting-started.md); for individual tasks, use
[How-to](how-to.md).

## CLI families

`pisct --help` is the authoritative command index. It exposes these families:

| Family | Purpose |
| --- | --- |
| `workspace` | Explicitly named workspace administration |
| `ledger` | `create`, `status`, `apply-batch`, `definition`, `table`, `row`, `update`, and `purge` |
| `dashboard` | Launch the native read-only dashboard; `--foreground` keeps it attached |
| `host status` | Report thermal, memory, and disk pressure with recommended actions; optional `--json` |
| `markdown validate` | Validate a bounded UTF-8 Markdown file; `--file PATH`, optional `--json` |
| `loc` | Count source; `diff` compares trees and `commit` inspects one commit |
| `run` | Supervise finite external commands and their cleanup |
| `commit` | Validate commit-message grammar |
| `self` | Install, remove, or explicitly update PISCT |

Use family and leaf help for exact arguments. Ordinary PISCT commands run directly. Use `pisct run` for finite subprocess-producing
work, including LOC analysis that can probe Cargo and Rust tooling. LOC help runs
directly.

## Ledger definitions and addresses

A schema is an ordered JSON array of columns with `key`, `label`, `column_type`,
and `required`. Supported type kinds are `text`, `integer`, `boolean`,
`reference`, and `choice`; a choice declares its `options` array. Keys and choice
options must be unique. Column order controls presentation. Rows are arrays of
key-sorted cells with a typed `value`; required fields and declared types are
validated on writes. References are text values, not automatic record lookups.
Text permits LF line breaks and rejects other control characters. Wrong types,
invalid choices, and invalid text content have distinct diagnostics.

Ledger addresses use `Lnn`; row addresses use `Lnn/Rnn`, and an exact row
revision uses `Lnn/Rnn/Vnn`, for example `L01/R01/V02`. New output uses `R`.
Existing `D` row addresses remain accepted as input, including old embedded
references; stored text and historical records are not rewritten.

`ledger definition L01` reads the current schema; `L01/V01` reads an exact
schema revision. `ledger row L01/R01` reads the current row; adding `/V01`
selects an immutable revision. Ledger mutations require the workspace revision
guard. A field update also names the exact row revision. `apply-batch` submits
schema and row changes atomically; `update` preserves unmentioned cells and
submits one atomic row replacement. Duplicate or conflicting field edits are
rejected, and required cells cannot be unset.

Ledger purge removes semantic table or row history under a workspace guard.
Immutable orphan bytes remain, so purge is not secure erasure. Codes can be reused.

## Ledger reads and pagination

Ordinary ledger output is concise text for reading. Use the global `--json`
option for structured machine responses, for example
`pisct --workspace demo --json ledger table L01`. Structured results use
`row`, `rows`, and `row_revisions` names. Table text limits cell values to
single-line previews of at most 120 Unicode characters, including an ellipsis
when truncated. Exact row reads and JSON provide complete values, including
line breaks. JSON is not a bounded preview of large cell contents.

Table filters use exact equality under the declared type. Repeated filters for
one column are alternatives; filters on different columns must all match.
Missing optional cells do not match. Integers are signed 64-bit values; booleans
use `true` or `false`. `--columns KEY,...` selects metadata in the requested
order; returned typed cells remain in key order. Omitting it selects all columns.
Filtering precedes pagination, and `--limit` bounds matching rows. Progress counts
cover the whole ledger rather than the filtered subset.

For paginated directory or table reads, text output prints a ready-to-run `Next:`
command using `--after REVISION:POSITION`.
The token contains the workspace revision and last row number (or ledger number
for a directory). It does not select historical data. Repeat the printed filters
and columns unchanged; a changed workspace requires a fresh read. Commands retain
an explicit registry argument; otherwise they use the current environment/default.
JSON returns the same command in `value.next_command`, preserving `--json` and
selection arguments; `null` means there are no more results. The former `value.next`
cursor object is omitted. Previously saved cursor files remain accepted by
`--continuation`, which cannot be combined with `--after`. Explicit filters or
columns must agree with a saved cursor.

Ledger command exits are `0` success, `1` operational failure, `2` invalid input,
`3` domain rejection or stale guard, `4` retryable contention, and `5` uncertain
outcome. Retry contention or uncertainty with the original arguments and
unchanged input files. A stale guard requires a fresh read and reconsideration.

The [CLI adapter](../crates/pisct-cli/src/ledger_cli/ledger.rs) owns command
arguments; the [ledger crate](../crates/pisct-ledger/src/lib.rs) owns typed records.

## Storage and selection

Registry selection uses absolute `--registry PATH`, then absolute
`PISCT_REGISTRY`, then the XDG-first/platform data directory at
`pisct/ledger/registry.db`. The registry maps names to workspace databases.
Workspace selection requires `--workspace NAME`, never the current directory.
Default workspace paths are `workspaces/<name>/state.db` beside the registry.

`workspace list` reports the registry revision. Workspace creation and
registration may omit their guard only when the registry is absent; other
registry mutations require its exact revision. `ledger status` reports the
selected workspace's separate ledger guard. Grouping or other registration
changes do not advance that ledger guard.

Ordinary reads never initialize missing storage. New workspaces receive fresh
storage under the current v2 contract. Version-1 plane registries and workspace
databases are rejected without migration. Relocation changes only the registry
pointer, not files; unregistering preserves the database.

The database startup guard uses a stable `<database>.open.lock` file and covers
Turso startup only. Acquisition is nonblocking, with asynchronous retries every
20 ms for up to one second on contention. Exhaustion reports the contention
error; other errors return immediately. It does not retry commands or serialize
normal ledger activity.

## Project membership

Each workspace registration may have one project name. Project names use the
same constraints as workspace names: 1–64 ASCII lowercase letters, digits,
hyphens, or underscores, beginning and ending with a letter or digit.
Projects are derived groups, with no independent record
or database. Workspace names remain globally unique within the registry.

`workspace set-project --project NAME --revision N` assigns membership;
`workspace set-project --clear --revision N` removes it. Both require the selected
workspace and exact registry revision, including unchanged assignments. List and
show JSON omit `project` when absent; text adds membership for grouped entries.

Existing v2 registrations without membership read as ungrouped without a rewrite.
Older executables reject registrations containing the new project field. Grouping
does not migrate workspace databases or change their revision guards. Retired
storage formats remain rejected.

## Markdown validation

`pisct markdown validate --file PATH [--json]` reads one regular UTF-8 file up to
4 MiB, before any registry or workspace resolution. It accepts LF line breaks
and rejects other control characters, requires explicit closing fences, and
checks full and collapsed reference links against definitions. Ordinary shortcut
forms such as `[text]` are not required to resolve. It enforces no heading,
spacing, or line-length style and never checks remote link destinations.

JSON reports contain `valid` and `diagnostics`; each diagnostic has `code`,
`message`, `line`, and `column`. Locations use one-based Unicode-character
columns; file-wide locations are null. Valid text output is `valid`; rejected
text diagnostics go to stderr, while JSON validation reports go to stdout.

| Exit | Meaning |
| --- | --- |
| `0` | Valid Markdown |
| `1` | File or output failure |
| `2` | Invalid invocation |
| `3` | Rejected content or incomplete validation |

The checks do not prove engineering completeness or that a complete encoded
ledger row fits its separate storage budget. The command does not rewrite files,
initialize storage, or add Markdown-specific ledger types.

## Dashboard presentation

The dashboard is read-only. Its normal command self-launches an independent
session; `--foreground` stays attached and rejects `--json`. Session readiness
does not establish that the window rendered. Refresh and polling reconcile
project membership and ledger navigation while retaining the selected view.

Only immutable Text cells on exact row-revision pages are rendered as Markdown;
typed identity comes from the historical record. Each field offers Rendered,
Source, and Copy source. Scalar cells, table previews, and the row-details pane
retain their ordinary display. Rendering supports headings, emphasis, lists,
blockquotes, code, tables, and read-only task lists. Explicitly clicked HTTP(S)
links may open in a browser; other schemes are intercepted. Images are not
loaded, raw HTML is displayed as text, and Source preserves the original syntax.

## Source counting

```sh
pisct loc [PATH] [OPTIONS]
pisct loc diff [FROM [TO]] [--path PATH] [--staged] [OPTIONS]
pisct loc commit REV [--path PATH] [OPTIONS]
```

Paths default to the current directory. Run analysis through `pisct run` for
bounded lifetime and cleanup of tooling probes. The command dispatches before
registry/workspace resolution and creates no ledger storage.

| Option | Meaning |
| --- | --- |
| `--group` | `crate`, `module`, `file`, or `total`; `commit` additionally for revision diffs |
| `--lang` | Comma-separated `rust`, `python`, `typescript`, `generic`, or `all`; default all |
| `--crate` | Repeatable Cargo-member selection |
| `--include`, `--exclude` | Repeatable globs relative to the analysis root |
| `--types` | Display `code`, `tests`, `examples`, `docs`, `comments`, `blanks`, and/or `total`; default all |
| `--sort FIELD[:asc\|desc]` | Sort by label or a statistic; omitted direction is ascending |
| `--top N` | Limit displayed result rows across all language tables |
| `--filter` | Repeatable numeric comparisons combined with AND |
| `--json` | Complete typed statistics and report metadata; valid before or after the command |

Default grouping is per crate when Cargo membership is available, otherwise a
total summary. Counts discover eligible source throughout the requested tree,
including tooling outside conventional Cargo target directories. Files beneath
a member belong to that crate; nested members own their files. Files outside
members appear as **Unassigned** in crate grouping. Counts, diffs, and commit
reports have separate Rust, Python, TypeScript, and Generic tables, omitting
languages with no matching files. Row labels identify crates, modules, or files;
the table identifies the language. Module groups outside crates use relative
directory names such as `checks::release_lib`, without a repository prefix.
A workspace-root request also includes members outside the root. `--crate`
restricts discovery and counts to the selected members; member-directory requests
remain scoped to that directory.

Default sorting is `label:asc`; per-commit reports retain history
order unless explicitly sorted. Filters support `>`, `>=`, `==`, `!=`, `<`, and
`<=`, for example `--filter 'code>=100'`. Numeric diff filtering and sorting use
signed net changes. Type selection changes displayed columns, not collection;
filters and limits preserve each language's underlying totals and the report
totals. `--top` selects rows across the whole report after filtering and sorting;
ties use label and language order (Rust, Python, TypeScript, Generic). History
without explicit sorting keeps commit order, with language order breaking ties.
Languages with matching files retain their totals even if all their rows are
filtered or limited out. JSON schema version 2 places rows in `tables`, each
with a `language` identifier and typed statistics; report-wide totals and
metadata remain at the top level. The previous flat `items` field is replaced
by each table's `items`. `languages` records the requested backend selection;
`tables` contains only languages with analyzed files. A rename between language
backends transfers the complete source from the old table to the new table,
even if its bytes are unchanged. Each table counts that file once; the combined
report counts the rename once.

Tracked files remain eligible even if an ignore rule matches them. Untracked
files honor Git ignores; Git administrative storage is never traversed. Plain
directories exclude hidden directories and `target`. Unmatched explicit patterns
are reported. Traversal and read failures are errors rather than silent omissions.

Cargo metadata runs offline, locked, and without dependency resolution. Build
scripts, compilation, and procedural macros are disabled, and probes cannot
implicitly install toolchains. Missing or rejected Cargo analysis warns and
falls back to syntax classification. If membership discovery fails too, the
fallback covers only the requested directory, and `--crate` is rejected. Plain
directories do not receive a Cargo warning. Inspected sources, index, manifests,
and lockfiles remain unchanged; historical analysis uses owned temporary exports.

Git reads use `gix`, without an external Git fallback. Default diff is HEAD to
the working tree; `--staged` is HEAD to the index. One revision compares it with
HEAD. `A..B` compares endpoints; `A...B` compares the merge base with B. A commit
compares with its first parent, or the empty tree for a root commit. Per-commit
grouping measures accumulated first-parent churn in date/topological history
order; its total is accumulated churn rather than the endpoint difference.
Staged mode cannot be combined with revisions and rejects an unmerged index.
Unsupported revisions and unavailable objects are errors.

Text presents concise counts or added/removed/net statistics. JSON includes
complete statistics and metadata, and both formats include classification
warnings. Exits are `0` success (including warned fallback), `2` invalid
invocation, and `1` operational/output failure.

## Process supervision

`pisct run --timeout-seconds N -- PROGRAM ARGS` runs a finite command on macOS or
Linux, inheriting the working directory, environment, stdout, and stderr. Stdin
is closed and no shell is implicit. Timeout defaults to 900 seconds, with range
1–86400; `--grace-seconds` defaults to 2, with range 0–30.

Cleanup covers normal completion, timeout, INT/TERM/HUP, and caller disappearance.
The wrapper retains its process group through TERM, grace, and KILL, reaps the
direct child, and checks group disappearance. It cannot contain descendants
that deliberately escape the group, SIGKILL of the wrapper, or kernel-stuck work.

Exits preserve the child status except for timeout `124`, wrapper or cleanup
failure `125`, invalid invocation `2`, or interruption `128 + signal`. A child
may itself return those numbers; stderr diagnostics distinguish wrapper failures.
The [process crate](../crates/pisct-process/README.md) owns the detailed contract.

## Components

The [Cargo workspace](../Cargo.toml) has eight distributable components:
`pisct-cli`, `pisct-commit`, `pisct-dashboard`, `pisct-db`, `pisct-host`,
`pisct-ledger`, `pisct-loc`, and `pisct-process`. The dashboard is a presentation library
linked into the sole executable. Packages also contain plugin metadata, skills,
documentation, the project license, NOTICE, and third-party license material.
Release metadata records component versions as optional build information;
installation and updates do not use them as acceptance criteria. Current
distributions contain no startup hooks; validation still recognizes a hook file in historical
packages for upgrades.

## Package contract

[The Rust package validator](../crates/pisct-cli/src/update/package.rs) owns the
contract shared by fresh installation, updates, and release tooling. Release
scripts invoke the validator in the executable built from the exact release
source. Incoming packages require the exact PISCT identity, version, Apple
Silicon target, checksums, safe regular archive members,
and required documentation and license files. Fresh installation requires manual
removal of existing PISCT identities. `pisct self update` replaces a recognized
managed installation and rejects ambiguous or modified state.
Regular, single-link `.DS_Store` files created by Finder are tolerated in managed
installation directories and may be discarded during replacement or cleanup.
Release archives and package validation still reject these extra files; links,
unexpected directories, other untracked files, and modified payloads remain conflicts.

The executable inventory is exactly `bin/pisct`. Historical two-executable
archives are rejected by the current validator and require their corresponding
historical installer.

`pisct self package contract --json` reports the inventory and bounds.
`pisct self package validate --directory PATH [--version VERSION] [--json]`
checks an extracted package; replace `--directory` with `--archive` to validate a
release archive and its adjacent checksum. JSON validation returns the complete
release metadata. These commands do not execute package payloads, extract archives,
or access installation or ledger state. Exit codes are `0` success,
`1` validation/output failure, and `2` invalid invocation.

## Installation ownership and recovery

Bare `pisct self install` manages the executable at `~/.local/bin/pisct`, with a
stable lock and ownership journal under `${XDG_STATE_HOME:-~/.local/state}/pisct`.
It does not register a plugin or edit shell profiles. Uninstall removes only
managed executables and ownership metadata, preserving databases and the stable
lock. Existing executable-only and historical paired ownership records remain
recognizable; an owned companion is retired only when its exact identity matches.

`pisct self update [--version VERSION] [--check] [--json]` dispatches before ledger
storage resolution. It uses GitHub releases through `gh` and plugin registration
through `codex`, with bounded subprocess lifetimes. Exit codes are 0 for success,
1 for update or output failure, and 2 for invalid invocation. JSON reports
`action`, `previous_version`, `installed_version`, `release_version`,
`update_available`, and `restart_required`. Checks do not mutate installation
state. Successful updates verify the enabled plugin and installed executable.

Update state shares the stable installer lock under
`${XDG_DATA_HOME:-~/.local/share}/pisct/.plugin-install`. The updater retains the
previous package until verification and supports retrying interrupted preparation,
promotion, Codex registration, executable installation, and cleanup. An update
journal is not supported by historical Python installers. Finish native
transactions with the same native install or update command. Pending historical
installer journals require their original installer or explicit manual cleanup.
Executable ownership remains governed by `pisct self install`.

Saved executable ownership requires the recorded inode, size, and SHA-256 to
match a regular, single-link file owned by the current user. Device numbers may
change between mounts and are refreshed when the receipt is reconciled. Within
an operation, full device/inode/content identities are rechecked before replacing
or removing files. A replacement inode remains a conflict even with identical
bytes; restored or copied installations may therefore require manual recovery.
These checks prevent accidental replacement and redirection, not interference
by a hostile process running as the same user. Incoming packages retain strict
inventory and checksum validation.
