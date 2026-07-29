# P03/I03/S01/C01/T01 Stdio Driver And Fixtures

## 01. Objective

Create a deterministic test-only Rust client for the production stdio MCP
binary and isolated local fixtures.

## 02. Work

- Spawn the production binary with one isolated generic database path and
  loopback port zero.
- Perform initialize, initialized notification, tool/resource discovery,
  resource read, and raw tool calls with monotonic request IDs.
- Drain stdout and stderr independently, enforce deadlines, correlate
  out-of-order responses, and classify protocol, tool, process, timeout, and
  harness failures.
- Create real temporary Git repositories and linked worktrees with accepted
  policy, deterministic branch, local identity, and captured commit objects.
- Build all caller metadata through one raw JSON factory.
- Track every child, runtime artifact, and temporary directory and prove cleanup.
- Maintain an independent expected tool and resource inventory.

## 03. Acceptance

1. Non-JSON stdout, unknown inventory, malformed schema, timeout, and process
   leak each fail with bounded diagnostics.
2. Context-free and workspace-scoped calls both succeed through raw MCP.
3. Dynamic IDs, ports, paths, and SHAs are captured rather than literal.
4. No production request type or service method is used by the client.
5. No direct Turso read occurs.

## 04. Evidence

Cover handshake, discovery, resource read, `tool_help`, one stateless call, one
workspace write/read, malformed JSON-RPC, graceful EOF, and cleanup.
