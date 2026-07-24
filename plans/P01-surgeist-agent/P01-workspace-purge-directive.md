# P01 Workspace Purge Directive

## Authority

This project directive records the user-authorized requirement that
`surgeist-agent` provide an exact administrative operation for permanently
removing a coordination workspace whose contents do not represent real work.
Initiative `P01/I06` owns the detailed design and implementation contract.

Canonical plans and specifications remain semantic authority for real work.
The coordination projection remains current-state authority, the event ledger
remains audit evidence for retained workspaces, and Git remains commit
authority. This directive does not authorize direct database access.

## Trigger

Apply this requirement when an entire workspace contains demonstration,
exercise, accidental, or otherwise unrelated telemetry that must not remain in
the active projection or historical ledger.

The current database demonstrates the need:

- `history-exercise` contains a disposable repository-history exercise.
- `surgeist-generator` contains one project registered against that same
  temporary exercise repository.
- Neither workspace represents current work in the `surgeist-agent` project.

These observations establish the product requirement. They do not themselves
authorize deleting either workspace.

## Required Outcome

Add one coordinator-facing MCP operation that permanently removes one exact
workspace as a single Turso transaction. The operation must:

1. validate the complete workspace identifier;
2. require the exact current workspace incarnation and cursor;
3. require an exact confirmation derived from that identifier, incarnation,
   and cursor;
4. serialize with existing writers and use an immediate Turso transaction;
5. remove every ledger and projection row owned by the workspace, including
   hierarchy, revisions, dependencies, Git attributions, coordination runs,
   handoffs, and candidates;
6. preserve every row owned by every other workspace;
7. leave the projection rebuild marker consistent with the retained ledger;
8. return bounded deletion evidence; and
9. make `unknown_workspace` from a fresh cursor read the postcondition proof.

The operation is an administrative purge, not a coordination event. It leaves
no workspace tombstone, is not replayable, and cannot be undone through the
server.

## Boundaries

- Do not add project, initiative, sequence, cycle, task, revision, event, or
  attribution deletion.
- Do not reinterpret archival as deletion or weaken the append-only contract
  for retained workspaces.
- Do not delete Git objects, repositories, planning files, plugin files, or
  filesystem content.
- Do not add cloud support, authentication, authorization, a remote listener,
  a database dependency, a schema migration, or compatibility machinery.
- Do not permit raw SQL, table selection, wildcard workspace selection, batch
  purge, or caller-selected deletion scope.
- Do not silently treat a never-existing workspace as a successful purge.

## Evidence And Stop Condition

The requirement is satisfied only when focused tests prove exact input
validation, stale-cursor and replaced-incarnation rejection, atomic complete
deletion, isolation of a second workspace, projection rebuild consistency,
structured MCP errors, destructive tool annotations, fully inlined schemas,
and the documented uncertain-result recovery procedure.

Implementation stops before deleting live database contents. Purging an
installed workspace requires a separate explicit instruction naming the exact
workspace identifier after the reviewed capability is installed.
