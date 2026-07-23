# I01 Repository History Import And Effective MCP Contracts

- Workspace: `surgeist-agent`
- Project: `P01` Surgeist Agent
- Initiative: `P01/I01`
- Owning repository: `surgeist-agent`

## I01-O1 Outcome

An agent using the installed plugin in Codex can author, preview, and atomically
apply a retrospective repository-history manifest without inspecting Rust source.
The operation imports hierarchy, immutable specification revisions, task
dependencies, task state, and current Git attribution without fabricating
historical task transitions or event timestamps.

Every MCP input and output schema presented by `tools/list` is self-contained.
Nested objects, arrays, and enums remain concrete when this Codex client converts
the schema into its callable tool declaration.

Git owns commit identity and commit-header timestamps. The importer derives author
and committer timestamps from locally verified commit objects and exposes those
resolved values in the preview plan. An authored manifest cannot supply or
override them.

## I01-N1 Non-Goals

- No cloud URL, token, synchronization, replica, upload, or remote fetch.
- No Git history rewrite, hook, CI, release, or SemVer behavior.
- No parser for planning documents and no inference of semantic hierarchy from
  repository contents.
- No mutable server-side manifest draft or partially applied import.
- No implicit deletion of entities or attributions omitted from a manifest.
- No historical check-in, check-out, blocker, completion, or per-task event
  synthesis.

An optional manifest export or builder is outside this initiative. Its need is
reassessed only after the fully typed client exercise.

## I01-E1 Current Evidence

The initial realistic migration required 164 individual mutations and repeated
full projection reads. The implemented preview/apply front door removed those
costs, synthetic task lifecycle events, workspace inference, internal identifier
handling, partial application, and ambiguous direct-versus-recursive Git
responses.

A second realistic exercise found one material usability defect. Schemars and
`rmcp` emit complete Draft 2020-12 schemas using local `$defs` and `$ref`
references, but the installed Codex client's MCP-to-tool conversion does not
resolve those references. Its effective declarations therefore expose values
such as `manifest`, cycle `tasks`, coordination participants, enum transitions,
replacement objects, and nested results as `unknown`.

The current schema test searches serialized JSON for selected words. It proves
that definitions exist somewhere in the raw schema but does not prove that nested
values are concrete at the effective client boundary.

The current authored Git attribution accepts optional `author_time_ms`,
`committer_time_ms`, and `source_time_ms` values. They are copied into the import
event without Git verification, do not control projection ordering, and have no
enforced source semantics. That permits arbitrary authored timestamps despite the
import contract prohibiting fabricated historical timestamps.

## I01-B1 Ownership And Boundaries

`surgeist-agent` owns:

- MCP transport contracts and the effective tool schema presented to agents;
- authored, normalized, and resolved repository-history import models;
- local Git object and timestamp verification;
- the atomic event-ledger and projection transaction;
- replayable resolved import provenance;
- focused contract and realistic-scale tests.

Git remains authoritative for object existence, object type, resolved commit ID,
author timestamp, committer timestamp, ancestry, ranges, and diffs. Plans and
specifications remain authoritative for semantic intent. The Turso projection is
only a rebuildable execution and attribution index.

The target workspace is explicit. The server never infers it from a repository
path. Preview performs no write. Apply commits one event and the complete
projection change in one Turso transaction.

This is a breaking local protocol and persisted-event revision. The final
implementation has one internally consistent manifest contract and one local
database schema contract.

## I01-P1 Canonical Paths

Every public hierarchy field uses one complete path:

```text
P01
P01/I01
P01/I01/S01
P01/I01/S01/C01
P01/I01/S01/C01/T01
```

Specification revisions append a terminal version component and are owned by a
project or initiative:

```text
P01/V01
P01/I01/V01
```

Each numeric component is its ordinal. Components use at least two digits,
canonical leading zeroes, and a value from 1 through 1,000,000. Gaps are valid.
An entity may move only to an unused path of the same kind under the same parent.
Siblings are not renumbered.

The store converts paths to hidden stable identities. Those identities never
appear in MCP hierarchy inputs, outputs, plans, or domain errors.

## I01-M1 Import Model And Phases

The import boundary has three explicit phases:

| Phase | Model | Authority |
| --- | --- | --- |
| Authored | Manifest format `3` with paths, declared actions, hierarchy, revisions, dependencies, task state, repository, and full object IDs | Coordinator and semantic plans |
| Normalized | Intrinsically validated workspace and manifest values with canonical casing and bounded shape | `surgeist-agent` |
| Resolved | Hidden identities, canonical final paths, verified commit IDs, Git-derived timestamps, deterministic operations, and effects | Local projection and Git |

Only resolved data enters the preview digest and persisted import event. Replay
uses persisted resolved data and never consults Git or the source manifest.

