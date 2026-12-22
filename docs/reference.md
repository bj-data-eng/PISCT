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
| `markdown validate` | Validate a bounded UTF-8 Markdown file or folder; `--path PATH`, optional `--base DIR` and `--json` |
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
Printed commands use POSIX shell quoting on macOS and PowerShell 7.3 or newer
on Windows. Keep PowerShell's default `Windows` native argument passing or select
`Standard`; either preserves quoted values for `pisct.exe`. Legacy argument
passing and Windows PowerShell 5.1 cannot preserve every filter value.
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
After `XDG_DATA_HOME`, Windows uses `LOCALAPPDATA` without requiring `HOME`;
macOS retains its existing platform fallback. Windows registry and database paths
must use local disks, including verbatim disk paths; UNC and device namespaces
are rejected before creating directories. Mapped network drives and filesystem
types beyond the tested local filesystem are not validated support targets.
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

Turso is pinned to `0.8.3`. Windows selects IOCP explicitly so the shared WAL
supports independent processes; macOS retains its default backend. Windows
admission locks require a current-user owner and a private DACL, permitting
SYSTEM and administrators. Existing permissive locks are rejected rather than
silently repaired. Reparse points and hardlinked database/lock files are rejected.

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

`pisct markdown validate --path PATH [--base DIR] [--json]` reads one regular
UTF-8 file up to 4 MiB, before any registry or workspace resolution. `--file` is
an alias of `--path`. When `PATH` is a folder, the command checks each `.md` file
below it in path order. A folder run skips folders whose names start with `.`,
does not follow symbolic links, and reads at most 10,000 files. A run reads at
most 64 MiB in total, the `.md` link targets that it reads for anchors included,
and each file counts once. Past a run limit the command reports
`validation_incomplete`; a checked file over 4 MiB reports `file_too_large`.

Each file must use LF line breaks and no other control characters, and each
fenced block needs an explicit closing fence. Full and collapsed reference links
must have definitions. Ordinary shortcut forms such as `[text]` are not required
to resolve. The local target of each inline link and inline image, and of the
first definition of each reference label, which is the one GitHub uses, must
exist, and each path name must match its case exactly, as on GitHub. A folder is
a valid target. A `#anchor` on a target with the `.md` extension, or on the file
itself, must match the slug that GitHub makes for one of its Markdown headings.
Anchors on other files, such as `#L10`, are not checked. Footnote definitions
such as `[^1]: text` are not links.

The command accepts a strict subset of GitHub Markdown, so that the anchors it
checks are the anchors GitHub makes, and it reports each form outside it:

| Code | Form |
| --- | --- |
| `raw_html` | An HTML block, an HTML comment, or an inline HTML tag; use Markdown |
| `heading_image` | A Markdown heading that contains an image |
| `heading_footnote` | A Markdown heading that contains a footnote reference |
| `footnote_heading` | A heading inside a footnote |
| `footnote_label` | A `[^` outside code and not escaped, or a link label that starts with `^`, unless it starts a defined footnote whose label holds only ASCII letters, digits, `-` and `_` |
| `byte_order_mark` | A byte order mark at the start of the file |
| `invalid_front_matter` | Front matter that does not open with a line of exactly `---`, starts with a blank line, does not close with a line of exactly `---`, or is not closed |

Autolinks such as `<https://example.com>`, escaped text such as `\<name\>`,
code spans, and code blocks are not raw HTML. Footnote bodies get every check.
Valid front matter is checked only for UTF-8 text and control characters: the
fence, reference label, link, and subset checks start after it.

Relative targets resolve from the folder of the file that holds the link or
image. With `--base DIR`, they resolve from `DIR` instead; use it for a draft
outside the repository whose links name repository files. Links and images with
a URL scheme, such as `https:`, and those that start with `/` are not checked.
The command enforces no heading, spacing, or line-length style and never checks
remote link destinations.

JSON reports contain `valid` and `diagnostics`; each diagnostic has `path`,
`code`, `message`, `line`, and `column`. The `path` is relative to the given
folder, or the file name when `PATH` is a file; it is `.` for a limit of a
folder run. Locations use one-based Unicode-character columns; file-wide
locations are null. Valid text output is `valid`. Rejected text diagnostics go
to stderr as `path:line:column: code: message`, or as `path: code: message` for a
file-wide diagnostic, while JSON validation reports go to stdout.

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

Windows detaches the child with null terminal handles and a bounded private
readiness-file exchange. macOS retains its pipe and independent-session launch.
Foreground mode creates the native window on the main thread on both platforms.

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

`pisct run --timeout-seconds N -- PROGRAM ARGS` runs a finite command on macOS,
Linux, or Windows, inheriting the working directory, environment, stdout, and stderr. Stdin
is closed and no shell is implicit. Timeout defaults to 900 seconds, with range
1–86400; `--grace-seconds` defaults to 2, with range 0–30.

