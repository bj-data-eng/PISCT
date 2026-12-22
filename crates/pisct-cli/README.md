# PISCT CLI

`pisct` provides typed ledgers, a native read-only dashboard, process wrapping,
and commit verification. The thin host selects named workspace databases.
Coordination belongs to standalone engineering skills. Explicit plan authoring
can use `$pisct:planning` with an ordinary Plans ledger.

```sh
pisct --help
pisct workspace list
pisct --workspace demo workspace create
pisct --workspace demo ledger create --help
pisct --workspace demo ledger status
pisct --workspace demo ledger definition L01
pisct --workspace demo ledger table L01
pisct --workspace demo ledger row L01/R01/V01
pisct --workspace demo ledger purge preview L01
pisct dashboard
```

`workspace` supports create, register, list, show, relocate, unregister, and
set-project. Project assignment or clearing uses the registry revision guard,
preserving workspace names, paths, ledger data, and workspace revision guards.
`ledger` supports create, status, definition, table, row, update, apply-batch, and purge.
Use leaf help for exact arguments and file formats. Ledger writes require exact
returned revision guards. Table pagination uses the returned continuation command unchanged.
Definitions and rows retain immutable revisions. Text cells permit LF line breaks.

For a ledger with `title`, `state`, and `evidence` columns, these examples select
open records and change only the fields supplied:

```sh
pisct --workspace demo --json ledger table L01 --filter state=open --columns title,state
pisct --workspace demo ledger update L01/R01/V01 --revision 3 --set state=verified --set 'evidence=Focused checks passed'
```

Use the actual column keys, choices, row revision, and workspace guard from the
selected ledger. Filters use exact equality and the column's declared type;
repeated values for one column match any value, while different columns must all
match. Missing optional cells do not match. Integers are signed 64-bit values and
booleans use `true` or `false`.

Selected reads return `table_selection`: column metadata in the requested order,
typed row cells in key order, row revision addresses, and whole-ledger progress
counts. An omitted `--columns` selects every column. Filtering applies across
the ledger before pagination; `--limit` bounds matching rows. Text output prints
a ready-to-run next command with `--after REVISION:POSITION`, retaining the page
size and selection. The revision is the workspace guard; position is the last
row number (last ledger number for directory reads). Repeat the selection when
using `--after`; start a fresh read to change it or recover from a stale guard.
Use `--json` for complete typed values. JSON returns `value.next_command` with
`--json` and the selection preserved, or `null` on the last page; it no longer
emits the `value.next` cursor object. Previously saved cursor files still work
with `--continuation`; explicit filters or columns must agree with that saved
cursor. `--after` and `--continuation` are mutually exclusive.

`update` preserves unmentioned cells and submits one atomic row replacement.
Repeat `--set KEY=VALUE` to change several fields or `--unset KEY` to remove an
optional cell. Duplicate or conflicting edits are rejected. Required cells,
types, choices, and LF-only text validation still apply. The exact row revision
and workspace guard prevent an update from overwriting a newer row or schema.
Use `apply-batch` when several rows or the schema must change together.

Registry selection is an absolute `--registry`, then absolute `PISCT_REGISTRY`,
then the XDG-first/platform data directory at `pisct/ledger/registry.db`.
Workspace databases live beneath the registry directory. Reads never initialize
missing storage. Version-1 plane registries and workspace databases are rejected;
retain them as archives and create fresh ledger storage. There is no migration.
Relocation changes only a registry pointer; unregister preserves database files.

`--json` emits complete typed results. Exit codes are 0 success, 1 operational
failure, 2 invalid input, 3 domain rejection or stale guard, 4 retryable contention,
and 5 uncertain outcome. Retry contention or uncertainty with the original
arguments and unchanged inputs. Never silently replace a stale guard.

Ledger purge removes semantic row or table history under an exact revision guard.
Immutable orphan bytes remain; this is not secure erasure. Codes can be reused.

