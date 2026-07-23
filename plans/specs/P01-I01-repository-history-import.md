# I01 Repository History Import And Coordination Ergonomics

- Status: draft
- Workspace: `surgeist-agent`
- Project: `P01` Surgeist Agent
- Initiative: `P01/I01`
- Owning repository: `surgeist-agent`

## Outcome

An agent can represent retrospective repository history with one read-only MCP
preview and one cursor-bound atomic apply. The operation imports hierarchy,
specification revisions, task dependencies, task state, and Git attribution
without fabricating historical check-ins, blockers, completions, or timestamps.

The same API provides compact workspace discovery and cursor reads, one
canonical hierarchy notation, explicit direct-versus-recursive Git responses,
and structured visible tool errors.

## Evidence

A realistic backfill of 164 commits exposed these costs:

- 164 individual mutations, each surrounded by projection reads;
- synthetic task lifecycle events describing import time instead of execution;
- full hierarchy reads when only the cursor was needed;
- inferred rather than discovered workspace identity;
- manually carried internal identifiers;
- no transaction protecting the complete backfill;
- unclear direct versus recursively aggregated Git responses.

Normal live coordination scored 7.5/10, retrospective migration 4/10, and the
conceptual model 8.5/10. The import front door must improve migration without
weakening live coordination discipline.

## Boundaries

- Local Turso storage only. No cloud URL, synchronization, token, or upload.
- Git remains authoritative for object existence, ancestry, ranges, and diffs.
- Plans and specifications remain authoritative for semantic intent.
- The target workspace is always explicit. No repository or workspace inference.
- Preview performs no write. Apply commits one event and the entire projection
  change in one transaction.
- No Git history rewrite, hook, CI, release, or SemVer behavior.
- No implicit deletion of entities or attributions absent from the manifest.

## Canonical Paths

Every public hierarchy field uses one complete path:

```text
P01
P01/I01
P01/I01/S01
P01/I01/S01/C01
P01/I01/S01/C01/T01
```

Specification revisions append a terminal version component and may be owned
only by a project or initiative:

```text
P01/V01
P01/I01/V01
```

Each numeric component is its ordinal. Components use at least two digits,
canonical leading zeroes, and a value from 1 through 1,000,000. Gaps are valid.
An entity may move only to an unused path of the same kind under the same
parent. Siblings are not renumbered.

The store validates paths and converts them to hidden stable identities. Those
identities never appear in MCP hierarchy inputs, outputs, plans, or errors.

## Preview

`preview_repository_history_import` accepts an explicit `workspace_id` and one
complete `AuthoredRepositoryHistoryImport` manifest.

A successful preview returns:

- `workspace_id` and `based_on_workspace_sequence`;
- required `preview_digest`;
- a required deterministic path-only operation plan;
- exact create, reuse, and update effect counts.

A rejected preview returns an MCP tool error:

```text
code: repository_history_import_rejected
retryable: false
details.issues: <complete deterministic issue list>
```

Each issue has a stable code, manifest location, and repairable message.
Protocol errors are reserved for internal or framework failure.

## Apply

`apply_repository_history_import` accepts:

- the same explicit target workspace and original manifest;
- optional `actor_workspace_id` under normal provenance rules;
- a unique workspace-scoped `command_id`;
- `expected_workspace_sequence` equal to the preview cursor;
- the exact `preview_digest`.

Apply resolves and validates the manifest again inside the write transaction.
The cursor, normalized manifest, resolution, and digest must still match. One
successful apply emits one truthful `repository_history_imported` event and
advances the workspace cursor once. A failed apply writes nothing.

## Manifest

The format version is `2`. Ordered arrays define projects, initiatives,
sequences, cycles, tasks, revisions, dependencies, and current Git
attributions. Map iteration order never affects validation, digest bytes, or
application order.

Each entity declares one action:

- `create` omits `current_path`, requires the desired `path` to be absent, and
  creates the declared value;
- `match` requires `current_path` and requires its current facts to equal the
  desired `path` and fields;
- `update` requires `current_path` and replaces mutable facts with the desired
  `path` and fields.

There is no implicit upsert. An absent match, present create, wrong parent, or
occupied desired path is rejected.

Imported task state is only `pending` or `completed`. Checked-in and blocked
state require live coordinator transitions. Every task dependency is a complete
task path in the same cycle. Dependency graphs must be acyclic.