Cleanup covers normal completion, timeout, INT/TERM/HUP, and caller disappearance.
The wrapper retains its process group through TERM, grace, and KILL, reaps the
direct child, and checks group disappearance. It cannot contain descendants
that deliberately escape the group, SIGKILL of the wrapper, or kernel-stuck work.

Windows uses nested Job Objects and suspended child admission. Closing the
wrapper also closes its lifetime job, including descendants. Timeout, caller
loss, and Ctrl+C/Ctrl+Break terminate the owned command job immediately;
`--grace-seconds` does not imply Unix signal handling on Windows. Interruption
returns `130`; normal Windows child exit codes retain all 32 bits, including
`259`. Batch files need an explicit interpreter, for example
`pisct run -- cmd.exe /d /c script.cmd`. These controls manage lifetime and do
not provide a security sandbox.

Exits preserve the child status except for timeout `124`, wrapper or cleanup
failure `125`, invalid invocation `2`, or interruption `128 + signal`. A child
may itself return those numbers; stderr diagnostics distinguish wrapper failures.
The [process crate](../crates/pisct-process/README.md) owns the detailed contract.

## Native host readings

`pisct host status` is read-only and does not open ledger storage. macOS retains
its kernel memory-pressure and thermal readings. Windows reports physical
memory availability with `measurement: physical_memory_availability` and
available/total bytes; its thresholds are `very_low` at 10% or less, `low` at
20% or less, and `sufficient` above 20%. This differs from macOS kernel pressure.
Windows disk availability measures the volume containing the current directory.
Unavailable readings include a typed error and manual-check recommendation;
thermal pressure is explicitly unsupported on Windows.

## Components

The [Cargo workspace](../Cargo.toml) has eight distributable components:
`pisct-cli`, `pisct-commit`, `pisct-dashboard`, `pisct-db`, `pisct-host`,
`pisct-ledger`, `pisct-loc`, and `pisct-process`. The dashboard is a presentation library
linked into the sole executable. Packages also contain plugin metadata, skills,
documentation, the project license, NOTICE, and third-party license material.
Release metadata records component versions as optional build information;
installation and updates do not use them as acceptance criteria. Current
release packages contain no hooks; the package contract still recognizes a hook file in
historical packages for upgrades. The repository's `hooks/hooks.json` is read by Claude
Code, which installs the plugin from the repository: after a compaction or a clear, in a
repository whose guide routes work to pisct skills, it reminds the agent to reload
`pisct:coordination` and the guide. It runs no executable.

## Package contract

[The Rust package validator](../crates/pisct-cli/src/update/package.rs) owns the
contract shared by fresh installation, updates, and release tooling. Release
scripts invoke the validator in the executable they package: one built from the
exact release source, or the executable of an earlier release whose build
inputs equal those of the release source and whose attestation is verified. Incoming packages require the
exact PISCT identity, version, native target, checksums, safe regular archive
members,
and required documentation and license files. Fresh installation requires manual
removal of existing PISCT identities. `pisct self update` replaces a recognized
managed installation and rejects ambiguous or modified state.
Regular, single-link `.DS_Store` files created by Finder are tolerated in managed
installation directories and may be discarded during replacement or cleanup.
Release archives and package validation still reject these extra files; links,
unexpected directories, other untracked files, and modified payloads remain conflicts.

The executable inventory is exactly `bin/pisct` for `aarch64-apple-darwin`, or
`bin/pisct.exe` for `x86_64-pc-windows-msvc`. Archive names are
`pisct-VERSION-TARGET.tar.gz`, with an adjacent `.sha256` file. Schema-one modes
remain canonical `0644`/`0755` archive metadata; Windows ownership uses ACLs
rather than emulating Unix permissions. Windows archive aliases, device names,
alternate streams, reparse points, hardlinks, and case collisions are rejected.
Historical two-executable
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

On Windows, the executable lives at `%LOCALAPPDATA%\pisct\bin\pisct.exe` and
its ownership receipt and stable lock at `%LOCALAPPDATA%\pisct\state`.
The receipt records volume/file identity, size, and SHA-256, plus pending and
retired files. A mapped executable is renamed aside before publication and kept
under exact ownership until a later explicit invocation can remove it. Files
replaced externally, hardlinks, reparse points, and directories writable by
untrusted principals are conflicts. The installer never edits PATH or starts a
cleanup service. Windows file/journal data is flushed before rename and directory
identity/ACLs are rechecked; sudden power-loss directory durability is not
promised. The existing Unix directory-fsync behavior remains unchanged.

