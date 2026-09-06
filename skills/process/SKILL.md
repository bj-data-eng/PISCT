---
name: process
description: Run an already-authorized noninteractive local command with bounded lifetime and cleanup of its owned process group. Use for tests, builds, and subprocess-producing tools on macOS/Linux. Does not choose verification gates, authorize commands, operate the coordination plane, or clean up unrelated processes.
---

# Owned Command Execution

Preflight `pisct` through PATH: confirm the selected executable is not shadowed
by an alias, function, or earlier unrelated command. Check `pisct --version`
once; the supported output is `pisct 0.1.x`, where `x` is a nonnegative patch
number. Reuse that discovery/version evidence while PATH and shell resolution
remain unchanged; otherwise repeat preflight. Invoke the checked command as
`pisct`, without requiring an absolute-path spelling. If it is
missing, incompatible, or not executable, report a CLI availability blocker
with the observed PATH/version problem. Do not acquire a replacement or fall back
to an unwrapped command merely to unblock execution. If CLI setup is already
explicitly approved, including in a plan, complete that separate setup without
asking again, then repeat discovery before using this skill.

## Run

1. Resolve the authorized command, repository working directory, and a realistic
   time limit from its owning task or repository guidance. This skill does not
   select test scope or increase authority.
2. Run one foreground wrapper and retain its exact terminal/session handle:

   ```sh
   pisct run --timeout-seconds 900 -- cargo test --offline --locked -p package
   ```

   Replace the example command and limit with the authorized values. Pass
   arguments after `--`; no shell is implicit. Use a shell only when its complete
   command is authorized. Environment, working directory, stdout, and stderr are
   inherited; stdin is closed. This is not an interactive/PTY wrapper.
3. Await the wrapper's final exit. To stop early, send INT or TERM to its exact
   owned session and await completion. Do not abandon the session, detach the
   command, or use a global process sweep. Avoid concurrent wrappers unless the
   repository's command policy permits that load.
4. Report the command result separately from cleanup. Exit 124 means timeout;
   125 means wrapper/ownership/cleanup failure; 2 means invalid invocation before
   spawn; interruption uses 128 + signal. Otherwise the child status is preserved.
   A child can itself return these codes: use the wrapper's stderr diagnostic to
   distinguish provenance. A cleanup failure blocks handoff, not a test assertion.

## Boundary

The wrapper retains the command's process-group identity until TERM, grace, and
KILL are complete; it then reaps the direct child and checks group disappearance.
Cleanup also runs after successful commands, timeout, INT/TERM/HUP, and caller
disappearance. Default command timeout is 900 seconds (range 1–86400); TERM grace
is 2 seconds (range 0–30, `--grace-seconds`). Cleanup has a further bounded deadline.

This is lifetime hygiene, not a sandbox or a process-count limiter. Descendants
that deliberately leave the group, SIGKILL of the wrapper, and kernel-stuck
processes need stronger OS containment; do not claim this tool contains them.
Windows is unsupported and fails before spawn. Unknown interfering processes
remain blockers, never kill targets. Long-running services need their own explicit
repository-owned shutdown policy.
