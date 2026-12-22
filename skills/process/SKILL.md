---
name: process
description: Run an already-authorized noninteractive local command with bounded lifetime and owned subprocess cleanup on macOS, Linux, or Windows. Use for tests, builds, and subprocess-producing tools. Does not choose verification gates, authorize commands, operate product workflows, or clean up unrelated processes.
---

# Owned Command Execution

Preflight `pisct` through PATH: confirm the selected executable is not shadowed
by an alias, function, or earlier unrelated command. Check `pisct --version`
once; supported versions are `pisct 0.2.x`, `pisct 0.3.x`, `pisct 0.4.x`,
`pisct 0.5.x`, `pisct 0.6.x`, `pisct 0.7.x`, and `pisct 0.8.x`, where `x` is a nonnegative patch number.
Reuse that discovery/version evidence
while PATH and shell resolution remain unchanged; otherwise repeat preflight.
Invoke the checked command as
`pisct`, without requiring an absolute-path spelling. If it is
missing, incompatible, or not executable, report a CLI availability blocker
with the observed PATH/version problem. Do not acquire a replacement or fall back
to an unwrapped command merely to unblock execution. If CLI setup is already
explicitly approved, including in a plan, complete that separate setup without
asking again, then repeat discovery before using this skill.

On Windows, also read `pisct run --help` and require advertised Job Object
support. A compatible version string alone does not establish Windows
capability; an unsupported backend is a CLI availability blocker.

## Select Direct Or Supervised Invocation

Invoke ordinary `pisct` commands directly after preflight. This includes help,
version, commit validation, and the `workspace`, `ledger`, `markdown`, `host`, and
`self` families.
These commands own their completion and cleanup. Preserve their exact registry,
workspace, guard, input, and documented retry semantics;
an outer process supervisor adds no authority or recovery guarantee.

Use `pisct run` for `pisct loc` analysis, which may probe Cargo and Rust tooling;
help still runs directly. For example,
`pisct run --timeout-seconds 900 -- pisct loc . --group crate`. The wrapper owns
the analysis process and any probes in its process group or Windows jobs.

Use `pisct run` for an already-authorized finite test, build, or other external
tool that may create subprocesses and needs bounded owned cleanup. Never
wrap `pisct run` around itself. Wrapping an ordinary `pisct` command is reserved
for an explicit diagnostic timeout; it is not the default invocation, does not
change the inner command's recovery contract, and must preserve any input needed
for an unchanged retry.

`pisct dashboard` is an ordinary direct command that launches another instance of
the same executable and returns after it creates an independent session. That
acknowledgement does not prove the window rendered. Do not supervise a native
desktop application as a finite helper. `pisct dashboard --foreground` also runs
directly; it stays attached to its terminal until the native application closes.

## Run

1. Resolve the authorized command, repository working directory, and a realistic
   time limit from its owning task or repository guidance. This skill does not
   select test scope or increase authority.
2. Run one foreground wrapper, or one background wrapper as the waiting rule
   below allows, and retain its exact terminal/session handle:

   ```sh
   pisct run --timeout-seconds 900 -- cargo test --offline --locked -p package
   ```

   Replace the example command and limit with the authorized values. Pass
   arguments after `--`; no shell is implicit. Use a shell only when its complete
   command is authorized. On Windows, invoke batch scripts through an explicit
   `cmd.exe`, and scripts through their authorized interpreter. Environment,
   working directory, stdout, and stderr are inherited; stdin is closed. This is
   not an interactive/PTY wrapper.
3. Await the wrapper's final exit. To stop early on Unix, send INT or TERM to its
   exact owned session. On Windows, use Ctrl+C in its owned foreground console
   session or target Ctrl+Break to its exact owned console process group. Await
   completion; never broadcast a console event to unrelated sessions. Do not
   abandon the session, detach the command, or use a global process sweep. Avoid
   concurrent wrappers unless the repository's command policy permits that load.
4. Report the command result separately from cleanup. Exit 124 means timeout;
   125 means wrapper/ownership/cleanup failure; 2 means invalid invocation before
   spawn. Unix interruption uses 128 + signal; Windows console interruption uses
   130. Otherwise the child status is preserved, including the complete Windows
   32-bit value. A signed shell rendering can represent the same Windows bit
   pattern; do not truncate it to eight bits or treat completed status 259 as
   proof the command is still running.
   A child can itself return these codes: use the wrapper's stderr diagnostic to
   distinguish provenance. A cleanup failure blocks handoff, not a test assertion.

A wait for a file, a log line, or another process is a command too. Run it
through `pisct run --timeout-seconds N`, with the shell or interpreter the wait
needs as its authorized command, or report the check as outstanding instead.
Never run a bare `until`, `while`, or `sleep` loop, and never a keep-alive shell
such as `sleep N; echo tick`. Where the host notifies the session when a
background command exits, one long `pisct run` may run in the background instead
of the foreground; do not poll it or add waits and heartbeats around it.

## Boundary

On macOS/Linux, the wrapper retains the command's process-group identity until
TERM, grace, and KILL are complete; it then reaps the direct child and checks
group disappearance. Cleanup also runs after successful commands, timeout,
INT/TERM/HUP, and caller disappearance. Descendants that deliberately leave the
group, SIGKILL of the wrapper, and kernel-stuck processes need stronger OS
containment; do not claim Unix process groups contain them.

On Windows, a private kill-on-close lifetime job contains the wrapper before it
creates the command. The command starts suspended inside that inherited job,
joins a command job, and only then resumes. Job handles are noninheritable;
normal exit, timeout, console interruption, and caller disappearance terminate
the command job and verify owned descendants stopped. Incompatible surrounding
job restrictions fail closed without an uncontained retry. Windows cancellation
is immediate, without Unix TERM or a cooperative grace interval.

Abrupt Windows wrapper termination closes its lifetime job and tears down owned
descendants, including during suspended admission. A forcibly terminated wrapper
cannot report its own cleanup outcome: record the forced termination separately,
and use retained owned handles or another available completion observation before
claiming verified cleanup. Never infer success from a missing wrapper alone.

Default command timeout is 900 seconds (range 1–86400). Unix TERM grace is 2
seconds (range 0–30, `--grace-seconds`); Windows accepts that option but terminates
its job immediately. Cleanup has a further bounded deadline.

This is lifetime hygiene, not a sandbox or a process-count limiter. Unknown
interfering processes remain blockers, never kill targets. Long-running services
need their own explicit repository-owned shutdown policy.
