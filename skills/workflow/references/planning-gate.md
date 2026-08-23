# PISCT Planning And Generation Gate

Load this reference only while authoring, reviewing, publishing, importing, or
generating canonical planning.

Author project, initiative, sequence, cycle, and task semantics through typed
`coordinator_edit` operations against the current document generation. Publish
immutable revisions and one complete snapshot with `coordinator_publish`.
Planning review targets that exact snapshot and stable section identities. An
edit creates a revision and invalidates only dependent prompts and findings.

Specifications settle desired behavior, boundaries, ownership, public API,
models, compatibility, non-goals, and acceptance. Sequences order cycle-sized
outcomes and dependencies without task choreography. Cycles and tasks contain
only the current just-in-time implementation contract. The prompt compiler
selects the smallest relevant sections; do not copy ancestor documents into
child instructions.

The reviewed sequence graph owns cycle dependencies and materialization
readiness. Author a dependent cycle and its tasks only after every declared
predecessor is accepted, published, and remotely verified. Independent ready
declarations may materialize in parallel worktrees. Never pre-author later cycle
or task detail merely because its sequence entry exists.

Generate plans only from a clean reviewed snapshot through
`coordinator_generate`. Preview drift, then apply the exact journaled candidate.
Verify the manifest, selected revisions, section identities, renderer version,
paths, digests, and byte identity. Reject hand edits, missing or extra files,
path drift, stale manifests, or generation from an unreviewed snapshot.

`admin_import` is strict atomic bootstrap for one canonical project packet, not
ordinary authoring, migration, or an alternate planning path.
