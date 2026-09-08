# Explanation

PISCT has a deliberately small local boundary. A named workspace identifies one fresh ledger store; the registry only records that mapping. Ledger and database crates own durable records and safe startup admission. The host composes those owners, while the CLI provides explicit administration and focused tools.

The dashboard owns presentation only. It reads ledger data and launches as one independent desktop application; the launcher acknowledges session readiness, not window rendering. Process supervision is separate: `pisct run` owns finite command groups, while ordinary commands and the dashboard are not wrapped by it.

The product retains no engine or lifecycle executor. It does not run agents, create plans, track repository state, generate project artifacts, inspect Git, or coordinate multi-step delivery. Reusable skills guide externally authorized engineering work without becoming application data or commands.

Fresh storage and manual pre-stable installation keep ownership clear. The default registry lives under platform data, old data is left untouched and rejected, and an existing plugin must be manually removed before a fresh install. These rules prevent a local tool update from silently rewriting unrelated user state.
