# PISCT Dashboard

PISCT Dashboard is the read-only native viewer library for registered ledger workspaces,
linked into the `pisct` executable.
It targets Apple Silicon/macOS with Wgpu/Metal and accessibility enabled. The
interface uses bundled Inter, with Hack for monospace text and egui's emoji
fallbacks. See the [font asset notes](assets/README.md).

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
workspace opens a query-only ledger snapshot and lists its ledgers. **Open address**
reveals an address box that accepts only an explicit workspace, `workspace/L01`, `workspace/L01/V01`,
`workspace/L01/D01`, or `workspace/L01/D01/V01`.

Tables retain the owner-provided schema, ordered rows, exact row revisions,
progress counts, and guarded continuation pages. Historical row and definition
reads do not adopt a newer schema. Text cells preserve authored LF multiline
content. A continuation that becomes stale remains an error requiring a fresh
latest-table read.

Choice and boolean counts appear as neutral filter pills grouped by column.
Click a pill or its count to toggle that value. Rows may match any selected value
within one field and must match every selected field. Filters apply across ledger
pages; changing them starts at the first matching page. **Clear filters** restores
the unfiltered table. Labels and values come from each ledger's schema; colors
never assign meaning to them. Empty fields appear in summaries as **Not set**.
Search matches all cells on the loaded page, including columns hidden through
**Columns**. Counts and the total-row indicator cover the whole ledger.

Select a row to inspect its complete fields alongside the table. Narrow windows
show details in the content area; closing details returns to the table. **Open
exact revision** reads the immutable row address separately. **Previous** returns
to a visited table page; **Refresh** starts a latest-table read and clears page
history while retaining valid filters. Filters reset when switching ledgers, and
column visibility is local to the displayed schema.

## Refresh and shutdown

Each complete view is assembled from one query-only workspace snapshot. A failed
read retains the last successful view and marks it stale. Late replies cannot
replace a newer navigation selection. Periodic refreshes pause while unfocused;
explicit navigation always starts immediately. Closing the window drains its
owned reads before the native application returns.

The dashboard has no planning, role, review, repository, graph, Markdown,
mutation, service, or persistent-cache surface.