Public authored input structs reject unknown fields. The accepted contract is
therefore exact rather than silently ignoring misspellings or removed fields.

## I01-S1 Effective MCP Schema Contract

Every route's `inputSchema` and `outputSchema` returned by `tools/list` is a
self-contained JSON Schema object:

- no local `$ref` remains;
- no `$defs` remains after expansion;
- every array has a concrete `items` schema;
- every nested object exposes its properties and required fields;
- every closed enum exposes its accepted serialized values;
- reference siblings such as field descriptions are preserved when expanded;
- unsupported, missing, or cyclic internal references fail as an internal schema
  invariant rather than degrading to an untyped value.

Expansion occurs once when the tool router is constructed. It changes only schema
presentation; request deserialization, output serialization, annotations, and
tool behavior remain owned by their existing Rust types.

Structural tests inspect every registered tool schema recursively. Focused tests
also follow the complete history-import path from `manifest.projects` through
initiatives, sequences, cycles, and tasks, plus representative nested inputs,
enums, and outputs. A token-presence assertion is insufficient.

After plugin installation, acceptance inspects the callable declarations exposed
to this Codex client. `unknown` is forbidden for manifest components and every
other nested tool value covered by the registered schemas.

## I01-H1 Manifest Format 3

The manifest contains ordered projects and current Git attributions. Projects
contain initiatives; initiatives contain immutable revisions and sequences;
sequences contain cycles; cycles contain tasks. Complete canonical paths encode
identity and parentage, while array order supplies deterministic issue and
operation order.

Each entity declares one action:

- `create` omits `current_path`, requires the desired `path` to be absent, and
  creates the declared value;
- `match` supplies `current_path` and requires all declared facts to match;
- `update` supplies `current_path` and replaces declared mutable fields with the
  desired path and values.

There is no implicit upsert. An absent match, present create, wrong parent, or
occupied desired path is rejected.

Specification revisions support `create` or `match` because they are immutable.
Git attributions support `create` or `match`; corrections use supersession.
Imported task state is only `pending` or `completed`. Every dependency is a
complete task path in the same cycle, and dependency graphs are acyclic.

An authored Git attribution contains exactly:

```text
action
target_path
repository
commit_sha
```

It contains no timestamp or generic source metadata.

## I01-T1 Git Timestamp Ownership

For each authored attribution, local Git verification resolves one full 40- or
64-character object ID to a commit and derives:

- `git_author_time_ms`: the commit object's author-header Unix timestamp,
  normalized from seconds to signed milliseconds;
- `git_committer_time_ms`: the commit object's committer-header Unix timestamp,
  normalized from seconds to signed milliseconds.

The values are required resolved metadata, not optional authored hints. Author
time represents the time recorded by the author identity in the commit object.
Committer time represents the time recorded when that commit object was created
or rewritten. Neither value is the import time and neither determines hierarchy,
manifest, issue, operation, or review ordering.

The import event's `observed_at_ms` remains the server time at which apply records
the event. There is no `source_time_ms`. A future external provenance timestamp
requires a separately specified source identity and semantics.

Verification remains bounded by repository rather than spawning one process per
commit. Missing objects, non-commit objects, malformed Git output, missing
timestamp rows, non-integer timestamps, duplicate rows, and checked
seconds-to-milliseconds overflow reject preview with deterministic repairable
issues. Apply repeats the verification inside its transaction.

The resolved timestamps appear in the deterministic preview operation and import
event, are covered by the preview digest, and survive replay without Git.

## I01-A1 Preview And Apply

`preview_repository_history_import` accepts an explicit `workspace_id` and one
complete format `3` authored manifest. A successful preview returns:

- `workspace_id` and `based_on_workspace_sequence`;
- a required `preview_digest`;
- a required deterministic path-only operation plan;
- exact create, reuse, and update effect counts;
- Git-derived timestamps for each resolved attribution operation.

A rejected preview returns a visible MCP tool error:

```text
code: repository_history_import_rejected
retryable: false
details.issues: [...]
```

Each issue has a stable code, manifest location, and repairable message.

`apply_repository_history_import` accepts the same manifest and workspace,
optional cross-domain `actor_workspace_id`, one workspace-scoped `command_id`,
the preview cursor, and the exact digest. It resolves the manifest again inside
the write transaction. Cursor, normalized input, Git resolution, timestamps, and
digest must still match. Success advances the workspace cursor once; failure
writes nothing.

An uncertain retry reuses the same `command_id` only with an identical normalized
command. The store checks the existing workspace-scoped command record before the
cursor and Git-dependent preparation path. An identical retry therefore returns
the original immutable event, original resolved timestamps, and original
workspace cursor even when the repository is no longer available or the current
workspace cursor has advanced. Reusing that command ID with any different
normalized field returns an idempotency conflict and performs no Git query or
write.

## I01-V1 Validation And Errors

Preview validates:

