# P03/I03 MCP Conformance Harness

## 01. Objective

Prove critical coordination behavior through the production stdio MCP boundary
with deterministic local Rust tests and no direct Turso access.

## 02. Accepted Review Input

The completed repository-root `MCP-CONFORMANCE-HARNESS-PLAN.md` supplies the
external coverage inventory. This initiative accepts:

- raw JSON-RPC against the production binary;
- isolated local Turso, real Git, and exact caller-metadata fixtures;
- independent expected tool and resource inventory;
- schema, annotation, help, compact/JSON, and structured-error assertions;
- initial authoring, immediate review, accepted dependencies, replanning,
  correction, generation, administration, isolation, shared-runtime, and
  lost-response recovery scenarios;
- deterministic deadlines, cleanup, diagnostics, and reproduction filters; and
- retention of existing focused tests until parity.

## 03. Reviewed Implementation Map

Independent review maps the accepted external-plan coverage into the existing
task order without a split:

1. `T01` owns the raw stdio driver, isolated runtime and Git fixtures, caller
   metadata factory, protocol discovery, independent inventory, deadlines,
   cleanup, and bounded diagnostics.
2. `T02` owns typed initial-authoring, lifecycle, immediate-review, dependency,
   correction, replanning, rejected-mutation, and restart cases.
3. `T03` owns typed verification, Git evidence, topology, administration,
   shared-runtime, transport-boundary, and representative lost-response cases.
4. `T04` owns test tiers, exact commands, diagnostics, measured budgets,
   documentation, and evidence-based parity decisions.

`P03/I02` owns the completed agent-facing prerequisites in external-plan section
04.1. Harness tasks verify those contracts through the production binary; they
do not recreate or refactor the production API. The finalized router supersedes
stale examples: no lifecycle publish operation or coordinator-authored Git SHA
input returns through harness work.

## 04. Deferred Mechanisms

Do not begin with a JSON scenario or capture language, duplicate lifecycle
oracle, generated or pairwise matrix, compile-enforced operation or interruption
catalog, universal transaction wrapper, failpoint or private interruption
framework, property-test dependency, or removal of existing tests. Typed Rust
cases are sufficient until measured duplication or coverage volume demonstrates
otherwise.

Any later mechanism must reduce observed complexity, remain test-only, and
receive its own reviewed planning change and dependency authorization.

The external plan's real-agent exercise remains separate usability evidence. It
is not part of deterministic conformance or a correctness gate.

## 05. Test Boundary

The harness starts `surgeist-agent-mcp serve`, performs MCP initialization and
discovery, calls tools through raw `tools/call`, and observes state only through
public MCP reads. It may create temporary repositories, commits, worktrees,
files, and local fixture processes because Git and the operating system are
external authorities. It never reads or mutates Turso directly.

## 06. Tiers

1. Fast conformance runs in the ordinary all-targets Rust gate and covers
   discovery plus the highest-risk lifecycle regressions.
2. Comprehensive conformance is an exact ignored test covering the full
   canonical matrix.
3. Stress conformance is an exact ignored test covering bounded process,
   concurrency, and recovery cases.

All tiers are offline, locked, deterministic, and leak-free.

## 07. Acceptance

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
