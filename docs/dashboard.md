# Coordination Dashboard And Widget

`CoordinationRuntime` binds the dashboard only to a loopback address.
`SURGEIST_DASHBOARD_ADDR` defaults to `127.0.0.1:0`, selecting an ephemeral
port. A non-loopback address is rejected before binding.

The HTTP surface is:

- `/` and `/dashboard` for the accessible application;
- `/dashboard-routing.js` for the frozen status-presentation helper;
- `/healthz` for local health;
- `/api/snapshot`, `/api/document`, `/api/search`, and `/api/status` for typed
  reads; and
- `/api/coordinator/edit` and `/api/coordinator/publish-revision` for the
  dashboard's coordinator-owned document actions.

The page keeps workspace, project, and entity path explicit in the URL. A
scoped route selects exactly one workspace and project with the full
`WorkspaceProvenanceKey`, canonical project path, and an entity path owned by
that project. Missing, duplicate, malformed, or unknown selectors leave the
dashboard unselected; it does not select a fallback or rewrite the invalid
route. API requests repeat the exact full provenance key and project path, and
document paths are rejected when outside that project.

Workspace display labels and project titles are human text only. They may be
equal across workspaces and never become URL, API, or state selectors. The
navigation keeps the complete provenance key on a contained single line so the
workspace row cannot overlap its project rows. Selecting a project writes its
full key and project path to the route; navigation, data refresh, and browser
refresh restore only that exact pair.

The interface provides keyboard-operable tabs, roving focus, labeled tab
panels, live status notices, workspace disclosure controls, responsive layout,
typed section insertion/edit/move/archive/restore actions, immutable revision
publication, bounded search, assignment and verification views, and Git and
generation evidence. Dynamic content is written through DOM text properties.

The MCP widget is served as
`ui://surgeist/dashboard-launcher.html`. It accepts a bare canonical loopback
dashboard URL or a route with one complete full-provenance workspace/project
scope from `dashboard_open`, then asks the MCP host to open that link. It
rejects partial, duplicate, label-based, and non-loopback routes and does not
execute a platform launcher.