- workspace existence and exact canonical path resolution;
- path kind, parentage, ordinal, action preconditions, and archival state;
- revision ownership and exact sequence/cycle binding;
- same-cycle dependency existence and acyclicity;
- repository registration, local availability, and project ownership;
- canonical full Git object IDs, resolved commit existence, and object type;
- complete Git author and committer timestamp extraction;
- uniqueness of current workspace, repository, and object attribution;
- conflicts with the current projection.

Expected failures remain visible tool errors with required `code`, `message`,
`retryable`, and `details`. Stable issue codes distinguish malformed Git metadata
from a missing or non-commit object and from process failure. Only stale state,
contention, or another explicitly recoverable condition is retryable. Protocol
errors are reserved for internal corruption, serialization, schema, clock, or
framework failure.

## I01-D1 Digest, Replay, And Persistence

The SHA-256 preview digest covers a digest format version, workspace and cursor,
normalized format `3` manifest, hidden resolution identities, canonical public
paths, registered repositories, verified full commit IDs, resolved Git
timestamps, and deterministic effect plan. Serialization is independent of debug
output, hash-map order, locale, and platform path separators.

The import event contains all normalized resolved data required for replay.
Projection replay reconstructs hierarchy, revisions, dependencies, imported task
state, and current Git attribution without consulting Git.

Because the persisted import-event shape changes, the local database schema
advances to version `7`. Startup accepts only that final schema. Development
installation initializes a fresh local database rather than retaining another
event representation.

## I01-U1 Installed Guidance

The focused `history-import` skill and the repository README are updated with the
same format `3` contract. They document:

- the complete authored manifest structure and exact Git attribution fields;
- rejection of unknown input fields;
- the meanings and units of `git_author_time_ms`,
  `git_committer_time_ms`, and event `observed_at_ms`;
- that Git timestamps are derived during preview and apply and never authored;
- the exact preview-digest and cursor binding;
- byte-identical uncertain retries and differing-payload idempotency conflicts;
- the one-event atomic apply and replay behavior.

The skill remains focused on retrospective import and does not duplicate the
complete coordination or delivery workflow. The realistic client exercise uses
the installed copies of these artifacts, not the repository source copies, so
installation freshness is part of acceptance.

## I01-R1 Realistic Client Exercise

A fresh Terra/high reviewer uses the newly installed plugin in this Codex client.
Before inspecting implementation source, it receives:

- an explicit test workspace and registered repository;
- a repository containing at least 164 locally available commits;
- the normal history-import skill and MCP declarations;
- the same requirement to represent a complete hierarchy, revision, cycle, task,
  dependency, and 164 current Git attributions.

The reviewer authors and successfully previews the manifest without reading
plugin source to discover JSON shape. It reports any `unknown` declaration,
undocumented field, ambiguous timestamp, source-inspection requirement, or
avoidable interaction. Apply is performed only by the coordinator when needed;
preview is sufficient to prove manifest construction, schema visibility, Git
verification, timestamp derivation, and deterministic effects.

## I01-C1 Acceptance

1. Every registered tool input and output schema is reference-free and
   structurally concrete.
2. This Codex client's callable declarations expose typed nested manifest, task,
   participant, enum, replacement, plan, effect, and event values.
3. Format `3` rejects unknown fields and contains no caller-authored timestamp or
   source metadata.
4. Preview derives distinct author and committer timestamps from Git, exposes
   their documented meanings, and covers them in its digest.
5. Malformed or incomplete Git timestamp evidence rejects the complete preview
   without a write.
6. A valid 164-commit manifest is previewed once and applied atomically when
   requested.
7. Invalid hierarchy, revision, dependency, repository, state, or Git evidence
   produces a visible structured tool error and no write.
8. Cursor, digest, interruption, and injected projection failures cannot leave a
   partial event or projection.
9. A byte-identical apply retry returns the original event and timestamps without
   consulting Git; a different command under the same command ID is rejected.
10. The installed focused skill and README state format `3`, timestamp ownership,
    preview/apply binding, and retry semantics without loading unrelated workflow.
11. Replay produces the same logical projection without Git or the authored
   manifest.
12. Existing live coordination, 17-writer concurrency, direct queue attribution,
    recursive review attribution, dashboard, commit validation, local-only
    storage, MSRV, and no-unsafe invariants continue to pass.

## I01-X1 Selected Design

The MCP server expands its generated route schemas at the transport boundary
instead of duplicating handwritten tool schemas or depending on this client's
local-reference support. Rust request and result types remain the single schema
source.

Git-derived timestamps are resolved metadata because only Git owns their truth.
Removing them from authored input makes fabricated values unrepresentable and
eliminates the undefined generic source timestamp.

The initiative remains one single-repository implementation cycle. Schema
presentation must be corrected before the timestamp contract so the second
change and final exercise are visible through the same effective client API.
