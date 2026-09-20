# How-to

## Work with a named ledger

Use `pisct workspace --help` to list, create, inspect, or remove explicitly named workspaces. Select a workspace only by its supplied name; PISCT never infers one from the current directory.

Use `pisct ledger --help` for the `create`, `status`, and `apply-batch` operations. The same family owns `definition`, `table`, `row`, `update`, and `purge` administration. Each command reports its accepted input and output format through focused help.

Use `ledger table --filter KEY=VALUE --columns KEY,...` to read matching rows and
only the needed fields. Use `ledger update Lnn/Rnn/Vnn --revision N --set KEY=VALUE`
for a guarded change to individual fields. See the [CLI guide](../crates/pisct-cli/README.md)
for typed filtering, continuation, and optional-cell removal.

## Group workspaces into projects

Read `pisct workspace list` for registered names and the current registry revision.
Assign a workspace using that revision, replacing the example values:

```sh
pisct --workspace demo workspace set-project --project tools --revision 2
```

Use `--clear` instead of `--project tools` to remove membership. Confirm the
result through `workspace list` or `workspace show`. A stale guard requires a
fresh read and reconsideration of the change. Grouping changes no workspace
database, ledger address, or storage path.

## Develop and store a plan

Explicitly invoke `$pisct:planning` to investigate and refine a plan with the
agent. It drafts Markdown in a unique `/tmp/pisct-plan-*/plan.md`, validates it,
and stores complete proposals in an ordinary **Plans** ledger in the selected
workspace. The ledger has `title`, `status`, and `body` fields; the status choices
are `proposed`, `accepted`, `completed`, and `withdrawn`. Revisions retain earlier
documents. Acceptance comes from the user, and implementation needs subsequent
direction. Ordinary coordination does not automatically invoke this skill.

To validate an independently authored document, run:

```sh
pisct markdown validate --file /tmp/plan.md --json
```

The command leaves the file and ledger storage unchanged. Fix reported errors in
the document before storing it. See [validation semantics](reference.md#markdown-validation)
for the checks and limits. Validation does not establish that a plan is complete.

## Open the dashboard

Run `pisct dashboard --help` to inspect dashboard options, then launch it with the selected registry. Choose a workspace inside the window. The launcher starts another instance of `pisct` and returns after that instance establishes its independent session. Successful launch confirms session readiness; it does not prove that the window has rendered. Close the dashboard normally to end its work.

Use `pisct dashboard --foreground` to keep the native application attached to the terminal until it closes. Both forms run directly and select the same registry. Foreground mode cannot be combined with `--json`.

Expand project groups to select their workspaces; ungrouped workspaces stay at
the navigation root. Select a row and click **Open exact revision** to read Text
fields as Markdown. Use each field's **Source** control or **Copy source** to
inspect or copy the original document. Table cells and the details pane remain
compact text views.

## Supervise a finite command

Run a build or test through `pisct run --help` and use the displayed form. `pisct run` owns the finite command group and cleanup. Do not use it around ordinary PISCT commands or an independently running dashboard.

## Validate a commit message

Run `pisct commit --help` for the supported validation form. It validates a proposed message and does not create, amend, or publish a commit.

## Install a package

From an extracted trusted release, run:

```sh
./bin/pisct self install --archive /absolute/path/pisct-VERSION-aarch64-apple-darwin.tar.gz
```

Keep the adjacent `.sha256` file beside the archive. Alternatively, use
`./bin/pisct self install --version VERSION` to download an exact stable release
through `gh`. Both forms require `codex` on PATH and install the complete plugin
and executable; `--json` provides the result for automation. Restart Codex to
load the skills. No Python or startup hook is used.

A fresh install requires manual removal of existing PISCT plugin and marketplace
registrations. Use `pisct self update` for an existing managed installation.
Interrupted native installations retain the selected package for an exact retry.
Data, unrelated plugins, and modified files are preserved.

Bare `./bin/pisct self install` installs only the executable into `~/.local/bin`;
it does not register a plugin. Add that directory to PATH if needed.

The current package validator accepts the single-executable package shape. To install a historical archive containing a separate dashboard executable, use the installer from that archive's corresponding release.

## Update an installed package

Run `pisct self update --check` to check the latest stable GitHub release, then
`pisct self update` to update the managed PISCT plugin, skills, and executable.
Use `--version 0.14.2` to select an exact published version, or `--json` for a
machine-readable result. Downgrades are rejected. The command requires `gh` with
access to the release repository and `codex` on PATH; the updater runs entirely
in Rust and does not use Python.

This explicit command may re-enable a disabled PISCT plugin. It preserves ledger
databases, unrelated plugins, and Codex configuration. Restart Codex afterward
to load the new skills. Updates run only when explicitly requested.

If interrupted, rerun the same command. A recorded update remains pinned to its
selected release; a complete staged package is reused without another download.
Modified or unrecognized installation files remain conflicts, with recovery
files retained for inspection. Do not remove the update journal to bypass one.
