# Coordination Authority

Surgeist Agent provides one local, path-driven coordination plane. Canonical paths identify a
project, initiative, sequence, cycle, or task:

```text
P01
P01/I01
P01/I01/S01
P01/I01/S01/C01
P01/I01/S01/C01/T01
```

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
request-selected Git common directory identifies a workspace; multiple projects
may target that repository, and linked worktrees share the workspace while
retaining separate assignment reservations. The MCP process directory has no
coordination identity.

The canonical packet at
[`plans/P02-coordination-plane`](../plans/P02-coordination-plane) is the strict
bootstrap input for this project. `admin_import` validates and applies it
atomically. `coordinator_generate` renders accepted structured documents from a
bound snapshot and reports deterministic drift or a resulting Git commit,
according to its typed mode.
