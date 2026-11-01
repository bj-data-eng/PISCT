# PISCT

PISCT gives developers and engineering agents a local place to keep typed records
and inspect them in a native read-only dashboard. It also supervises finite
commands, counts source code and Git changes, validates Markdown and commit
messages, and supplies reusable engineering skills for Codex.

Native developer builds target Apple Silicon macOS and x64 Windows. The macOS
distribution has no Developer ID signing or notarization. One `pisct` executable
(`pisct.exe` on Windows) contains the CLI and dashboard.
Storage stays local; PISCT has no cloud service, execution engine, or automatic
database migration. Installation and release updates are explicit commands.

From an extracted release package, inspect the integrated command entry point:

```sh
./bin/pisct --help
```

On Windows PowerShell, use `.\bin\pisct.exe --help`.
Windows builds require the x64 Visual C++ v14 runtime; see the
[installation prerequisites](docs/how-to.md#install-a-package).

The command prints the workspace, ledger, dashboard, Markdown, host, LOC, run,
commit, and self-management families without opening ledger storage. Follow
[getting started](docs/getting-started.md) to create a workspace, define its first
ledger, and read a stored row.

| Documentation | Purpose |
| --- | --- |
| [Getting started](docs/getting-started.md) | Store and read your first typed row |
| [How-to](docs/how-to.md) | Filter and update rows, group workspaces, use local tools, and manage installation |
| [Reference](docs/reference.md) | Command contracts, storage, compatibility, and package details |
| [Explanation](docs/explanation.md) | How projects, workspaces, ledgers, revisions, and skills fit together |

[Source and maintenance](https://github.com/bj-data-eng/PISCT) · [MIT license](LICENSE)
