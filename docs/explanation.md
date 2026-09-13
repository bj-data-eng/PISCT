# Explanation

PISCT has a deliberately small local boundary. A named workspace identifies one fresh ledger store; the registry records that mapping and optional project membership. Ledger and database crates own durable records and safe startup admission. The host composes those owners, while the CLI provides explicit administration and focused tools.

The dashboard library owns presentation only and is linked into `pisct`. The public dashboard command starts another instance of that same executable as an independent desktop application; the launcher acknowledges session readiness, not window rendering. The foreground form runs the same viewer attached to its caller. Process supervision is separate: `pisct run` owns finite command groups, while ordinary commands and both dashboard forms run directly.

Projects organize navigation above workspaces without adding another storage or
transaction boundary. Each workspace retains independent data and history;
grouping does not make updates across workspaces atomic.

The product retains no engine or lifecycle executor. It does not run agents,
track repository state, generate project artifacts, inspect Git, or coordinate
multi-step delivery. An explicitly invoked planning skill guides an external
agent through investigation, clarification, and plan authoring. The resulting
document is ordinary ledger text, and its status is informational. Immutable row
revisions provide plan history without a special planning data model.

Markdown validation checks source content before storage; rendering presents
immutable Text cells on the dashboard's exact-revision page. Source remains
available unchanged, so presentation does not alter historical evidence.

Fresh storage and manual pre-stable installation keep ownership clear. The default registry lives under platform data, old data is left untouched and rejected, and an existing plugin must be manually removed before a fresh install. These rules prevent a local tool update from silently rewriting unrelated user state.
