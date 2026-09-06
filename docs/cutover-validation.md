# Cutover acceptance record

This record describes the 0.10.0 source cutover on Apple Silicon macOS. It is
separate from historical skill/topology audits. A passing fixture is not a
claim that installation or publication happened on a user's machine.

## Source and kernel evidence

The root is a virtual workspace containing fourteen independent packages.
Native-filtered locked Cargo metadata contains no legacy `pisct` root package.
The retired implementation, its browser assets, raw fixture suites, old plans,
and `no-mcp/` are absent. Existing history and upstream Lemmalog notices remain.

Commands were run through the existing `pisct run` executable, with offline,
locked Cargo, `CARGO_INCREMENTAL=0`, two build jobs, and bounded test concurrency:

- `cargo test --offline --locked --workspace` passed.
- Final affected `pisct-host` and `pisct-dashboard` suites passed after the
  startup refinements.
- `cargo fmt --all --check` passed.
- Workspace/all-targets Clippy passed with `-F unsafe-code -D warnings`.
- Core and ledger also checked with `--no-default-features`.
- Structured plugin validation and platform validation of all bundled skills
  passed. Native helper behavior is tested separately from configuration.

An independent direct-route audit found all source-skill references and aliases
resolvable; two stale CLI setup anchors in crate READMEs were corrected.

Startup tests cover explicit/environment/platform state selection, malformed
arguments, missing default directories, redirected paths, private directory
creation races, and attach-only waiting before a host creates its directory.
The existing opt-in light/dark document, graph, and ledger visual fixtures passed
on the Apple M3 Metal backend without changing raster baselines. This does not
replace the packaged native-window smoke check.

## Packaging and installation evidence

The combined Python suite completed 51 tests successfully, with the two
environment-selected packaged-binary journeys explicitly skipped in that run.
Those two also passed separately against development binaries.

`checks/tests/test_release.py` uses isolated repositories and fake Cargo/GitHub
commands. It proves exact source/tag/asset handling, independently versioned
components, offline build arguments, cleanup, draft recovery, and refusal to
repair or overwrite a conflicting published release. It creates no real
GitHub release.

`checks/tests/test_install_codex.py` uses isolated homes and a fake Codex CLI.
It covers creation/update, spaced paths, archive and architecture rejection,
collisions, interruption, exact retry, and preservation of unrelated data and
configuration. Installer bookkeeping is separate from XDG database storage.
Exact successful readback avoids reinstalling after a lost acknowledgement;
the fake does not hide duplicate-add failures.

`checks/tests/test_packaged_application.py` is an independent raw-JSON client.
It imports no Rust DTOs and obtains mutation guards from public responses. Its
two journeys cover six tools/23 operations, planning review and confirmation,
ledger updates/readback, leader/follower parity, restart, repository attachment,
and deterministic generation. Development-binary characterization passed.

Run the same journeys against an extracted optimized archive:

```sh
PISCT_TEST_PACKAGE=/absolute/extracted/package \
  pisct run --timeout-seconds 120 -- python3 -m unittest discover \
  -s checks/tests -p test_packaged_application.py
```

Without `PISCT_TEST_PACKAGE`, these two tests explicitly skip. The normal release
script separately runs packaged help/version, discovery, and inspection checks
from the staged package without Cargo or source-tree access by those binaries.

## Release preconditions and deferred observations

The initial local preflight was blocked by a broad dependency-license collector.
The user-approved attribution workflow supersedes that design: ordinary source
`NOTICE.md` links to tracked `licenses/` material for the explicitly scoped
immediate dependencies, and release assembly copies both unchanged. The collector
and supplemental provenance manifest have been removed. Existing local source
supplies the license files except for four expressly authorized upstream text
downloads for egui, egui_graphs, and RMCP. No software or dependencies were
downloaded. PISCT's license and the independently retained Lemmalog adaptation
notice/license remain packaged. A complete transitive license audit is outside
this inventory's scope.

Attribution follow-up validation: all 22 source skills and structured plugin
checks passed. Independent create/normalize/check fixtures preserved exact license
text, distinct copyrights and versions, dual alternatives, read-only behavior,
and working repository/package links. PISCT's 40 local notice links resolve; its
39 accompanying files total 194,046 bytes. The Python checks ran 49 tests: 47
passed and the two optimized-package journeys remained explicitly skipped without
their package input. No Rust rebuild was needed for this change.
The Rustix LLVM-exception license retains its upstream trailing blank line;
that one whitespace diagnostic is preserved intentionally for byte fidelity.

A local cutover is permitted only after the actual optimized archive passes
validation. That one-time procedure removes the exact old database without
backup/migration, stops only proven legacy owners, removes the old personal
plugin and Surgeist guidance, and installs the new dedicated marketplace.
Normal installer updates do not perform this destructive cleanup.

Actual archive sizes, native-window behavior, and Codex installation readback
are recorded when the package is executed. Post-restart in-app tool discovery
requires the user to restart Codex. GitHub publication remains a separate explicit
`checks/release --publish` invocation; implementing this cutover does not authorize
an automatic push or release.
