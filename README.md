# PISCT

PISCT is a local coordination toolkit for repository agents: standalone engineering
skills, a CLI-operated planning plane, and a read-only native dashboard. One
`pisct` command provides progressive help, guarded planning, typed ledgers,
process supervision, and commit-message validation. Typed planning and immutable
evidence separate authority from presentation and externally performed work.

This Apple Silicon macOS developer distribution is not Developer ID signed or
notarized. It has no legacy database migration, cloud service, or automatic updater.

From an extracted release package:

```sh
./bin/pisct --help
```

Expected result: command families and focused-help guidance, without opening a
database. See [getting started](docs/getting-started.md) for installation and a
first workspace read. No service or MCP connection is required.

Pre-stable updates require manually removing any existing PISCT plugin and
marketplace registration before a fresh install. Ordinary coordination commands
run directly through `pisct`; `pisct run` supervises finite tests and builds.
`pisct dashboard` returns after its validated companion creates an independent
session, while the application continues until its window closes.

| Documentation | Purpose |
| --- | --- |
| [Getting started](docs/getting-started.md) | Install and discover registered workspaces |
| [How-to](docs/how-to.md) | Build, release, install, inspect, and remove |
| [Reference](docs/reference.md) | Commands, configuration, and component owners |
| [Explanation](docs/explanation.md) | Architecture, authority, and limitations |

[Source and maintenance](https://github.com/bj-data-eng/PISCT) · [MIT license](LICENSE)
