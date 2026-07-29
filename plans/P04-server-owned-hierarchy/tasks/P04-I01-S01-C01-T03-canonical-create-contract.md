# P04/I01/S01/C01/T03 Canonical Create Contract

## 01. Outcome

Expose one no-alias `coordinator_create` MCP operation using canonical repository
identity and exact actor/target provenance, and remove every ordinary
caller-authored creation path.

## 02. Dependency

Accepted `P04/I01/S01/C01/T02`, including its immediate task review.

## 03. RED Evidence

Add MCP and command-boundary tests proving the old API accepts caller-authored
paths, `coordinator_start` creates unknown projects or accepts a title, actor
resolution uses a truncated workspace key, and schema/help cannot describe
retry identity or target provenance.

## 04. Work

Own `src/coordination/request_workspace.rs`, `role.rs`,
`command_boundary.rs`, `mcp.rs`, `tool_registry.rs`, `mcp_support.rs`, and
focused MCP/role/command tests.

Add the sole ordinary creation request and result. Resolve actor from canonical
repository/worktree identity and target from the actor or one exact frozen
authorized coordinator assignment. Remove `CoordinatorEditRequest.create`,
`CreateEntityInput`, `CoordinatorStartRequest.title`, `ensure_project`, their
branches, schemas, descriptions, examples, and tests. Keep no alias.

## 05. Acceptance

1. `coordinator_create` accepts title, expected target cursor, and optional
   parent, but no new entity path or code.
2. Parent kind determines the result kind and full canonical path.
3. `coordinator_start` requires an existing project and only starts/resumes it.
4. `coordinator_edit` contains only document and dependency operations.
5. Canonical repository identity, never display key or truncated digest,
   resolves actor workspace.
6. Cross-workspace target resolution requires one exact frozen authorization;
   ambiguity fails closed.
7. Exact retry returns the original result after intervening events.
8. Inventory, schemas, annotations, JSON help, compact help, errors, and
   examples agree and contain no old mode.
9. No production behavior is fixed to `P02` or another project code.

## 06. Evidence

Run focused request metadata, canonicalization, schema, router, help, retry,
cross-workspace, stale, malformed, and no-alias tests, then accepted-tree
formatting, Rust tests, and Required Clippy.

## 07. Commit

Commit only the canonical create/start/edit transport cutover and focused
evidence.
