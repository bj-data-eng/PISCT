# PISCT Repository Guide

Use the smallest focused `pisct:<skill>` for an authorized task. `pisct:coordination` supports standalone delivery when a task needs broader coordination. This guide maps repository facts and does not grant mutation, installation, commits, publication, or cross-repository authority.

## Ownership and discovery

PISCT is a Rust workspace for named local ledgers, a native read-only dashboard, source counting and Git comparisons, process supervision, commit-message validation, and reusable engineering skills.

| Fact | Authoritative source |
| --- | --- |
| Workspace members, versions, features, MSRV, and dependencies | `Cargo.toml`, member manifests, `Cargo.lock` |
| Public library boundaries | each retained crate's `src/lib.rs` and README |
| Ledger records and storage | `crates/pisct-ledger/`, `crates/pisct-db/` |
| Application composition and named-workspace administration | `crates/pisct-host/`, `crates/pisct-cli/` |
| Native presentation | `crates/pisct-dashboard/` |
| Source counting and Git comparisons | `crates/pisct-loc/`, `crates/pisct-cli/src/loc.rs` |
| Markdown file validation | `crates/pisct-cli/src/markdown.rs` |
| Process lifetime and commit grammar | `crates/pisct-process/`, `crates/pisct-commit/` |
| Plugin distribution and installation | `.codex-plugin/plugin.json`, `crates/pisct-cli/src/update/` |
| Native release updates and recovery | `crates/pisct-cli/src/update/`, `crates/pisct-cli/src/update.rs` |
| Package contract and verification | `crates/pisct-cli/src/update/package.rs`, `checks/release_lib/`, `checks/tests/`, `checks/plugin-validation` |
| Reusable engineering guidance | `skills/` |

Read current source when a fact matters. Report conflicts instead of guessing.

## Product boundary

Retaining Apple Silicon macOS compatibility is mandatory for dependency upgrades
and Windows support work. Preserve existing macOS command, storage, dashboard,
installation, and update contracts. Windows support is additive and must not
weaken the macOS acceptance criteria or change its backend selection implicitly.

For the Windows port bootstrap, the user authorizes native bounded build, test,
and verification commands without the unavailable PISCT wrapper/checker, and
required software/dependency downloads. Apply the bundled skills otherwise;
compose and inspect commit messages using `skills/git-commits/SKILL.md` until
the checker is available. This exception does not permit owned executable unsafe.

The CLI administers explicitly named workspaces and their ledgers. Its registry defaults to `<platform-data>/pisct/ledger/registry.db`; a workspace gets fresh storage through its declared administration command. Existing data from earlier product shapes is left untouched and rejected rather than migrated.

Optional project membership groups registered workspaces without changing their
names, addresses, databases, or workspace guards. Registry guards own membership
updates. `pisct:planning` is explicitly invoked; optional Plans-ledger storage
uses ordinary typed rows and does not create an execution lifecycle.

The dashboard presents ledger data read-only. The host composes its retained owners and does not perform repository mutations, testing, publication, or hidden background work. The startup admission guard covers only Turso startup; preserve its stable lock file, nonblocking acquisition, and bounded asynchronous admission wait.

There is no server, MCP transport, execution engine, automatic migration, or hidden lifecycle service. Installation recognizes an existing PISCT plugin and requires manual removal before a fresh install; it never deletes unrelated plugins, configuration, or data.

Explicit `pisct self update` updates a recognized managed installation from a
validated release using Rust, `gh`, and Codex's plugin CLI. It preserves ledger
storage and retains recovery state until plugin and executable readback succeeds.

## Administration

`pisct:tracking`, `pisct:pull-requests`, and `pisct:pause-resume` read these
conventions; `pisct:repository-setup` sets up the labels, checks, and ruleset.

The tracker is GitHub issues in `bj-data-eng/PISCT`.

| Dimension | Labels and assignment |
| --- | --- |
| Review | `review-clean` records accepted required review for the issue's scope. |
| Scope | `not-planned` marks work considered and excluded from the product. |
| Priority | At most one of `P0`, `P1`, `P2`, `P3`, highest to lowest; leave it unset when unknown. |
| Kind | `requirement` and `source question`, alongside GitHub's default labels. |
| Ownership | One of `crate-owned`, `cross-crate`, or `root-owned` once the owner is known. |
| Components | One label per crate (`pisct-cli`, `pisct-commit`, `pisct-dashboard`, `pisct-db`, `pisct-host`, `pisct-ledger`, `pisct-loc`, `pisct-process`) and `skills` for the skill bundle. Tag every component with work in scope. |

Pull requests land by the `pisct:pull-requests` convention without differences.
The "default branch" ruleset requires the four checks of
[PR hygiene](.github/workflows/pr-hygiene.yml): "Title is a valid merge
subject", "One closing keyword per issue", "No banned text in the pull request,
commits, paths or files", and "Branch follows branch/\<topic\>".
[`.github/hygiene/banned`](.github/hygiene/banned) lists three words; the
development tool names are not banned, since this repository integrates with
those tools.

Keep owned drafts, captured output, and handoffs in the ignored `tmp/` folder at
the repository root, one subdirectory per topic or issue.

## Generated artifacts

The native `bin/pisct` (`bin/pisct.exe` on Windows) executable and `release/` archives are generated and Git-ignored. The dashboard remains a library linked into `pisct`; current packages contain only that executable and record all eight component versions as informational metadata. Build and package through the owning `checks/` scripts; never hand-edit generated package output. Installation validates the incoming package and copies it only after its manual-removal and collision checks pass.

## Command inventory

Choose verification that fits the authorized scope. Use `pisct:process` for noninteractive tests, builds, and subprocess-producing commands.

```sh
cargo fmt --all --check
cargo test --offline --locked --workspace
cargo clippy --offline --locked --workspace --all-targets -- -F unsafe-code -D warnings
cargo metadata --offline --locked --filter-platform aarch64-apple-darwin --format-version 1
checks/plugin-validation
cargo build --offline --locked -p pisct-cli
python3 -m unittest discover -s checks/tests
```

Keep dependencies locked and offline. Run `pisct --help` and family help for current CLI syntax. `pisct run` supervises finite external commands and Cargo-backed LOC analysis (`pisct run --timeout-seconds 900 -- pisct loc ...`); help, version, workspace administration, ledger commands, Markdown validation, host status, dashboard launch, commit validation, and self-management run directly. `pisct dashboard` launches another instance of the same executable and returns after it establishes an independent session; successful launch does not prove that a window rendered. `pisct dashboard --foreground` runs directly and stays attached until the native application closes.

Use `python checks/...` for Python entrypoints on Windows. The three CI and
release workflows are manual: Mac CI, Windows CI, and Release. Run them only on `main`
after merging; pushes and PRs do not start them. Pull requests run only the
hygiene checks in `.github/workflows/pr-hygiene.yml`. Preserve focused local regression
checks before merging. Each CI workflow validates its native platform without
building release packages or uploading artifacts. Release independently
packages both targets from current main and publishes their shared version tag
and archive/checksum pairs. It derives the version from the committed plugin
manifest. Each build job attests the build provenance of its package. Each
package reuses the executable of the latest release for its target when the
build inputs (`crates`, `Cargo.toml`, `Cargo.lock`, `.cargo`, `checks/release`,
`checks/release_lib`, and the Release workflow) are unchanged since that
release's tag and `gh attestation verify` shows that this Release workflow built
that package from the tagged commit on `main`; otherwise it builds the optimized
executable. See
[the release procedure](docs/how-to.md#validate-merged-changes-and-publish).
Changing workflows does not itself authorize dispatch or publication.
