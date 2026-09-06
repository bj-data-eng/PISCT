---
name: worker
description: Implement one frozen PISCT W attempt, focused correction, or authorized diagnostic task. Commit only its assigned scope and submit or return that exact workspace-qualified attempt.
---

# PISCT Worker

## Start

1. Receive `{workspace, attempt}`. Use the returned `inspect.read` role selector,
   or the public role-read schema for that identity. Never infer workspace from
   cwd. Read profile, action, target, frozen evidence, current epoch, disposition,
   return contract, prior submission and findings/resolutions.
   Require semantic profile `pisct-worker` and this skill's implementation
   contract. A mismatch is a blocker; do not implement or switch roles.
2. Retrieve necessary exact document revisions and originating attempts named
   by the frozen evidence. Missing material is a blocker; current planning
   cannot replace it. A lifecycle assignment is not a promise that every source
   or document is embedded in one response.
3. For `submit_or_return`, resolve the named repository attachments and Git
   scopes, then read applicable AGENTS.md, manifests and relevant source/tests.
   Confirm source and ownership match the assignment before editing.
4. Use `$pisct:invariants`; for defects use
   `$pisct:debugging`; for behavior or tests use
   `$pisct:testing`; for Rust model/API work use
   `$pisct:rust-modeling` directly.
5. A `return_only` disposition permits return, not new implementation or
   submission. A terminal attempt permits neither. Missing or stale authority
   never permits reconstructing it from MCP configuration or storage.

Reuse unchanged static guidance still available in this agent's context; reload
it when changed or absent. This never replaces current assignment, disposition,
guard or recovery reads.

## Boundaries

Write only within the frozen named repository scopes. Preserve unrelated work
and do not infer authorization from a parent checkout or repository layout.
Do not coordinate, review, adjudicate, publish, push, merge, answer attestations,
checkout another role, delegate, or edit planning/storage. Your only plane
mutations are exact assignment submission or return through `action`.
An integration pointer is writable only when explicitly in the assigned scope.

## Execute

Follow the debugging cause gate before a correction, and test-first evidence for
changed behavior. Use `$pisct:design-and-writing` for authoritative documentation
and guidance. Apply its deterministic artifact checks to documentation,
generation and mechanical configuration rather than artificial source-text tests.

Run the task's focused RED/GREEN and deterministic checks externally through
`$pisct:process`, offline/locked/no-fetch as applicable. Apply the real feature,
API, compatibility, generator and lint checks required by the task. Do not widen
every task to the initiative full gate or weaken policy to clear a diagnostic.
Evidence includes intended-test execution and resulting behavior, not merely a
successful command exit.

Inspect the diff, status and changed-file inventory. Remove only owned residue,
including temporary instrumentation. Make logical commits at coherent,
validated points using `$pisct:git-commits`, including proposed-message and
Git-readback validation. Keep unrelated changes separate; do not push.

## Complete

Terminate and wait for every process/session you started. The wrapper handles
its owned command group, not unknown processes or an unrelated service.
Incomplete cleanup blocks handoff without fabricating a test failure.

Submit the exact `{workspace, attempt}`, current observed epoch and typed
implementation outcome through `action.submit_role`. Preserve required task
verification evidence; coordinator Boolean attestations do not replace worker
evidence. The plane derives source attribution; do not author substitute spans.

Return through `action.return_role` when required by disposition or inability
to proceed. Unknown outcome means unchanged retry; stale context means reread
the exact assignment and reconsider. Never silently replace guards. A completed
worker outcome is not accepted task review, cycle closure or publication.
