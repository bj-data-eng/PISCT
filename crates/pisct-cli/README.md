# PISCT CLI

One native process provides agent-operated local engineering commands:

```sh
pisct --help
pisct run --timeout-seconds 900 -- cargo test --offline --locked -p package
pisct commit validate --file message.txt
```

The CLI owns command discovery and terminal/file adapters. `pisct-process`
owns synchronous supervision and cleanup; `pisct-commit` owns pure syntax
validation. No extra wrapper process, coordination service, Git inspection,
database, or network connection is involved.

Run preserves native arguments, child status, parent-loss cleanup, and the
existing timeout/signal policy. It closes child stdin and adds no implicit shell.
It is process hygiene, not a sandbox: intentional process-group escapes,
SIGKILL of the wrapper, and kernel-stuck processes require stronger containment.
Use `pisct run --help` for bounds and exit codes.

Commit validation reads a bounded regular UTF-8 file without modifying it.
Exit 0 means valid, 1 syntax-invalid, and 2 invocation/I/O/encoding/output
failure. It does not create a commit or establish semantic truth.

Version 0.1.0 supports macOS/Linux. Native platform claims require execution on
that platform. All implementation code forbids unsafe Rust.

## User-local installation

`pisct self install` copies its running executable directly to
`~/.local/bin/pisct`. The bundled SessionStart hook uses `self install --hook`:
unchanged healthy installations are quiet; missing/shadowed PATH entries are
actionable warnings, not permission to edit shell profiles. Installation uses
no network, extra executable, symlink, or version directory.

The private installer validates an absolute HOME anchor and controlled paths,
then serializes operations through a stable lock under
`${XDG_STATE_HOME:-$HOME/.local/state}/pisct`. XDG_STATE_HOME must be absolute or
empty. A bounded ownership record binds file identity and content; an unknown,
modified, linked, or externally replaced executable is preserved, not adopted.
Matching bytes are a no-op; replacement uses a flushed same-directory temporary
and atomic rename. Current and pending identities allow an unchanged retry to
reconcile interruption before or after replacement. Failures after replacement
or acknowledgement can mean the operation completed; diagnostics say to retry
unchanged, not to overwrite or repair ownership metadata manually.

`pisct self uninstall` removes only the managed executable and receipt. Repeating
it is safe; the small stable lock remains to preserve concurrent ownership.
Remove or disable the plugin first, otherwise a later trusted session hook can
reinstall the CLI. No documented plugin-uninstall hook is available.

Ordinary errors clean exact staged files; a hard kill before the first durable
ownership record can leave an unrecorded temporary that automatic recovery
preserves. The installer is not a sandbox against hostile same-user filesystem
races. It never signals existing processes; an already-running executable keeps
its own lifetime and supervision obligations through replacement or removal.

Installation/removal return 0 on success and 1 on failure. Malformed commands and
help-output failures return 2. All output is line-safe; the helpers' existing
process/commit status conventions remain independent.

See [validation evidence](VALIDATION.md) for the tested native platform,
isolated hook/update/removal journeys, source-skill checks, and remaining limits.
