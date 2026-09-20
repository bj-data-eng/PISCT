# Getting started

PISCT stores work in explicitly named local workspaces. A new workspace receives fresh ledger storage; existing data from earlier product formats remains untouched and is rejected rather than migrated.

The commands below assume `pisct` is on PATH. From an extracted package, use `./bin/pisct` instead. This one executable provides both the CLI and the native dashboard.

Use [fresh installation](how-to.md#install-a-package) to register the plugin and
install its executable. Bare `./bin/pisct self install` installs only the executable
in `~/.local/bin`; add that directory to PATH if needed. For an existing managed plugin, `pisct self update`
updates both the plugin and executable. Codex startup performs no installation.

## Inspect the workspace command

```sh
pisct workspace --help
```

Use the displayed `workspace create` form to create a name and then `workspace list` to confirm it appears. The expected result is one named workspace with its own fresh ledger location.

## Inspect the ledger command

```sh
pisct ledger --help
```

Use the displayed ledger family help to create a ledger record, inspect status, and apply a batch. Continue with [how-to](how-to.md) for definitions, tables, rows, dashboard use, and finite-command supervision.
