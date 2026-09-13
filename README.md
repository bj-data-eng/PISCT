# PISCT

PISCT is a local Rust toolkit for named ledger workspaces, a native read-only dashboard, safe finite-command supervision, commit-message validation, and reusable engineering skills. It is an Apple Silicon macOS developer distribution and is not Developer ID signed or notarized. It has no cloud service, execution engine, automatic migration, or updater.

The package provides one `pisct` executable, including the native dashboard. From an extracted package, inspect the available local commands:

```sh
./bin/pisct --help
```

The command prints the workspace, ledger, dashboard, Markdown, host, run, commit, and self-management families without opening a ledger. See [getting started](docs/getting-started.md) to create and inspect a named workspace.

| Documentation | Purpose |
| --- | --- |
| [Getting started](docs/getting-started.md) | Create a fresh named workspace and inspect its ledger |
| [How-to](docs/how-to.md) | Group workspaces, store plans, read Markdown, and use local tools |
| [Reference](docs/reference.md) | Commands, storage, package, and component facts |
| [Explanation](docs/explanation.md) | Ownership boundaries and operational decisions |

[Source and maintenance](https://github.com/bj-data-eng/PISCT) · [MIT license](LICENSE)
