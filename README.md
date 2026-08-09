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

The current local schema identity is `surgeist-agent:coordination:v6`. An exact
canonical v5 database is the sole automatic predecessor: it migrates additively
and atomically to v6 before any store or runtime handle is published. Existing
planning-review evidence and findings remain unlinked because migration never
guesses a historical report association. Ordinary hierarchy creation has one
public operation, `coordinator_create`; the server allocates the next canonical
path and no caller supplies a new code or path. Parentless project creation
reads the current allocation cursor from unscoped `coordinator_status`. Child
creation copies the exact authorization and live target allocation cursor from
`coordinator_prompt`.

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
through `<operation> --help`. Role prompts and submissions retain their exact
generation and context digest.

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
in JSON review pages. The loopback dashboard remains its existing bounded,
read-only current-state consumer and does not own review history.

The `dashboard_open` tool returns a service-owned loopback URL. A scoped URL
contains one full workspace provenance key, one project path, and one focus
path. The single MCP widget resource,
`ui://surgeist/dashboard-launcher.html`, opens only a validated loopback URL
through the host link capability.

The package manifests are product source: `.mcp.json` registers the MCP server,
and `.codex-plugin/plugin.json` registers the bundled skills and MCP manifest.
MCP-facing custom profiles are maintained only under `agent-profiles/`; this
repository does not define a `.codex/agents/` profile set.

Path-based calls resolve exactly one caller worktree from trusted request
metadata, validate it with `gix`, and map its Git common directory to the
logical workspace. Missing, malformed, non-Git, or ambiguous caller metadata
is rejected before mutation. The process directory, repository basename,
display label, and project code provide no caller authority.

## Verification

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

The ordinary Rust gate directly executes every validated fast MCP scenario.
Comprehensive directly executes the fast and comprehensive scenario sets;
stress directly executes only the stress scenarios. All named runners select
one stable ID with `SURGEIST_CONFORMANCE_SCENARIO` and print its exact filter.
Tier membership,
frozen C03 handoff IDs, C04 executed generated-pair and transition evidence,
exact seed/prefix reproduction, measured costs, failure-only fixture retention
and cleanup, imperative/Node parity boundaries, and platform-specific
repository-task behavior are documented in the
[conformance guide](docs/conformance.md).

C05 adds one comprehensive imperative overlay,
`replanning-dependency-topology`, for the exact 32-row authority
`TOP-01..10`, `NEG-01..14`, `RPL-01..03`, `RES-03`, and `COV-01..04`.
It executes 28 committed operational receipts through their real public or
cataloged interruption paths, then derives `COV-01`, `COV-03`, and `COV-04`
from their owned authorities and derives `COV-02` only after the completed
non-`COV-02` authority renders byte-identically under reorder. The final report
digest is exactly
`sha256:ded8a7e98216edb7941de6bf2000e628ad1340ea7b6b44008a83f0ff73018ba9`.
The canonical report is rendered in matrix block order and links every row to
its actual result, normalized pre/post public readback, required-readback
binding, and zero-residue cleanup closure; equal evidence renders
byte-identically regardless of input order, while every named receipt, report,
count, ownership, order, digest, and submission-credit mutation is rejected.
Typed canonical receipt material substitutes only exact values admitted by a
sealed runtime provenance record. Its `FixtureIdentity` binds the program's
fixture definition to the prepared workspace and initial Git anchors, while its
per-phase, per-slot facts come from the independently prepared fixture/execution
expectation before candidate observation normalization. The receipt receives
and retains that record; it never derives provenance by copying its candidate.
Unmarked Git and digest evidence remains verbatim and changes the receipt link,
missing, stale, or tampered provenance fails closed, and every `COV` row requires
its matching opaque proof.
Run the exact overlay with:

```sh
SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

The fast, comprehensive, and stress commands above remain mandatory tier
contracts. C05 comprehensive evidence supplements and cannot replace mandatory
fast rows; stress remains supplementary. Every successful C05 run requires
zero residue: no live or reaper-owned child, retained fixture, database sidecar,
or temporary fixture root.

The pre-publication C06 handoff freezes `RPL-04..07`, `REC-01..09`, and
`RES-01/02/04/05` for the C06 structured review-report writer.
No detailed C06 plan exists before C05 publication.
