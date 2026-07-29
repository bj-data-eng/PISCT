# P04/I01/S02/C01/T01 Protocol Contract Closure

## 01. Outcome

Complete the raw production-boundary protocol, transport, schema, annotation,
resource, and help baseline required by the declarative harness.

## 02. Dependency

Clean holistic acceptance of `P04/I01/S01/C01`.

## 03. RED Evidence

Add failures for an unknown real `tools/call`, non-JSON input, malformed
envelopes, inbound size boundaries, session admission boundaries, incomplete
deep schemas, untyped nested objects, missing stable result fields, and
semantically incomplete compact help.

## 04. Work

Own protocol-facing portions of `tests/conformance/client.rs`, `process.rs`,
`protocol.rs`, `contract.rs`, `fixture.rs`, and focused cases. Reuse the existing
production-binary driver, exact caller-metadata factory, isolated Turso, real Git
fixture, concurrent request routing, deadlines, stderr capture, and cleanup.

Define an independent expected inventory for every finalized tool and resource,
deep request/result schema contract, annotation, help descriptor, and documented
transport/session boundary.

## 05. Acceptance

1. Initialize, initialized notification, tools, resources, and shutdown use raw
   JSON-RPC against the production binary.
2. Request IDs and concurrent responses correlate correctly.
3. Non-JSON stdout, malformed responses, process exit, protocol error, MCP tool
   error, and timeout are distinct.
4. Every schema is fully typed and contains no unresolved reference or
   unrestricted unknown structure.
5. Summary and JSON help for every tool carry the same required semantics.
6. Unknown calls and malformed/oversized transport produce documented bounded
   outcomes without mutation.
7. Every child process, listener, runtime record, and fixture is cleaned.

## 06. Evidence

Run focused protocol/contract cases and process cleanup tests, then fast
conformance, accepted-tree formatting, Rust tests, Required Clippy, and release
MCP build.

## 07. Commit

Commit only protocol, fixture, inventory, contract assertions, and focused
evidence.
