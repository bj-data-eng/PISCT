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
