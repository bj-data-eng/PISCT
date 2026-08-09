# Surgeist Agent Coordination Plane

`surgeist-agent` is the local coordination plane for Surgeist work. It
serves typed MCP operations over stdio, stores structured PISCT documents and
current coordination state in local Turso, binds decisions to authoritative Git
observations, and serves one loopback dashboard and MCP widget.

The public Rust front door is [`src/lib.rs`](src/lib.rs). `CoordinationService`
and `CoordinationRuntime` are the only public server and runtime types. Backend types,
including the Turso store and `gix` integration, remain private.

## Authority

Turso owns:

- structured project, initiative, sequence, cycle, and task documents;
- immutable document revisions and generated planning snapshots;
- current lifecycle, assignment, dependency, finding, verification, generation,
  publication, and purge state;
- append-only coordination and Git event ledgers; and
- rebuildable current-state projections.

Git owns repository identity and topology, accepted-tree check policy, branch,
HEAD, trees and commits, worktree status, changed paths, and publication facts.
The coordination plane records typed Git bases, spans, operations, and
attestations without replacing Git as source of truth.

Generated plans are derived from the accepted structured documents and an exact
planning snapshot. A canonical `plans/Pxx-*` project folder is a strict
bootstrap packet; that explicit-path packet enters coordination state only
through `admin_import`, not by editing Turso or maintaining a separate manual
workflow.

See [coordination authority](docs/coordination-authority.md), the
[MCP reference](docs/mcp-reference.md), [storage](docs/storage.md), the
[dashboard](docs/dashboard.md), and the
[MCP conformance harness](docs/conformance.md).

## Server-Owned Hierarchy

The current local schema identity is `surgeist-agent:coordination:v7`, with
compiled schema contract digest
`sha256:7063e729b54fe0b53e255872e944299ecee145b40117b37f7fb1a26dd14d3124`.
Exact canonical v6 and v5 databases are automatic predecessors: v6 receives the
v7 additions, while v5 receives the compiled v6 and v7 additions in order.
Migration is atomic, validates the exact v7 catalog before writing metadata last,
and creates one zero issue cursor for every existing workspace. Fresh workspace
bootstrap creates the same zero cursor with the workspace projection in one
transaction; rebuild reseeds it from replayed workspaces, and purge removes it
with every other extension row. A failed transaction publishes no partial state,
and every unknown, partial, altered, future, or corrupt family fails closed before
a store or runtime handle is published. Existing planning-review evidence and
findings remain unlinked because migration never guesses a historical report
association. Ordinary hierarchy creation has one public operation,
`coordinator_create`; the server allocates the next canonical path and no caller
supplies a new code or path. Parentless project creation reads the current
allocation cursor from unscoped `coordinator_status`. Child creation copies the
exact authorization and live target allocation cursor from `coordinator_prompt`.

`admin_import` is the sole explicit-path creation surface. It accepts only a
strict manifest v2 packet, validates the complete allocation history, and
commits one receipt-backed import or no state. A successful create or import
advances the target workspace allocation cursor exactly once; document,
lifecycle, verification, and Git operations do not advance it.

Canonical Git common-directory identity derives the full `WorkspaceProvenanceKey`,
a `repo-sha256:` value with 64 lowercase hexadecimal digits. That full value
selects workspace state in APIs, dashboard routes, and structured results.
Human display labels never select state or establish authority. Linked
worktrees share one provenance key.

Every completed implementation task is reviewed immediately. A dependent task
remains ineligible until that task review is accepted.

## MCP And Dashboard Contract

The exact no-alias 23-tool inventory is stated once in the
[MCP reference](docs/mcp-reference.md) and checked against the compiled router.
Requests and results are typed Rust models with generated, fully inlined MCP
schemas. Read operations default to compact text and accept `"format": "json"`
for complete structured output. `tool_help` reads the finalized router
descriptor for any operation; the development binary exposes the same contract
through an operation name followed by `--help`. Role prompts and submissions retain their exact
generation and context digest.

