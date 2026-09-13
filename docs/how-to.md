# How-to

## Work with a named ledger

Use `pisct workspace --help` to list, create, inspect, or remove explicitly named workspaces. Select a workspace only by its supplied name; PISCT never infers one from the current directory.

Use `pisct ledger --help` for the `create`, `status`, and `apply-batch` operations. The same family owns `definition`, `table`, `row`, `update`, and `purge` administration. Each command reports its accepted input and output format through focused help.

Use `ledger table --filter KEY=VALUE --columns KEY,...` to read matching rows and
only the needed fields. Use `ledger update Lnn/Dnn/Vnn --revision N --set KEY=VALUE`
for a guarded change to individual fields. See the [CLI guide](../crates/pisct-cli/README.md)
for typed filtering, continuation, and optional-cell removal.

## Open the dashboard

Run `pisct dashboard --help` to inspect dashboard options, then launch it with the selected registry. Choose a workspace inside the window. The launcher starts another instance of `pisct` and returns after that instance establishes its independent session. Successful launch confirms session readiness; it does not prove that the window has rendered. Close the dashboard normally to end its work.

Use `pisct dashboard --foreground` to keep the native application attached to the terminal until it closes. Both forms run directly and select the same registry. Foreground mode cannot be combined with `--json`.

## Supervise a finite command

Run a build or test through `pisct run --help` and use the displayed form. `pisct run` owns the finite command group and cleanup. Do not use it around ordinary PISCT commands or an independently running dashboard.

## Validate a commit message

Run `pisct commit --help` for the supported validation form. It validates a proposed message and does not create, amend, or publish a commit.

## Install a package

The startup hook installs the validated packaged `pisct` executable without shell-profile edits. Before a fresh pre-stable install, manually remove any existing PISCT plugin and marketplace registration. The installer leaves old data, unrelated plugins, and configuration intact; malformed incoming packages remain rejected.

The current package validator accepts the single-executable package shape. To install a historical archive containing a separate dashboard executable, use the installer from that archive's corresponding release.
