# Unified CLI validation

Validated on macOS Apple Silicon on 2026-09-06, against the implementation
starting at repository commit `2cd606b`. Linux-specific execution and actual
Codex hook trust/dispatch were not exercised. No real user installation,
configuration change, dependency download, or legacy compatibility suite ran.

## Reproducible focused checks

Bootstrap used the previously packaged process helper. After `checks/build-cli`
produced and validated the unified artifact, commands used its explicit local
path without installing it:

```sh
bin/pisct run --timeout-seconds 120 -- cargo fmt --all --check
CARGO_INCREMENTAL=0 bin/pisct run --timeout-seconds 240 -- \
  cargo test --offline --locked -p pisct-cli -p pisct-process -p pisct-commit
CARGO_INCREMENTAL=0 bin/pisct run --timeout-seconds 180 -- \
  cargo clippy --offline --locked -p pisct-cli -p pisct-process -p pisct-commit \
  --all-targets -- -F unsafe-code -D warnings
bin/pisct run --timeout-seconds 120 -- cargo tree --offline --locked -p pisct-cli -e normal
bin/pisct run --timeout-seconds 120 -- checks/plugin-validation
```

All passed. The process fixtures require permission to bind local test sockets;
the first sandbox-restricted attempt was rejected by the OS, not by a product
assertion. The authorized native rerun passed unchanged.

| Suite | Passing tests | Boundary exercised |
| --- | ---: | --- |
| Installer unit tests | 25 | Exact ownership, permissions, stable locking, interrupted transitions, rollback, strict records, bounded contention, collision preservation |
| Commit CLI | 15 | Independent grammar expectations, bounded regular files, UTF-8, unknown/native arguments, closed output, exit statuses |
| Discovery | 3 | Every help level, unified version, malformed/surplus command rejection |
| Installation journeys | 15 | Isolated homes/PATHs, real hook shell invocation, concurrent hooks, lost acknowledgement, uninstall/reinstall during supervision |
| Packaging | 5 | Structured build invocation, isolated storage, atomic artifact replacement, failure/signal cleanup, unsafe destinations |
| Process CLI | 13 | Native argv, closed stdin, signals, timeout, parent loss, descendant cleanup, unrelated-process preservation |
| Commit library | 12 | Existing pure grammar and typed diagnostics unchanged |
| Process library | 6 | Option bounds and existing cleanup semantics |
| Commit doctests | 2 | Public success and compile-failure contracts |

The separately marked process fixture is invoked as a child by the process CLI
tests; its ignored standalone test marker does not skip those journeys. No test
asserts native Linux behavior from this macOS run.

Regression-first checks exposed installer stub behavior, recovery that forgot
ownership before a previously failed directory sync, and root-owned nonsticky
writable ancestors. Each failed for the intended reason before its fix. Recovery
now syncs before forgetting identities; traversal permits writable ancestors
only when root-owned and sticky, and HOME itself must remain controlled.

## Packaging, dependencies, and hook contract

The real locked/offline native build produced a stripped arm64 Mach-O executable
at `bin/pisct`: 643,664 bytes, reporting exactly `pisct 0.1.0`. Packaging removed
its own 80.9 MiB temporary Cargo target. The artifact is Git-ignored, not a release
asset or an installation. The old generated skill-local helpers were removed.

The CLI depends only on the two helper libraries, Rustix, Serde/JSON, and SHA-2
plus their locked transitive dependencies. Cargo metadata shows one `pisct`
executable and library-only helper packages. No registry package or checksum
changed in Cargo.lock. The grammar library and process-supervision implementation
are byte-identical to the baseline; there is no dependency on the root plane,
host, database, MCP, or dashboard.

Platform validation passed for the plugin and all 21 skills. The changed commit
reference and process handoff resolve directly. Current distribution routes no
longer reference the deleted helper executables or packaging commands; historical
audit records were preserved.

The [Codex hook contract](https://learn.chatgpt.com/docs/hooks) was checked for
default `hooks/hooks.json` discovery, `PLUGIN_ROOT`, explicit trust, the
`SessionStart` matcher, and timeout units. The fixture parses the distributed
JSON and executes its actual command with a spaced plugin root, isolated HOME,
and a separate working directory. Repeat and four-concurrent-hook cases pass.
This proves the declared shell/CLI behavior, not installation into Codex or a
new uninstall event. Removal instructions therefore require disabling/removing
the plugin before explicit CLI uninstall.

A separate real-binary fixture installed the 3,179,848-byte debug executable,
started that installed command as a supervisor, then installed the 643,664-byte
optimized bundle over the same managed pathname. The inode and content changed;
the existing supervisor remained alive. Uninstall then removed the new executable
and receipt without stopping that supervisor. An explicit fixture release
produced the required child exit 37; the supervisor was reaped and the outer
wrapper completed successfully. Only the stable installation lock remained.
This exercised actual differing executable bytes, not only synthetic receipt
state or a same-byte reinstall.

## Independent source-skill forward validation

An agent that did not author the source skill changes read only their entrypoints
and direct convention reference before exercising isolated fixture decisions.

| Scenario | Evidence and outcome |
| --- | --- |
| Supported PATH executable | Actual absolute resolution, `pisct 0.1.0`, and authorized wrapped command succeeded |
| Missing or non-executable CLI | Discovery failed; no command or installation attempted |
| Incompatible CLI | Mock `pisct 0.2.0` blocked before its command branch |
| Shell function shadow | PATH executable selected; function was not invoked |
| Valid/invalid proposals | Valid returned 0; malformed subject returned 1; no message-only commit inferred |
| Actual Git readback | Isolated Git commit proposal and exact readback validated; byte comparison passed |
| Timeout | Native exit 124 and owned-group cleanup diagnostic |
| Child exit 125 | Preserved child status without misreporting a wrapper cleanup failure |
| Cleanup failure | Simulated cleanup-unconfirmed diagnostic produces blocked handoff; no real native cleanup failure was induced |
| Diagnosis-only request | Instruction analysis preserves read-only authority; no staging, commit, installation, or product mutation inferred |

No actionable instruction defect was found. The real PATH lacks `pisct`, so
ordinary skill use correctly remains blocked until separately authorized
installation; this implementation's explicit bootstrap is not a skill fallback.
All fixture wrappers completed. Findings above distinguish executed behavior
from simulated failures and instruction analysis rather than claiming proof of
arbitrary agent behavior.

## Remaining limits

The installer detects redirects and external replacements but does not isolate
hostile same-user filesystem races. A hard kill before the first durable receipt
can leave an unrecorded temporary; recovery preserves unknown files. The process
wrapper is unchanged lifetime hygiene, not a sandbox or process-count limiter.
Publication, installation, release distribution, and root cutover remain separate.
