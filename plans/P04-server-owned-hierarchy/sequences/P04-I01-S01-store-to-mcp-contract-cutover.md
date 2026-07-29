# P04/I01/S01 Store-To-MCP Contract Cutover

## 01. Objective

Deliver server-owned hierarchy allocation from immutable storage identity
through lifecycle eligibility and the finalized no-alias MCP and instruction
surface.

## 02. Source

This sequence implements `P04/V01` sections 03 through 06 and 08 through 10,
and `P04/I01/V01` sections 02 through 05 and 08 through 11.

## 03. Ordered Cycles

`P04/I01/S01/C01` is the sequence's single integrated cutover cycle. Its five
tasks isolate storage, lifecycle, transport, presentation/instructions, and
black-box create-contract verification so each result can receive immediate
review.

## 04. Dependencies

```text
P04/I01/S01/C01/T01
  -> P04/I01/S01/C01/T02
  -> P04/I01/S01/C01/T03
  -> P04/I01/S01/C01/T04
  -> P04/I01/S01/C01/T05
```

Each arrow means the predecessor implementation and its immediate task review
are accepted. The cycle receives holistic review after T05.

## 05. Entry

The accepted predecessor is
`f63c8810082f34f41566e780d6f7c89bbb2cfcd1` on published `main`, version
`0.8.0`.

The worktree contains partial unaccepted edits in `path.rs`, `schema.rs`,
`store.rs`, and `tests.rs`. They are T01 input only, carry no correctness
evidence, and may be replaced. T01's worker must inspect, complete, or remove
them within its authorized scope. Other dirty planning artifacts remain
preserved coordinator work.

## 06. Exit

One ordinary `coordinator_create` contract allocates every P/I/S/C/T path,
candidate planning is review-gated, all prior ordinary creation routes are
absent, public reads and dashboard agree, import remains the sole explicit-path
surface, and the production boundary passes focused create conformance.
