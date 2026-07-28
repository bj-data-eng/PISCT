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

The page keeps workspace, project, and entity path explicit in the URL. Invalid
or absent selectors resolve deterministically to the first available local
scope and are rewritten to the selected scope. API requests carry the selected
workspace and project, and document paths are rejected when outside that
project.

The interface provides keyboard-operable tabs, roving focus, labeled tab
panels, live status notices, workspace disclosure controls, responsive layout,
typed section insertion/edit/move/archive/restore actions, immutable revision
publication, bounded search, assignment and verification views, and Git and
generation evidence. Dynamic content is written through DOM text properties.

The MCP widget is served as
`ui://surgeist/dashboard-launcher.html`. It accepts only a canonical loopback
dashboard URL from `dashboard_open` and asks the MCP host to open that link. It
does not execute a platform launcher.
