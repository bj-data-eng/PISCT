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
`ServerLimits` rejects zero values and tool-concurrency limits above the runtime's
supported semaphore capacity before a catalog is bound.

## Optional typed client

The `client` feature adds `Client` without changing server behavior. Its
`connect_io` accepts an already-owned asynchronous reader/writer pair and uses
only modern `server/discover` with protocol `2026-07-28`. An incompatible server
fails; the client never attempts `initialize` or a legacy fallback. RMCP owns
JSON-RPC correlation, parsing, discovery, request metadata, and cancellation.
A client-only preflight uses RMCP's message codec to surface malformed JSON or
response envelopes immediately and close admission, instead of silently skipping
invalid lines. The original protocol failure remains available through shutdown.

`ClientConfig` supplies non-authoritative identity metadata and validated
`ClientLimits` (default: 2 MiB per incoming frame and 32 concurrent calls).
Oversized responses close the connection; excess calls fail busy without
queueing. `call_typed` requires object-root serialized arguments and returns
`ClientResult::Success(S)` or `ClientResult::Failure(F)` from exactly one
structured representation. Text-only, duplicate-content, incompatible, and
wrongly typed results are errors. Applications choose the allowed tool names;
this protocol crate grants no inspection, mutation, or repository authority.

Each call accepts its own one-way `Shutdown` cancellation signal. Cancelling or
dropping a pending call cancels that request; late responses cannot satisfy a
different call. Cancellation does not establish whether an application mutation
committed, so callers must retain their domain's unchanged-retry rules.
`Client::shutdown` closes admission and waits for owned request and transport
cleanup. Repeated shutdown waits for the same result, and cancelling a shutdown
wait does not cancel its retained drain. Dropping the client requests cleanup;
explicitly await `shutdown` before stopping the caller-owned Tokio runtime.

The client advertises no client capabilities and provides no reverse operations,
resources, prompts, HTTP, process spawning, reconnection, or transparent retries.
`ClientError` separates stable kinds/phases and JSON-RPC codes from typed host
failures while preserving original backend error sources where available.
