# PISCT MCP

`pisct-mcp` is a library-only, domain-neutral server kernel for the stateless
Model Context Protocol revision `2026-07-28`. It binds a compile-time catalog of
typed tools to bounded local stdio serving.

The crate owns protocol discovery, request admission, schema publication,
cancellation, concurrency limits, and the distinction between protocol errors
and structured tool failures. A host owns tool semantics and interprets custom
request metadata.

[`Server::serve_stdio`](crate::Server::serve_stdio) serves a process directly.
[`Server::serve_io`](crate::Server::serve_io) accepts caller-owned asynchronous
reader and writer halves so a local runtime can host the same protocol kernel
without adapting through process standard I/O.

## Boundary

This crate does not own PISCT paths, workflow rules, persistence, Git authority,
process supervision, leader/follower election, dashboards, resources, prompts,
authorization, HTTP, or Codex configuration. It has no dependency on the PISCT
application, `pisct-db`, or `pisct-state-machine`.

Tool catalogs are immutable after compilation. Inputs, successful outputs, and
failures are typed. Calls return one structured representation and never append
a duplicate JSON text block.

## Lifecycle

Every request is self-describing. The server supports `server/discover`,
`tools/list`, `tools/call`, and request cancellation. It does not implement the
legacy `initialize` handshake. EOF and explicit shutdown terminate the owned
server runtime; request cancellation drops the corresponding invocation future.
