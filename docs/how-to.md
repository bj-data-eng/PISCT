# How-to

These procedures assume you have completed [Getting started](getting-started.md).
Ledger examples build on its `demo` workspace and **Notes** ledger. Always use
current returned guards when adapting a command to other data.

## Work with a named ledger

Read the directory with `pisct --workspace demo ledger status`, or read a table
with `pisct --workspace demo ledger table L01`. To show only open rows and the
fields you need:

```sh
pisct --workspace demo ledger table L01 --filter state=open --columns title,state
```

The tutorial row appears with its title and `open` state. Filters use column
keys and exact typed values. Progress counts still describe the whole ledger,
including rows outside the filter.

After the tutorial, the workspace guard is `2` and the row is `L01/R01/V01`.
Change just its state:

```sh
pisct --workspace demo ledger update L01/R01/V01 --revision 2 --set state=closed
pisct --workspace demo ledger row L01/R01/V02
```

The update reports guard `3` and revision `V02`. Its title is preserved and its
state is `closed`. Reading `L01/R01/V01` still returns the original `open` value.
If other writes have occurred, read the current row and guard before deciding
whether the same edit is appropriate. A stale guard calls for a fresh read and
reconsideration of the intended edit.

Repeat `--set KEY=VALUE` to edit several fields. Use `--unset KEY` to remove an
optional cell. For atomic changes to several rows or the schema, use
`ledger apply-batch --help` for the complete batch format.

