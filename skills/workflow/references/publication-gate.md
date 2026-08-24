# PISCT Landing And Publication Gate

Load this reference only when preparing, executing, reconciling, or proving an
authorized publication.

A clean boundary is not published until all of these hold:

1. the accepted Git span is valid from the frozen base and contains only
   authorized paths;
2. required checks pass at the exact landing candidate;
3. local authority `main` is reconciled without dropping, squashing, reordering,
   or rewriting reviewed work;
4. every conflict or source change is treated as new implementation and receives
   each invalidated review;
5. `coordinator_publish` receives a caller-supplied single-use attestation for
   the exact project path, publication kind and target, reviewed snapshot,
   expected `HEAD`, and prepared operation digest;
6. publication uses fixed canonical Git operations, never an agent-authored
   shell or arbitrary Git command;
7. the push does not rewrite history; and
8. remote `main` is read back and proves the expected candidate is published and
   fetchable.

Implementation and coordinator authority never imply publication authority.
Missing, mismatched, used, cancelled, or superseded attestation fails closed.
Interrupted Git operations remain journaled and must reconcile idempotently
before another mutation.

Temporary branches, worktrees, safety refs, and provenance refs are resources,
not semantic identity. Remove only coordinator-created resources after proving
they contain no unique work and are no longer needed.

After successful cycle publication and remote readback, confirm every owned
process is closed, resolve the affected Rust authority root from current
repository evidence, run `cargo clean` there, and record that cleanup in the
handoff. A cleanup failure preserves publication but blocks the next transition;
retry or return its exact blocker without rewriting published history. Cleanup
is not correctness evidence and never substitutes for testing, review, or
publication readback. For a non-Rust authority, use only an equivalent cleanup
command documented by that repository; otherwise record process closure and no
artifact cleanup command.
