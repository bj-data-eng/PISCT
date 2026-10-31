# pisct-process

An agent-operated, noninteractive command wrapper for macOS, Linux, and Windows.
It owns one command's process group or Windows Job Objects and cleans it on every
handled exit path, including a successful command that leaves background
descendants. It is the process supervision library behind `pisct run`, not a
separate executable, resident service, or plane-controlled effect executor.
No dependency on any other PISCT crate, database, Git, MCP, network client, or
process-control helper executable. Windows uses safe APIs from `win-custody`,
`win32job`, and `sysinfo`. PISCT-owned Rust forbids unsafe code.

## Use and package

```sh
checks/build-cli
bin/pisct run --timeout-seconds 900 -- cargo test --offline --locked -p package
```

The packaging command runs from any directory, builds offline with locked
dependencies using the release-derived `native-release` profile, and copies the
native optimized, stripped executable into `bin/pisct`. Its replacement is atomic.
The isolated temporary Cargo target tree is removed after packaging; existing
workspace caches are untouched. The executable includes the dashboard library
and is generated and Git-ignored. Package it for the matching OS/architecture.
Explicit `bin/pisct self install` installs `pisct` into
`~/.local/bin`. The process skill owns installed-CLI discovery and supported-version
checks. Source packaging does not modify an installed plugin or global Codex
configuration. See the [CLI setup guide](../../docs/getting-started.md).

`run` requires `--` before the exact program/arguments and never invokes a shell
implicitly. It preserves argument bytes, the current directory, environment, and
stdout/stderr. Stdin is closed; interactive commands and detached services are
outside this interface. `--help` and `--version` never start a child.

| Option | Default | Accepted values |
| --- | ---: | --- |
| `--timeout-seconds` | 900 | canonical integer 1–86400 |
| `--grace-seconds` | 2 | canonical integer 0–30 |

Each option may occur once. After `--`, every argument belongs to the child.

## Ownership and cleanup

On macOS/Linux, one private owner retains an unreaped `std::process::Child` and
its process-group identity. Non-reaping `waitid` observes completion. The wrapper
monitors timeout, INT/TERM/HUP, and disappearance of its original caller. Every
handled terminal path sends TERM, allows the configured grace, then sends KILL while the group
identity is still pinned. Only then is the direct child reaped. No group signal
is sent after reaping; signal-zero observations conservatively check group
disappearance under a further cleanup deadline. A failed cleanup is not success.

Inherited output avoids capture buffers, reader tasks, and extra helper processes.
The wrapper does not scan command names or signal unrelated processes. Its caller
must retain and await the wrapper's own terminal/process handle.

| Result | Exit status |
| --- | --- |
| Command finished and cleanup completed | original status; Unix 128 + signal if signaled |
| Timeout with cleanup completed | 124 |
| Wrapper, ownership, caller-loss, or cleanup failure | 125 |
| Invalid CLI before spawn | 2 |
| Handled wrapper interruption | Unix 128 + signal; Windows 130 |

Wrapper failures also emit a `pisct run:` stderr diagnostic. Child exit codes
can collide with reserved statuses; this is a human/tool CLI, not an unambiguous
machine-readable outcome protocol. A command failure and cleanup failure are
different evidence; cleanup failure takes precedence over a successful command.

## Limits, not promises

Process groups contain descendants only while they retain membership. Deliberate
`setsid`/`setpgid` escape, SIGKILL of this wrapper, and indefinitely kernel-blocked
processes cannot be solved by this mechanism. macOS reparents orphan descendants
to its OS reaper; this wrapper can reap only its direct child. It waits for group
disappearance and reports failure if that cannot be confirmed, including orphan
zombies or an inconclusive reused group identity. It never kills a reused group.

On Windows, the wrapper enters a private kill-on-close lifetime job before
creating the command. The command inherits that job while it is created
suspended, then enters a second job before its original thread resumes. This
keeps the admission interval owned even if the wrapper is terminated. Both job
handles are noninheritable and neither job allows breakaway. An existing outer
job remains in the nested hierarchy; incompatible job restrictions reject the
command without an uncontained retry.

Normal command exit, timeout, console Ctrl+C/Ctrl+Break/close/logoff/shutdown,
and disappearance of the original caller terminate the command job. A retained
caller handle and creation-time check protect caller identity from PID reuse.
Cleanup waits up to five seconds for the lifetime job to contain only the wrapper,
including descendants in nested jobs. It reports 125 if cleanup cannot be
confirmed. Windows has no generic TERM equivalent, so termination is immediate
and `--grace-seconds` only affects Unix. Console interruption returns 130. Native
Windows command exit statuses retain their full 32-bit value, including 259.

The lifetime job's handle deliberately remains open until OS process teardown;
closing it at Rust scope exit would kill the wrapper before it returns its exit
status. Abrupt wrapper death also closes the handle and terminates its owned
descendants. This API belongs at a process entry point, once per wrapper process.
Existing unrelated processes never join either private job. Windows executable
lookup supports native `.exe` programs; batch files require explicit `cmd.exe`.

This tool bounds lifetime, not fan-out, CPU, memory, or total process count while
commands run. Repository test-concurrency policy still matters. It is not a
security boundary for hostile commands. Unsupported platforms reject `run`
before starting a process. The Windows accounting API uses a bounded enumeration
buffer; an inconclusive cleanup query fails conservatively instead of reporting
success.

## Verification

```sh
CARGO_INCREMENTAL=0 cargo test --offline --locked -p pisct-process -p pisct-cli
CARGO_INCREMENTAL=0 cargo clippy --offline --locked -p pisct-process -p pisct-cli --all-targets -- -F unsafe-code -D warnings
```

The unified CLI's real subprocess tests exercise owned descendants, including
redirected streams, normal/nonzero exit, timeout escalation, interruption, and
parent loss. Library unit tests retain the supervision and parsing contracts.
Linux claims require execution on Linux; local macOS validation alone is not Linux
execution evidence.
Windows tests additionally cover full-width exit statuses, nested wrappers,
caller loss, and kill-on-close after hard wrapper termination. macOS and Linux
acceptance still requires execution on those platforms.
