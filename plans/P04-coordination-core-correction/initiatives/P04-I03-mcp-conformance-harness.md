# P04/I03 MCP Conformance Harness

## 01. Objective

Prove critical coordination behavior through the production stdio MCP boundary
with deterministic local Rust tests and no direct Turso access.

## 02. Accepted Review Input

The completed root `MCP-CONFORMANCE-HARNESS-PLAN.md` supplies the coverage
inventory. This initiative accepts:

- raw JSON-RPC against the production binary;
- isolated local Turso, real Git, and exact caller-metadata fixtures;
- independent expected tool and resource inventory;
- schema, annotation, help, compact/JSON, and structured-error assertions;
- initial authoring, immediate review, accepted dependencies, replanning,
  correction, generation, administration, isolation, shared-runtime, and
  lost-response recovery scenarios;
- deterministic deadlines, cleanup, diagnostics, and reproduction filters; and
- retention of existing focused tests until parity.

## 03. Deferred Mechanisms

Do not begin with a JSON scenario language, duplicate lifecycle oracle,
compile-enforced operation or interruption catalogs, universal transaction
wrapper, production-visible failpoints, property-test dependency, or removal of
existing tests. Typed Rust cases are sufficient until measured duplication or
coverage volume demonstrates otherwise.

Any later mechanism must reduce observed complexity, remain test-only, and
receive its own reviewed planning change and dependency authorization.

## 04. Test Boundary

The harness starts `surgeist-agent-mcp serve`, performs MCP initialization and
discovery, calls tools through raw `tools/call`, and observes state only through
public MCP reads. It may create temporary repositories, commits, worktrees,
files, and local fixture processes because Git and the operating system are
external authorities. It never reads or mutates Turso directly.

## 05. Tiers

1. Fast conformance runs in the ordinary all-targets Rust gate and covers
   discovery plus the highest-risk lifecycle regressions.
2. Comprehensive conformance is an exact ignored test covering the full
   canonical matrix.
3. Stress conformance is an exact ignored test covering bounded process,
   concurrency, and recovery cases.

All tiers are offline, locked, deterministic, and leak-free.

## 06. Acceptance

1. Every registered tool has discovery, schema, help, success where applicable,
   and rejection coverage.
2. Immediate task review and accepted dependency gating are proven through MCP.
3. Candidate replanning review, promotion, selective invalidation, rejection,
   and resumption are proven through MCP.
4. Initial unpublished authoring and multiple projects per repository work.
5. Typed direct and recursive Git evidence matches real captured commits.
6. Required verification cannot be bypassed.
7. Rejected mutations preserve public state and cursor.
8. Representative lost-response cases converge on one semantic effect.
9. Two, three, and seventeen process cases preserve one shared runtime.
10. Failures print scenario, step, request, response, stderr, captured values,
    and an exact rerun filter.
11. Fast, comprehensive, and stress commands are stable and documented.
12. No cloud, network, arbitrary shell, production test hook, direct database
    access, new dependency, or `unsafe` is introduced.
