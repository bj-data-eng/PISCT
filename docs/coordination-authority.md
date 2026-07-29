# Coordination Authority

Surgeist Agent provides one local, path-driven coordination plane. Canonical
paths identify a project, initiative, sequence, cycle, or task. For example:

```text
P07
P07/I01
P07/I01/S01
P07/I01/S01/C01
P07/I01/S01/C01/T01
```

The example grants no special behavior to P07 or any other project code. The
v5 server allocates every ordinary path monotonically from the immediate
owner's committed history. `coordinator_create` is the sole ordinary creation
operation; callers supply a parent, title, allocation cursor, and current
authorization when applicable, never the new path or code.

Each hierarchy entity owns one structured document. Draft sections have stable
identities, typed semantic kinds, parent relationships, sibling ordinals, and a
generation. Accepted edits are atomic and generation-guarded. Publication
creates an immutable revision; planning snapshots bind an exact, complete set
of revisions to a project.

Turso is authoritative for those documents and for current coordination state.
The append-only coordination ledger records workspace, project, document,
revision, snapshot, finding, and bootstrap commands. Role and Git ledgers record
assignment/lifecycle and repository operation evidence. Current projections are
derived state and are verified by focused replay tests.

The coordinator is the only ordinary coordination-state writer. Workers and
reviewers receive frozen prompts and return bounded verification evidence.
Assignments bind role, action, lifecycle stage, dependency state, planning
snapshot, accepted check policy, Git basis, generation, and context digest.
Submissions with stale or mismatched identity are rejected.

Every completed implementation task receives its task review immediately.
Dependent implementation remains ineligible until that review is accepted.

Multiple Codex sessions may have distinct stdio MCP processes, but they share
one elected local service. The leader exclusively owns Turso and the dashboard;
authenticated followers are transport proxies only. Runtime leases, discovery
records, process identities, tokens, and generations do not confer coordination
authority and are not part of the PISCT model.

Git remains authoritative for repository facts. Checkout captures the exact
repository/worktree, branch, base commit and tree, status digest, accepted check
set, and authorized paths. Submission spans derive from Git topology. Generated
plan and publication operations use durable prepared state and repository-scoped
mutation guards.

Project identity is independent from repository and worktree identity. The
request-selected canonical Git common directory derives the full
`WorkspaceProvenanceKey`; multiple projects may target that repository, and
linked worktrees share the workspace while retaining separate assignment
reservations. Display labels, repository basenames, project paths, and the MCP
process directory have no workspace authority.

A canonical `plans/Pxx-*` project folder with generated-plans manifest v2 is
the strict bootstrap input. `admin_import` validates its active and retired
allocation history and applies it atomically through one receipt-backed event.
`coordinator_generate` renders accepted structured documents from a bound
snapshot and reports deterministic drift or a resulting Git commit, according
to its typed mode.
