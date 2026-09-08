# How-to

## Work with a named ledger

Use `pisct workspace --help` to list, create, inspect, or remove explicitly named workspaces. Select a workspace only by its supplied name; PISCT never infers one from the current directory.

Use `pisct ledger --help` for the `create`, `status`, and `apply-batch` operations. The same family owns `definition`, `table`, `row`, and `purge` administration. Each command reports its accepted input and output format through focused help.

## Open the dashboard

Run `pisct dashboard --help` to inspect dashboard options, then launch it with the selected workspace. The launcher returns after the native companion establishes its independent session. A returned command means the companion launched, not that its window has rendered. Close the dashboard normally to end its work.

## Supervise a finite command

Run a build or test through `pisct run --help` and use the displayed form. `pisct run` owns the finite command group and cleanup. Do not use it around ordinary PISCT commands or an independently running dashboard.

## Validate a commit message

Run `pisct commit --help` for the supported validation form. It validates a proposed message and does not create, amend, or publish a commit.

## Install a package

The startup hook installs validated packaged binaries without shell-profile edits. Before a fresh pre-stable install, manually remove any existing PISCT plugin and marketplace registration. The installer leaves old data, unrelated plugins, and configuration intact; malformed incoming packages remain rejected.