Table text limits each cell to a single-line preview. Use `ledger row ADDRESS`
for complete values from one row, or add `--json` for complete typed output.
When a page has more results, run its printed `Next:` command unchanged. JSON
provides that command in `value.next_command`. See
[Ledger reads and pagination](reference.md#ledger-reads-and-pagination) for
filter combinations, continuation, and output contracts.

Before deleting ledger data, inspect `ledger purge preview L01` or
`ledger purge preview L01/R01`. Confirm only the intended target with the exact
workspace guard, using `ledger purge confirm --help`. Purge removes semantic
history; it is not secure erasure.

## Group workspaces into projects

Read `pisct workspace list` for registered names and the registry revision. To
group `demo` under `tools`, use that registry revision. For example, if it is `1`:

```sh
pisct --workspace demo workspace set-project --project tools --revision 1
pisct --workspace demo workspace show
```

The write reports a new registry revision; show adds `[project: tools]`. The
dashboard displays **tools → demo**. To remove membership, use `--clear` instead
of `--project tools`, with the latest registry guard.

Project names are created by assigning membership and disappear when their last
member leaves. Grouping changes no database path, ledger address, or workspace
ledger guard. A stale registry guard requires a fresh list and reconsideration.
For registering, relocating, or unregistering a workspace, use the respective
`workspace` leaf help; unregistering preserves its database files.

## Develop a plan

Explicitly invoke `$pisct:planning` with your intended task. The
skill investigates the current evidence, asks material questions, and drafts a
complete Markdown proposal in a unique `/tmp/pisct-plan-*/plan.md`. It presents the
proposal in the conversation unless you or your repository guidance request
saving it. Saving follows the authorized destination's requirements, with
readback before claiming success. Acceptance comes from you, and implementation
needs subsequent direction. Ordinary coordination does not invoke planning
automatically.

If you select an ordinary **Plans** ledger, specify the workspace. The skill
validates the draft and inspects existing ledgers before creating one, asking
you to resolve ambiguous or incompatible candidates. Required fields are `title`,
`status`, and `body`; status choices are `proposed`, `accepted`, `completed`, and
`withdrawn`. It verifies and presents the exact saved revision. Substantive edits
revise the same row, preserving earlier versions.

To check an independently authored document before storing it:

```sh
pisct markdown validate --path /tmp/plan.md --base . --json
```

Run the command at the repository root: `--base .` resolves the draft's relative
links from the current folder. Fix the reported diagnostics in the file, then
validate again. Validation does not rewrite the file or access ledger storage. It checks Markdown syntax,
ledger-compatible text, local links, and the strict Markdown subset, not the
plan's engineering completeness. See
[Markdown validation](reference.md#markdown-validation) for exact checks and limits.

## Open the dashboard

```sh
pisct dashboard
```

Choose a workspace and ledger in the navigation rail. Expand project groups to
reach grouped workspaces; ungrouped ones remain at the root. Select a row to
open its details, then click **Open exact revision** for the full view. Each Text
field has **Rendered / Source** controls and **Copy source**. Table cells and
the side pane remain compact text views.

Refresh reloads navigation and the selected ledger. Choice pills filter rows;
use **Clear filters** to remove those choice filters. The dashboard never writes data.

The normal launcher starts another instance of `pisct` and returns when that
instance establishes an independent session. This acknowledgement does not prove
that a window rendered. Close the window normally to end the application.

Use `pisct dashboard --foreground` to stay attached to the terminal until the
window closes. Both forms select the same registry, and foreground mode cannot
be combined with `--json`. Registry overrides are described in
[Storage and selection](reference.md#storage-and-selection).

## Supervise a finite command

Before a build or test, inspect the host:

```sh
pisct host status
```

Use host recommendations to decide whether to reduce test parallelism or defer
heavy work. When ready, run the test command through the wrapper. For a Rust
workspace with available locked dependencies:

```sh
pisct run --timeout-seconds 900 -- cargo test --offline --locked
```

The wrapper inherits the working directory, environment, and output
streams. Pass the executable and arguments after `--`; no shell is implicit,
and stdin is closed. A successful child retains its exit status; timeouts and
cleanup failures have separate diagnostics and statuses.

Run ordinary PISCT commands directly. Neither dashboard form belongs inside a
finite-command wrapper. LOC analysis belongs inside the wrapper because it can
probe Cargo and Rust tooling. See [Process supervision](reference.md#process-supervision)
for limits and cleanup boundaries.

## Validate merged changes and publish

Use this procedure when you are authorized to validate or release a merged
change. GitHub does not start CI on pushes or pull requests; pull requests run
only the hygiene checks. The three manual
workflows accept only `main`; review and focused local checks precede the merge.
The [native checks reference](reference.md#native-development-and-release-checks)
defines the suites and package validation.

1. Merge the change and validate Windows and macOS locally on their native
   machines. When remote validation is necessary, open GitHub **Actions**, select
   **Mac CI** or **Windows CI**, choose **Run workflow**, and select `main`.
   Each workflow validates only its named platform and produces no release
   archives. These remote checks are optional and independent of Release.
2. When separately authorized to publish, confirm that current `main` contains
   the intended version in `.codex-plugin/plugin.json`. Select **Release**,
   choose **Run workflow**, and select `main`. There are no version or validation
   inputs: Release uses that commit's manifest and runs its own package checks.
3. Inspect the release result. Both native package builds must succeed, including
   their package and smoke checks, before publication creates the shared tag and
   four release files. Each build job downloads the latest release's package for
   its target. When the build inputs are unchanged since that release and the
   package's build provenance attestation is verified, the job reuses its
   executable; otherwise it builds one. The job log names the choice and its
   reason. Each build job attests its own package. Temporary build artifacts
   expire after one day. If `main` advances during the build, start a new
   release run for current main. Conflicting tags or existing release bytes require
   reconciliation rather than replacement.

To build an archive locally without publishing, use `python checks/release` from
a clean committed checkout on either supported native platform. To reuse the
executable of an earlier release, add `--previous DIR`, where `DIR` holds only
that release's archive and checksum for the native target. The checkout needs
the full history and that release's tag, and `gh` needs access to the
repository to verify the archive's attestation.

## Count source and compare changes

From a Cargo workspace, count source by member crate in separate language tables:

```sh
pisct run --timeout-seconds 900 -- pisct loc .
```

The path defaults to the current directory. Cargo membership selects per-crate
reporting; a plain directory defaults to a total summary. The report separates
production code, tests, examples, documentation, comments, and blank lines.
For the twenty files with the most production code:

```sh
pisct run --timeout-seconds 900 -- pisct loc . --group file --sort code:desc --top 20
```

Use `--crate NAME` to select a Cargo member, or `--include` and `--exclude` for
paths relative to the reported analysis root. Quote shell-sensitive globs and
filters. For example, `--filter 'code>=100'` keeps sufficiently large results.
`--types code,tests` selects displayed columns; totals still represent the complete
selected source. Add `--json` for full structured statistics and report metadata.

To compare HEAD with your working tree, or inspect one commit:

```sh
pisct run --timeout-seconds 900 -- pisct loc diff
pisct run --timeout-seconds 900 -- pisct loc commit HEAD
```

Diff reports added, removed, and net counts. `diff --staged` compares HEAD with
the index; `diff HEAD~1 HEAD` compares two revisions. Repeatable report flags
apply to both counts and comparisons. All language backends are enabled by
default. Use `--lang rust`, `--lang python`, `--lang typescript`, or `--lang generic`
to narrow the selection. Root counts include repository tooling such as
`checks/` alongside Cargo members. Counts and Git comparisons separate Rust,
Python, TypeScript, and Generic into tables with simple row labels. Files outside
Cargo members appear as `Unassigned` with crate grouping. For directory groups
such as `checks::tests`, use `--group module`; use `--lang python` to inspect only
Python source. `--top` limits rows across all tables, preserving their full totals.

The wrapper supervises finite analysis and Cargo/toolchain probes. Analysis
uses installed tooling with offline, locked Cargo metadata and never installs a
toolchain or executes build scripts. A Cargo failure warns before falling back
to syntax-based classification. See [Source counting](reference.md#source-counting)
for grouping, history semantics, and failure behavior.

## Validate a commit message

Save a proposed message as `message.txt`, for example:

```text
docs(guide): explain the first ledger
```

Then validate it:

```sh
pisct commit validate --file message.txt
```

`valid` with exit `0` means the message meets the grammar. Invalid messages
report codes and source lines so you can correct the file and retry. Validation
never creates, amends, or publishes a commit, and grammar acceptance does not
prove the message accurately describes a change. The
[commit grammar reference](../crates/pisct-commit/README.md#accepted-syntax)
describes the accepted syntax.

## Install a package

Windows builds statically link their C runtime. The single `pisct.exe` needs no
additional DLL files or runtime installation. Package builds inspect normal and
delay imports and reject dependencies outside Windows' system libraries.

A fresh complete installation requires a trusted release archive with its
adjacent `.sha256` file, `codex` on PATH, and manual removal of any existing PISCT
plugin and marketplace registrations. Use [Update an installed package](#update-an-installed-package)
for a recognized managed installation instead.

From the extracted release directory, replace the archive path below with the
actual downloaded path:

```sh
./bin/pisct self install --archive /absolute/path/pisct-VERSION-aarch64-apple-darwin.tar.gz
```

On x64 Windows, use its matching archive and PowerShell command:

```powershell
.\bin\pisct.exe self install --archive 'C:\Downloads\pisct-VERSION-x86_64-pc-windows-msvc.tar.gz'
```

The adjacent `.sha256` file is required on both platforms. On Windows the
executable is installed at `$env:LOCALAPPDATA\pisct\bin\pisct.exe`; add that
directory to PATH yourself, then open a new terminal. Installation reports PATH
guidance and never edits your profile.

Alternatively, `./bin/pisct self install --version VERSION` downloads an exact
stable release through `gh`, which must have access to the release repository.
Both forms install the complete plugin and executable. Add `--json` for structured
results. Restart Codex to load the skills, and ensure `~/.local/bin` is on PATH.
Verify command availability with `pisct --version`.

Bare `./bin/pisct self install` installs only the executable into `~/.local/bin`;
it does not register a plugin or edit shell profiles. No Python installer or
Codex startup hook is used. Interrupted native installations retain their
selected package for an unchanged retry. Ledger data and unrelated plugins are
preserved; modified installation files remain conflicts.

Historical archives with a separate dashboard executable require the installer
from their corresponding release. The current validator accepts one executable.

## Update an installed package

For an existing managed installation, with `gh` authorized to access the release
repository and `codex` on PATH:

```sh
pisct self update --check
pisct self update
```

The first command checks the latest stable release without mutating installation
state. The second downloads, validates, and installs the selected release, then
verifies the enabled plugin and installed executable. Use `--version VERSION`
on either command to select an exact published version; downgrades are rejected.
Use `--json` for automation.

Updaters older than plugin `0.15.4` enforce an exact seven-component inventory.
Before updating to a package containing LOC, explicitly install the compatible
updater first with `pisct self update --version 0.15.4`, then run the desired
update. Component versions are informational in `0.15.4` and later.

An update may re-enable a disabled PISCT plugin. It preserves ledger databases,
unrelated plugins, and unrelated Codex configuration. Restart Codex to load new
skills. Updates run only when explicitly requested and use Rust, `gh`, and
`codex`, without Python.

After interruption, rerun the same command. The recorded operation stays pinned
to its selected release and reuses a complete staged package without downloading
again. If a file conflict blocks progress, inspect the reported path and retained
recovery state; do not delete the journal to bypass ownership checks. See
[Installation ownership and recovery](reference.md#installation-ownership-and-recovery)
for compatibility and collision rules.

On Windows, close open dashboards before updating. Windows may retain a running
executable under a recorded retired filename. A later explicit install, update,
or uninstall verifies and cleans up owned retired files; no background helper or
startup hook runs. If a mapped file prevents marketplace cleanup, close that
instance and retry the same update with its journal intact.