## Validation

Preview collects independent issues in deterministic manifest order when an
invalid predecessor does not prevent further proof. It validates:

- workspace existence and exact path resolution;
- path kind, parentage, ordinal, action preconditions, and archival state;
- revision ownership and exact sequence/cycle binding;
- same-cycle dependency existence and acyclicity;
- repository registration, local availability, and project ownership;
- canonical full 40- or 64-character Git object IDs;
- commit existence and type with one bounded local batch query per repository;
- uniqueness of current workspace, repository, and object attribution;
- conflicts with the current projection.

Git verification performs no fetch. Apply repeats every check that can change
after preview.

## Digest And Replay

The SHA-256 preview digest covers a digest format version, workspace and cursor,
the normalized manifest, hidden resolution identities, canonical public paths,
registered repositories, verified full commit IDs, and the deterministic effect
plan. Serialization is independent of debug output, hash-map order, locale, and
platform path separators.

The import event contains the normalized resolved data required for replay.
Projection replay reconstructs hierarchy, revisions, dependencies, imported
state, and current Git attribution without consulting Git or the source
manifest.

## Cursor And Idempotency

`list_workspaces` discovers workspace IDs and compact project metadata.
`get_workspace_cursor` returns one workspace and cursor without hierarchy data.

The preview cursor is the decision boundary for one atomic import. A stale
cursor or changed digest requires a fresh preview and a new apply command ID.
An uncertain retry may reuse the same command ID only with byte-identical
normalized input and returns the original immutable event and cursor.

## Git Responses

`get_work_queue` exposes only `direct_git_commits` at each hierarchy level.
Descendant commits are not duplicated into ancestors.

`get_review_commits` exposes `recursive_git_commits` for the requested entity
and all descendants in its review scope. Each attribution retains its canonical
target path, repository, recording workspace, and ledger sequence.

## Error Contract

Expected domain failures are MCP tool errors with required `code`, `message`,
`retryable`, and `details`. Stable codes distinguish invalid input, unknown
workspace or path, stale cursor, action conflict, revision or dependency error,
repository or Git-object error, duplicate attribution, digest mismatch,
idempotency conflict, and local write contention.

Only stale state, contention, or another explicitly recoverable condition is
marked retryable. A protocol error means internal corruption, serialization,
schema, clock, or framework failure.

## Acceptance

1. A manifest representing at least 164 commits is previewed once and applied
   once.
2. Valid apply creates or matches the complete hierarchy, revisions,
   dependencies, imported state, and Git attribution without synthetic task
   lifecycle events.
3. Invalid paths, dependencies, revisions, repositories, states, or Git objects
   produce a visible structured tool error and no write.
4. Cursor, digest, interruption, and injected projection failures cannot leave a
   partial event or projection.
5. Replay produces the same logical projection without Git or the manifest.
6. Forward same-cycle dependencies work during cycle creation; cross-cycle
   dependencies fail in live writes, imports, schema enforcement, and integrity
   audit.
7. MCP schemas expose canonical paths and no hidden hierarchy identity, generic
   selection field, raw event payload, or subject-ID field.
8. Queue responses are direct and review responses are recursively inclusive.
9. Workspace and cursor reads remain compact.
10. Existing live coordination, concurrency, audit, and local-only invariants
    continue to pass.

## Named Verification

- canonical entity and terminal revision path parsing;
- path-only MCP input/output schema inspection;
- visible structured invalid-input, stale-cursor, and preview-rejection errors;
- forward same-cycle dependency creation;
- cross-cycle dependency normalization, schema, and audit rejection;
- deterministic issue ordering and preview digest binding;
- full local Git commit-object verification without fetch;
- atomic rollback at injected projection failure;
- idempotent retry and stale/digest rejection;
- ledger replay without Git;
- direct queue and recursive review attribution;
- 17 concurrent writers retained;
- end-to-end import of at least 164 commits.

## Selected Design

Separate preview and apply calls make the reviewed value explicit without a
mutable server-side cache. Supplying the original manifest again lets apply
prove exact cursor and digest agreement inside its transaction. A single
`dry_run` mutation and a Git-only reconciliation command cannot establish the
same complete hierarchy and attribution state atomically.
