# P02/I01/S01/C01 Coordination Plane Replacement

## 01. Outcome

Deliver the complete P02 path-driven coordination plane as one internally
consistent local server, plugin, and dashboard.

## 02. Scope

The cycle is owned by repository
`/Users/codex/Development/surgeist-agent` at immutable base
`3703a83b90e393a14a5853261ea69aea3dbb5efc`. It implements:

- `P02/V01` clauses 02 through 14;
- `P02/I01/V01` clauses 02 through 16; and
- `P02/I01/S01/V01` clauses 02 through 08.

The bootstrap source files for those revisions are the project directive,
initiative, and sequence documents adjacent to this cycle. The cycle review
range begins after the named base and includes the reviewed planning packet and
all implementation commits through the submitted cycle head.

The cycle owns:

- the final Rust domain and public API;
- the fresh local Turso schema, ledger, projections, and replay;
- PISCT documents, atomic sections, revisions, snapshots, findings, and search;
- deterministic planning-tree rendering and manifests;
- role-oriented MCP tools and compact reads;
- typed repository verification;
- private Gitoxide inspection and automatic Git spans;
- durable Git operation reconciliation;
- the loopback dashboard;
- focused plugin skills and durable documentation; and
- self-hosting bootstrap import and regeneration.

## 03. Exclusions

- Cloud or remote Turso.
- Authentication or non-loopback serving.
- Arbitrary shell or Git command execution.
- CI workflow implementation.
- Remote Git history rewriting.
- Product-domain work in another Surgeist crate.
- Compatibility with P01 schema, events, tools, or generated planning formats.

## 04. Tasks

The executable task contracts are:

1. `tasks/P02-I01-S01-C01-T01-domain-and-schema.md`
2. `tasks/P02-I01-S01-C01-T02-document-authority.md`
3. `tasks/P02-I01-S01-C01-T03-deterministic-rendering.md`
4. `tasks/P02-I01-S01-C01-T04-role-operations.md`
5. `tasks/P02-I01-S01-C01-T05-git-intelligence.md`
6. `tasks/P02-I01-S01-C01-T06-dashboard.md`
7. `tasks/P02-I01-S01-C01-T07-self-hosting-closure.md`

Dependencies are owned by the sequence document and enforced by the plane after
bootstrap import.

## 05. Integration Invariants

1. A hierarchy path has one kind and one parent.
2. Every PISCT entity owns one document.
3. Published revisions and snapshots are immutable.
4. Section IDs survive numbering and order changes.
5. Planning findings bind exact revision and section identities.
6. The coordinator is the sole state writer.
7. Prompt and verification results bind one context digest.
8. Assignment checkout has no expiration.
9. Git objects and topology are never inferred from strings alone.
10. Git commits are attributed from derived spans.
11. Generated planning bytes come from one clean snapshot.
12. Git and Turso interruption is recoverable.
13. Compact output is sufficient for ordinary agent decisions.
14. The dashboard and MCP use one command boundary.
15. No owned Rust contains `unsafe`.

## 06. Focused Evidence

Each task must add focused tests for its own invalid states and transitions.
Characterization of removed P01 contracts is not required.

The integrated suite must include:

- same-repository multiple projects;
- nested section insertion, movement, archive, and numbering;
- failed multi-operation section rollback;
- revision and snapshot digest repeatability;
- finding invalidation and targeted re-review;
- deterministic next-action ordering;
- path-only prompt assembly;
- stale context rejection;
- verification provider allowlists and output bounds;
- dirty-worktree preservation;
- non-descendant and out-of-scope Git rejection;
- direct task and recursive cycle spans;
- generated-tree drift and atomic replacement;
- interrupted Git journal recovery;
- canonical-worktree reservation races and isolated concurrent worktrees;
- missing, stale, mismatched, and reused publication attestations;
- projection rebuild;
- MCP schema completeness;
- dashboard route and interaction tests; and
- bootstrap import and byte-identical regeneration.

## 07. Final Gate

The final candidate must be clean under all configured Rust, Node, plugin,
skill, generated-plan, and unsafe scans. One independent holistic reviewer
reviews the complete cycle range and exact generated P02 snapshot before any
authorized publication or installation.