At the planning-review decision boundary, `coordinator_submit` requires a closed
`review_report`. An accepted decision carries `disposition: "clean"` with no
findings; a returned decision carries `disposition: "changes_requested"` with
one through 64 findings. Decision `summary` must be omitted or JSON null. The
normal clean flow first completes the review assignment without a report, then
submits the accepted clean decision; changes requested returns the checked-out
assignment directly. Each finding
targets an immutable revision and section from the assignment's frozen planning
snapshot and carries a severity, bounded summary, and bounded detail. The server
normalizes finding order, owns evidence and finding identities, and returns a
`review_report` receipt containing `evidence_id`, `snapshot_id`, `disposition`,
and normalized `finding_ids`.

Repeating the same normalized decision for the same path, generation, and
context digest returns the original byte-equivalent structured result, including
its cursor and identities. Changing the outcome or report for that occupied
retry key returns non-retryable `coordination_rejected` without mutation.
Invalid reports return non-retryable `invalid_input`; stale review-page cursors
return retryable `stale_review_cursor`. Domain failures use the structured
`ToolFailure` result with MCP `isError: true` rather than a protocol error.

Administrative `return_assignment` and `release_reservation` recovery for a
planning reviewer is deliberately report-free. It returns
`planning_review_administratively_returned`, creates no review evidence or
findings, and has no review receipt.

Scoped JSON `coordinator_status` also returns `scope.review_records`, with
independent finding and evidence pages pinned to the returned role-ledger
`review_cursor`. Omitted or JSON-null `review_page` starts at both null item
cursors with limit 128; a non-null page object is accepted only with a canonical
path and `"format": "json"`. Continue with the returned cursor, or restart with
that still-current cursor and null item cursors. A role mutation makes the
cursor stale and returns retryable `stale_review_cursor`, requiring a fresh
first page. Review rows retain explicit report associations and nullable legacy
links without inferring historical attribution.

The existing `scope.findings` list is a deterministic current-only prefix of at
most 128 rows. `finding_count` and `findings_truncated` describe the complete
current partition. Compact status reports those values plus current clean and
changes-requested evidence counts, while complete authored finding detail stays
in JSON review pages. The loopback dashboard remains a bounded, read-only
current-finding consumer. It is not authority for authored report history,
review cleanliness, paging, finding resolution, or submission.

The `dashboard_open` tool returns a service-owned loopback URL. A scoped URL
contains one full workspace provenance key, one project path, and one focus
path. The single MCP widget resource,
`ui://surgeist/dashboard-launcher.html`, opens only a validated loopback URL
through the host link capability.

The package manifests are product source: `.mcp.json` registers the MCP server,
and `.codex-plugin/plugin.json` registers the bundled skills and MCP manifest.
MCP-facing custom profiles are maintained only under `agent-profiles/`; this
repository defines no second custom-profile directory.

Path-based calls resolve exactly one caller worktree from trusted request
metadata, validate it with `gix`, and map its Git common directory to the
logical workspace. Missing, malformed, non-Git, or ambiguous caller metadata
is rejected before mutation. The process directory, repository basename,
display label, and project code provide no caller authority.

## Verification

The package is `surgeist-agent 0.8.0`, compiled with Rust 1.97 and edition 2024.
`Cargo.toml` is authoritative for these values.

All commands use the checked-in lockfile and already-present dependencies:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

`checks/node-tests` performs the locked offline release build, verifies the
current workspace executable, exports its absolute
`SURGEIST_AGENT_MCP_BINARY` path, and then runs the Node suite. Direct Node test
invocations must provide that variable explicitly.

`checks/conformance-comprehensive` and `checks/conformance-stress` are fixed
locked offline gates for their corresponding ignored integration tests. The
accepted check policy requires each gate separately during holistic cycle review
and authorized publication.

Surgeist-owned Rust forbids `unsafe` code.

The conformance guide documents current runner tiers, exact filtering, bounded
diagnostics, and cleanup from the executable harness. Scenario membership and
expected behavior come from current harness source, not a copied catalog or
planning ledger.

## Root Integration Boundary

This leaf repository owns the MCP implementation, local storage contract,
bundled guidance, tests, and published `main` candidate. The root `surgeist`
repository separately owns its gitlink, public facade composition, product API
generator, and generated API audit artifacts. A leaf change does not authorize
root mutation. After a reviewed leaf candidate is published, hand off its exact
commit and additive MCP contract effects; root promotion and API refresh require
a separately authorized root integration cycle.
