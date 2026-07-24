---
name: history-import
description: Use for retrospective Surgeist repository-history migration or reconciliation through preview_repository_history_import and apply_repository_history_import. Imports a complete path-addressed hierarchy, revisions, dependencies, task state, and Git attributions atomically without loading live scheduling, review, publication, or root-integration procedure.
---

# Repository History Import

Import historical coordination state with one read-only preview and one
cursor-bound atomic apply. This skill owns retrospective migration only. Use
`$surgeist-agent:coordination` for ordinary live hierarchy, queue, check-in,
task-state, attribution-correction, handoff, or dashboard operations.

## Boundaries

- Only the active coordinator writes. Workers and reviewers return evidence.
- Use MCP tools exclusively. Never read or edit the local Turso file.
- Keep `workspace_id` explicit. Discover candidates with `get_workspaces` and
  confirm the exact target with `get_workspace_cursor`; never infer it from a
  repository path. A new workspace needs an initial live `create_project` write
  through `$surgeist-agent:coordination` before it can be an import target.
- Git remains authoritative for commits and topology. Import verification is
  local and performs no fetch.
- Plans and specifications remain semantic authority. Import recreates an
  execution index, not historical intent.
- Do not synthesize check-ins, blockers, completion events, or historical event
  timestamps. One apply emits one truthful import event.

## Canonical Addressing

Use only complete paths:

```text
P01
P01/I01
P01/I01/S01
P01/I01/S01/C01
P01/I01/S01/C01/T01
P01/V01
P01/I01/V01
```

Numeric components are ordinals, use at least two digits, and may contain gaps.
Revisions use a terminal `V` component under a project or initiative. Never
carry an internal hierarchy ID, partial code, `@` selector, or generic selector.

## Build The Manifest

Read tools return compact summaries by default. Request `format: "json"` only
when a required field is absent from the summary, never merely for convenience.
Use `get_work_queue` at the smallest complete scope with
`include_archived: true` to capture current paths, titles, archival state,
revision artifacts and bindings, task state and dependencies, and registered
repositories. Queue summaries intentionally omit direct Git arrays, so request
queue JSON when direct Git attributions are required to author or reconcile the
manifest. A cursor-only read is insufficient.

Set `format_version` to `3`; no other format is accepted. Every authored object
rejects unknown fields. Declare the complete desired hierarchy in deterministic
order with these fields:

```text
manifest: format_version, projects, git_commits
project: action, current_path, path, title, repository, archived,
         spec_revisions, initiatives
initiative: action, current_path, path, title, archived, spec_revisions, sequences
revision: action, revision_path, artifact_uri, artifact_digest
sequence: action, current_path, path, title, spec_revision_path, archived, cycles
cycle: action, current_path, path, title, spec_revision_path, archived, tasks
task: action, current_path, path, title, state, archived, depends_on
git_commit: action, target_path, repository, commit_sha
```

- `create`: omit `current_path`; require absence and create the desired `path`.
- `match`: provide `current_path`; require exact equality with declared fields.
- `update`: provide `current_path`; replace declared mutable fields with the
  desired `path` and fields.
- Specification revisions support `create` or `match`; they are immutable.
  Their artifact digest is `sha256:` plus 64 lowercase hexadecimal digits.
- Git attributions support `create` or `match`; correct live mistakes later
  with `supersede_git_commit`.
- Imported task state is only `pending` or `completed`.
- Every dependency is a complete task path in the same cycle; the graph must be
  acyclic.
- Omission never deletes an existing entity or attribution.

For one manifest that moves a parent, every descendant `current_path` names its
pre-import path. Desired entity paths, revision bindings, dependencies, and Git
targets name the final hierarchy after all declared moves.

Use full 40- or 64-character commit IDs and the exact repository path registered
to the target project. Resolve ambiguous history in Git or the durable plans
before preview; do not ask the importer to guess. Never author timestamp or
generic source metadata.

## Preview

Call `preview_repository_history_import` with the explicit workspace and complete
manifest. Its summary returns the required cursor-bound digest, deterministic
path-only operation plan, and effect counts needed for the apply decision.
Request preview JSON only when a required typed field is absent from that
summary. Every Git operation
contains required signed Unix epoch milliseconds derived by Git:

- `git_author_time_ms` is the commit author-header time.
- `git_committer_time_ms` is the commit committer-header time.

Neither is import time. Event `observed_at_ms` is the server time when apply
records the event. Preview performs one bounded local Git verification process
per repository.

Inspect every operation and effect. It must express the intended creates,
reuses, updates, dependencies, task states, and Git targets. A rejected preview
is a visible `repository_history_import_rejected` tool error whose
`details.issues` entries identify stable codes, manifest locations, and
repairable messages. Repair the manifest and preview again; do not apply a
partially accepted interpretation.

## Apply

Call `apply_repository_history_import` with:

- the unchanged manifest and explicit workspace;
- the preview's `based_on_workspace_sequence` and `preview_digest`;
- one new workspace-scoped `command_id`;
- `actor_workspace_id` only when the stable source crate/workspace differs from
  the target workspace.

Apply binds the unchanged format `3` manifest to both the exact
`based_on_workspace_sequence` and `preview_digest`. It resolves the manifest and
local Git objects again inside one transaction. Success appends one event with
the resolved Git timestamps and commits the entire projection change. Replay
uses that event without Git or the authored manifest. Any failure writes neither
a partial event nor partial projection.

On a stale cursor or digest mismatch, discard the preview, reread current state,
reconcile the manifest, and apply a fresh preview with a new command ID. Reuse a
command ID only for a byte-identical retry after an uncertain transport result.
The identical retry returns the original event, timestamps, digest, and cursor
without consulting Git, even if the repository was removed or the workspace
cursor advanced. Any differing payload under that command ID conflicts before
Git or writes. Treat protocol errors as internal server failures and stop with
exact evidence.

## Verify

After apply:

1. Read the scoped `get_work_queue` summary and confirm final paths, revision
   bindings, task states, and dependencies. Request queue JSON only to verify
   required `direct_git_commits`.
2. Read `get_review_commits` at representative task, cycle, and project scopes
   and confirm recursive aggregation without duplicate ancestor attribution.
3. Read `get_timeline` and confirm one import event at the returned cursor.
4. Resolve returned SHAs in Git. Projection attribution is an index, never proof
   of object existence, ancestry, or range.
