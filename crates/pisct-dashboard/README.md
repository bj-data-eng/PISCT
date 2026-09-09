# PISCT Dashboard

PISCT Dashboard is the read-only native viewer library for registered ledger workspaces,
linked into the `pisct` executable.
It targets Apple Silicon/macOS with Wgpu/Metal, default fonts, and accessibility
enabled.

```sh
pisct dashboard
pisct --registry /absolute/path/to/registry.db dashboard --foreground
```

The CLI launches another instance of its own executable. The dashboard
instance creates its own session, detaches terminal streams, and owns its lifetime.
Successful launch confirms registry and process readiness, not that a native
window has rendered. `pisct dashboard --foreground` runs the same viewer attached
to its terminal until the application closes.

## Reading ledgers

The workspace directory is read from the selected registry. Selecting a
workspace opens a query-only ledger snapshot and lists its ledgers. The address
box accepts only an explicit workspace, `workspace/L01`, `workspace/L01/V01`,
`workspace/L01/D01`, or `workspace/L01/D01/V01`.

Tables retain the owner-provided schema, ordered rows, exact row revisions,
progress counts, and guarded continuation pages. Historical row and definition
reads do not adopt a newer schema. Text cells preserve authored LF multiline
content. A continuation that becomes stale remains an error requiring a fresh
latest-table read.

## Refresh and shutdown

Each complete view is assembled from one query-only workspace snapshot. A failed
read retains the last successful view and marks it stale. Late replies cannot
replace a newer navigation selection. Periodic refreshes pause while unfocused;
explicit navigation always starts immediately. Closing the window drains its
owned reads before the native application returns.

The dashboard has no planning, role, review, repository, graph, Markdown,
mutation, service, or persistent-cache surface.