`pisct self update [--version VERSION] [--check] [--json]` dispatches before ledger
storage resolution. It uses GitHub releases through `gh` and plugin registration
through `codex`, with bounded subprocess lifetimes. Exit codes are 0 for success,
1 for update or output failure, and 2 for invalid invocation. JSON reports
`action`, `previous_version`, `installed_version`, `release_version`,
`update_available`, and `restart_required`. Checks do not mutate installation
state. Successful updates verify the enabled plugin and installed executable.

Update state shares the stable installer lock under
`${XDG_DATA_HOME:-~/.local/share}/pisct/.plugin-install`.
On Windows the corresponding directory is `%LOCALAPPDATA%\pisct\.plugin-install`.
The updater retains the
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

## Native development and release checks

Use Rust `1.99.1`, Python `3.13`, Git, and the native platform build tools. On
Windows, install Visual Studio C++ Build Tools with the MSVC x64 toolchain and a
Windows SDK. The workspace declares Rust `1.97` as its minimum. Dependencies are
fetched with `cargo fetch --locked`, then builds and tests use `--offline --locked`.
Run Python entrypoints explicitly on Windows: `python checks/plugin-validation`,
`python checks/build-cli`, and `python checks/release`. Skill validation also
requires the Codex skill-creator validator and PyYAML; the CI workflow installs
an upstream revision with a pinned digest.

There are exactly three manually dispatched workflows:
[Mac CI](../.github/workflows/macos.yml),
[Windows CI](../.github/workflows/windows.yml), and
[Release](../.github/workflows/release.yml). They require `main` and verify that
the checked-out commit equals the dispatch commit before acquiring tools or
dependencies. Pushes and pull requests do not start them; pull requests run
only the [PR hygiene](../.github/workflows/pr-hygiene.yml) checks.

Routine validation runs locally on each native platform. The remote CI workflows
are optional fallbacks when needed. Each checks only its named platform:
formatting, all workspace targets and doc tests, the unsafe-code/lint policy,
plugin structure, Python fixtures, and the
minimum Rust version. It copies its checked CLI outside Cargo outputs before
supervising later builds, which allows Windows to replace Cargo's executable.
CI does not build optimized release packages or upload artifacts. A Windows pass
cannot establish macOS compatibility. Window rendering, clipboard, DPI,
accessibility, and desktop-host shutdown need interactive platform testing
beyond these automated gates.

`python checks/release` builds a local archive without publishing. Publication
with `--publish` is a separate explicit action. A shared version can contain
both supported target pairs; stage both pairs in one draft before publishing
when distributing both platforms. Publication verifies the other pair's bounds
and checksum, rejects unknown assets, and never replaces conflicting bytes.
An already published version missing the current target pair remains immutable;
use a new version or a separately authorized draft workflow.

Release has no inputs. It uses current `main` and derives the version from
`.codex-plugin/plugin.json` at the dispatched commit. Platform CI runs remain
independent operator-controlled checks; publication depends on the release
workflow's own package validation.

Release creates both optimized native packages through `checks/release`, including
the package smoke, plugin, tree, and archive checks, without repeating full CI
or building a preliminary debug CLI. Only Release uploads temporary artifacts,
retained for one day. After both native builds succeed, the publisher checks
their source commit and targets, creates the shared version tag, and publishes
all four files together. Only the publication job has repository write access.
Publication requires exact remote `main` and refuses conflicting existing tags
or bytes. Follow [the merged-change procedure](how-to.md#validate-merged-changes-and-publish)
to dispatch validation or a release. Packages remain developer builds; this
workflow adds no code signing or notarization.

The build inputs of a commit are the Git entries of `crates`, `Cargo.toml`,
`Cargo.lock`, `.cargo`, `checks/release`, `checks/release_lib`, and
`.github/workflows/release.yml` at that commit. Each Release build job checks
out the full history, downloads the latest published release's archive and
checksum for its target, and passes them to `checks/release --previous DIR`.
When no release exists, or the latest release has the requested version, the
job builds without them. Before reuse, `checks/release` verifies the checksum,
the one metadata record with schema version 1 and the native target, the size
and SHA-256 of the executable against that record, and the record's source
commit against the commit of the release's version tag. A failed verification
stops the release. When the build inputs at that source commit equal the build
inputs at the release commit, `checks/release` runs `gh attestation verify` on
the previous archive with the repository, the Release workflow as signer, the
source commit, `refs/heads/main`, and `--deny-self-hosted-runners`. The
checksum and metadata come from the same release as the archive, so only the
attestation shows that this workflow built it. When the attestation is
verified, the package contains the previous executable. When an input differs
or the attestation is not verified for any reason, `checks/release` builds the
executable and prints the reason. Each build job attests its archive with
`actions/attest-build-provenance`. Either executable passes the same package,
plugin, and smoke checks, and on Windows the standalone import check. The
package metadata keeps its schema and records the release commit.