The dashboard launcher starts another instance of `pisct` and returns after
independent-session readiness. `pisct dashboard --foreground` stays terminal-attached.
Both select the same registry and use read-only ledger snapshots.

## Engineering utilities and installation

`pisct markdown validate --path PATH [--base DIR] [--json]` directly checks one
regular UTF-8 file up to 4 MiB, or each `.md` file below a folder; `--file` is
an alias of `--path`. A folder run skips folders whose names start with `.`,
does not follow symbolic links, and reads at most 10,000 files; a run reads at
most 64 MiB, and past a run limit it reports `validation_incomplete`. It
requires LF line breaks and no other control characters, tabs included,
explicitly closed fences, and defined full and collapsed reference labels. The
local targets of inline links and inline images, and of the first definition of
each reference label, must exist with the exact case. A `#anchor` on a target
with the `.md` extension, or on the file itself, must match the GitHub slug of
one of its Markdown headings. Links and images with a URL scheme or a leading
`/` are not checked. Relative links resolve from the folder of the file that
holds them, or from `--base DIR`.

It accepts a strict subset of GitHub Markdown and rejects raw HTML, headings with
an image or a footnote reference, headings in a footnote, a byte order mark, and
front matter outside the exact `---` form. It also rejects a `[^` outside code
and not escaped, or a link label that starts with `^`, unless it starts a defined
footnote whose label holds only ASCII letters, digits, `-` and `_`. It imposes no
other formatting style and does not resolve shortcut prose or check remote URLs.
Valid front matter is checked only for UTF-8 text and control characters: the
fence, reference label, link, and subset checks start after it.

JSON contains `valid` and `diagnostics` located by path, line, and column; line
and column are null for a file-wide diagnostic. Exits are 0 valid, 3
rejected/incomplete, 2 invocation error, and 1 file/output failure. See the [reference](../../docs/reference.md#markdown-validation).

```sh
pisct run --timeout-seconds 900 -- cargo test --offline --locked -p package
pisct commit validate --file message.txt
pisct self install
pisct self install --archive /path/to/pisct-VERSION-aarch64-apple-darwin.tar.gz
pisct self install --version VERSION --json
pisct self package validate --directory /path/to/package --json
pisct self uninstall
pisct self update --check
pisct self update
```

Help, version, supervision, self update, host status, Markdown and commit validation do not open ledger
databases. `pisct-process` owns cleanup, native arguments, signals, parent loss
and child status. `pisct-commit` owns pure grammar; validation reads bounded UTF-8
without creating commits or establishing semantic truth. Their existing exit
statuses remain independent of ledger statuses. Process hygiene is not a
sandbox against deliberate process-group escapes, SIGKILL or kernel-stuck work.

The private installer copies the bundled executable directly to
`~/.local/bin/pisct`. A stable lock and bounded ownership journal live beneath
`${XDG_STATE_HOME:-~/.local/state}/pisct`. Existing CLI-only and historical paired
ownership records remain recognizable. Unknown CLI destinations and modified,
linked or externally replaced tracked files are preserved as collisions.

The source is validated and staged before atomic replacement. Interrupted updates
are recovered through exact owned identities on an unchanged retry. After the
current CLI is published, a historical dashboard executable is retired only when
its exact tracked identity still matches. Untracked dashboard paths are preserved.
Retirement also completes when the CLI bytes were already current; repeated
healthy installation is a no-op. Installation is explicit; no startup hook is
distributed. Installation does not edit shell profiles or download software.
Missing/shadowed PATH entries produce actionable notices.

Uninstall removes only managed executables and ownership metadata, preserving
databases and the tiny stable lock. Running commands are not interrupted
by replacing/removing their pathname. These safeguards cover cooperating
installers and detected external replacements, not hostile same-user races.

## Validation boundaries

CLI tests exercise handwritten JSON, fresh isolated storage, guards, immutable
revision reads, and pagination. Installer and process tests preserve their own
lifetime and collision contracts. All PISCT-owned Rust forbids unsafe code.
Historical utility evidence is in [VALIDATION.md](VALIDATION.md).
