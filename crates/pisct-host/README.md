# pisct-host

`pisct-host` is the runnable composition boundary for the standalone PISCT
kernels. It elects one local leader through `pisct-runtime`, opens one
`pisct-db` database only after leadership is acquired, and supplies that owner
to `pisct-core` and `pisct-ledger`. Every authenticated runtime session is
served by the typed `pisct-mcp` kernel.

The initial catalog contains exactly six tools:

- `inspect` reads bounded core, repository, and ledger projections, including
  one merged workspace page with independent core/ledger cursors;
- `plan` performs coordinator-owned planning transitions and writes a fixed generated snapshot;
- `action` checks out, submits, or returns one exact role attempt and records
  one coordinator-owned yes/no attestation;
- `ledger` creates a typed ledger or applies one atomic batch;
- `repository` confirms passive repository attachment changes;
- `purge` confirms an exact planning or ledger purge after a separate preview.

The host exposes no raw database access, universal core command/query escape
hatch, script-specific import API, target-repository executor, or managed-effect
tool. It never invokes guidance or runs a target-repository command. Large
tabular inventories use the ordinary typed ledger batch operation.

All passive reads and previews belong to `inspect`; a tool's MCP annotations
apply to the whole tool. The six tools expose 23 operations:

| Tool | Operations |
| --- | --- |
| `inspect` | `status`, `read`, `preview` |
| `plan` | `create_project_draft`, `start_draft`, `patch_draft`, `rebase_draft`, `abandon_draft`, `publish_draft`, `establish_lifecycle_basis`, `resolve_finding`, `confirm_candidate`, `abandon_candidate`, `set_project_archived`, `generate` |
| `action` | `checkout_role`, `submit_role`, `return_role`, `answer_attestation` |
| `ledger` | `create`, `apply_batch` |
| `repository` | `confirm` |
| `purge` | `confirm` |

Requests use `{op, request}`; successful structured content uses `{op, value}`.
No old envelope or removed operation name is accepted. Each operation and
selector has a concrete schema with local references, not an opaque object.

Start with scoped status, then follow addressed reads. Planning status defaults
to accepted planning, never a draft; draft selection is explicit. Whole
published revisions and their clauses remain exact reads. Candidate packages
and role assignments are readable frozen evidence, not private encoded bytes.
Publication and checkout return compact acknowledgements and read selectors.
A role handoff needs only `{workspace, attempt}`; its project is derived from
that qualified identity. Role reads return the current epoch, disposition,
frozen assignment, compact completion, and exact findings/resolutions. Submission
remains nullable and keeps its existing variant names. Implementation completion
includes attempt, status, verification, and span count; full commit/tree/blob
evidence is available through `evidence_read` after completion. The explicit
workspace-qualified `read` selector `role_evidence` also permits an exact read of
a retained unsubmitted record. It preserves frozen source bases, review documents,
and complete submitted spans, while continuing to omit storage-only assignment
repository-span bases from the readable assignment. It never observes today's
repository as a replacement for frozen evidence. `select.accepted_review` links
accepted planning to its actual retained successful review attempt, or is null
when an older purge erased that anchor. An unavailable current candidate returns
a fresh project-status recovery link; canonical document selectors are unchanged.

After first acceptance, status may return `preparation` for initial lifecycle
establishment. Follow its source-inspection links, supply independently known
check-policy, toolchain, and configuration inputs, and use the returned project,
epoch, and source basis with `plan.establish_lifecycle_basis`. Preparation is not
a ready action or a completed request. Unknown source authority remains a
reconciliation blocker and never offers initial establishment.

Workspace discovery merges independently guarded core and ledger name pages;
it does not promise a cross-domain atomic snapshot. Scoped pages carry exact
owner guards, and stale continuation fails instead of mixing states. Planning
purge previews pair their impact and workspace-wide live owners in one core
snapshot. Ledger purge confirms quiescence again inside the host mutation gate.

## Response-driven navigation

An inspection request contains a closed selector and an optional navigation
budget. For example, these are `tools/call` arguments for `inspect`:

```json
{
  "op": "status",
  "request": {
    "selector": {
      "kind": "planning",
      "target": {"project": {"workspace": "example", "project": "P01"}}
    }
  }
}
```

Start with `status/workspaces` when no workspace is known, or
`status/workspace` to discover its projects or ledgers. Planning status exposes
separate navigation for children, actions, live owners, and relationships.
Follow returned `read`, `select`, and `next` requests by copying them into
`inspect`; do not reconstruct their guards. A continuation preserves its owner,
source, collection, and guard. Independent core and ledger cursors are not a
combined transaction snapshot.

Navigation cursors are not durable bookmarks across replacement of the server
binary or its compiled workflow declaration: begin a fresh status read after
such a replacement. Project epochs do not encode declaration changes. Exact
published revision/clause addresses remain durable; ordinary same-binary
restart recovery is covered by the acceptance tests.

Navigation defaults to 32 entries, at most 128, with `budget_bytes` defaulting
to 65,536 and adjustable up to 1,048,576. Accounting includes the encoded
operation result, metadata, continuations, escaped request ID, and a conservative
allowance for JSON-RPC/MCP framing. Pages stop at entry boundaries. An entry too
large to inline is returned as a `deferred` exact-read request, never clipped or
silently skipped. Metadata that cannot fit causes a read-only resource-limit
failure; the caller can increase the budget.

Exact document, clause, row, assignment, candidate-package, and explicitly
addressed evidence reads retain their domain bounds, outside the navigation
cap. A semantic document-byte limit is not a JSON-wire byte limit. Reviewer
packages remain complete frozen evidence or fail; they never become an omission
list. Ledger table pages carry the exact definition needed to interpret rows,
and continuations retain that revision. Mutation acknowledgements are not
navigation pages: even a successful 1,024-row batch retains every allocated
identity and guard rather than becoming a post-commit budget error.

## Typed inspection client

`pisct_host::inspection::Client` consumes an already-connected
`pisct_mcp::Client` and exposes only `inspect` and joined `shutdown`. Runtime
discovery, transport establishment, deadlines, and received-frame limits remain
caller-owned. Choose the frame limit for the requested encoded evidence; a
semantic document limit is not its JSON-wire size.

```no_run
use pisct_host::inspection::{Client, Outcome, Request, Response, StatusResult};

async fn inspect_workspaces(protocol: pisct_mcp::Client) -> Result<(), pisct_mcp::ClientError> {
    let client = Client::new(protocol);
    let response = client.inspect(&Request::workspaces(), &pisct_mcp::Shutdown::new()).await?;
    if let Outcome::Success(Response::Status(value)) = response {
        if let StatusResult::Workspaces(page) = *value {
            for workspace in page.workspaces() {
                println!("{}", workspace.name());
            }
        }
    }
    client.shutdown().await?;
    Ok(())
}
```

`Request` reuses the server's closed status/read/preview selectors. Returned
links provide `request()` and `into_request()` without reconstructing JSON or
guards. `Response` uses owner-defined received views, with typed document,
review, assignment, relationship, repository, and ledger getters. Received
views share field declarations with produced views but cannot become authority
snapshots or command inputs. Application failures retain typed `Failure` and
`Recovery`; protocol/transport failures remain `pisct_mcp::ClientError`.

The client neither retries nor mutates automatically. It adds no directory,
history inventory, tool operation, storage family, or dashboard authority.

## Recovery and authority

Failures retain `{domain, kind, message, retryable}` and may include typed
`recovery`. `retry_original_unchanged` means repeat the original request without
editing its epoch or payload. `inspect` supplies a complete read-only request
for current context, an assignment disposition, or a blocking preview.
`inspect_all` supplies all independent guard or blocking-owner reads needed for
generation recovery. It does not claim one cross-project snapshot. Recovery
never changes an epoch, retries a mutation, returns an owner, or confirms a
candidate automatically.

Ready action offers carry exact submission parameters from the readiness
snapshot. They are choices, not reservations. A role is addressed once by
`{workspace, attempt}`; `submit_role` additionally supplies the observed epoch
and typed outcome, while `return_role` supplies the epoch and reason. A role
read distinguishes `submit_or_return`, `return_only`, and `terminal`; old
assignments cannot regain authority by receiving a fresh epoch. A committed
result's historical epoch remains distinct from a subsequent observation.

The host accepts encoded MCP input frames up to 16 MiB. This admits the
repository's adversarial 388-row parity-batch fixture, including multi-kibibyte
row content. It does not imply that every multi-gibibyte batch allowed by the
standalone ledger's semantic limits fits in one transport frame; callers split
larger imports into successive revision-guarded batches.

## Accepted project generation

`plan.generate` writes one Markdown document at
`<registered-root>/plans/<workspace>/Pnn.md`. Supply the project and its observed
epoch from planning status, then choose a workspace-local repository by name and
obtain its current attachment revision with `inspect.read/repository`:

```json
{
  "op": "generate",
  "request": {
    "project": {"workspace": "example", "project": "P01"},
    "epoch": 7,
    "repository": "source",
    "repository_revision": 1
  }
}
```

The numbers above are illustrative, never substitute guards for a live project.
The destination is generator-owned: different bytes, including local edits, are
atomically replaced; identical bytes are left untouched. No arbitrary destination
or filesystem root is accepted. The `plan` tool therefore advertises mutating,
potentially destructive, open-world behavior. `inspect` remains read-only.

Core captures accepted documents and relationships in one guarded snapshot;
drafts, candidates, and unrelated history never enter the export. The pure
[`pisct-generation`](../pisct-generation/) library supplies canonical Markdown.
The host validates the destination, rejects conflicting live assignments and
unsafe filesystem paths, and writes through one awaited blocking job inside
the mutation gate. Cancellation after admission does not detach the job.

Snapshot and rendered-output limits each default to 64 MiB and can be configured
with `HostConfig::with_generation_limits`; they are not navigation budgets or
persisted review limits. Oversized output fails without truncation or replacement.
The response is a compact acknowledgement with captured identities, a
repository-relative destination, bytes, selected-document count, and `written`
or `unchanged`. It does not return the Markdown body or create persisted receipts.
After an uncertain write acknowledgement, retry the original request unchanged.
A later project or attachment revision makes that request stale.

Generation is available whenever accepted planning exists, including before
the final lifecycle step. It never changes planning, source adoption, or lifecycle
state. The coordinator still checks and commits the result, then separately
answers the generation attestation when ready. That attestation retains its
declared-scope Git checks; generation never silently extends those scopes.

Filesystem checks provide optimistic stability for trusted local repositories,
not isolation against hostile concurrent filesystem replacement. Errors after
atomic replacement identify an uncertain outcome; pre-replacement errors leave
the previous document intact. No alternate generation path owns these writes.

## Ownership

The runtime owns election, peer authentication, session cancellation, and the
shutdown deadline. MCP owns protocol parsing, discovery, schemas, and request
cancellation. Core and ledger remain the sole owners of their domain
invariants and persistence formats. The host owns only composition, tool
routing, trusted execution-context construction, constrained generated-file writes,
and serialization of cross-domain mutations.

Discovery exposes native JSON Schema 2020-12 from the actual domain wires.
Optional domain schema features do not alter stored bytes or constructor-owned
invariants. Every operation uses typed exhaustive dispatch without JSON
round-tripping or string-tag reconstruction. Core supplies action offers and
exact next attempt numbers from the same snapshot as readiness; offers neither
reserve work nor bypass mutation guards.
Attestation prompts translate their stable logical guidance identity through
one host registry; only the displayed skill spelling changes when that mapping
is renamed. A recorded yes is described as attested, never verified.

All mutating tools pass through one host-owned FIFO mailbox. Session
cancellation drops the MCP invocation future; an admitted mutation continues
to reconciliation and remains supervised. Runtime shutdown first closes
session admission, drains the mutation mailbox, and then always shuts down and
joins both domain owners. Any early owner exit fails the direct session and
drives that same cleanup path. Core performs the final passive Git shutdown
before the shared database is released.

## Process entry point

```text
pisct-host serve [--state /absolute/path/to/pisct.db]
```

State selection is centralized in this application layer and uses the first
present source: explicit `--state`, absolute `PISCT_STATE`, absolute
`XDG_DATA_HOME` plus `pisct/state.db`, then the platform user-data location.
The macOS default is `~/Library/Application Support/pisct/state.db`; the Linux
default is `~/.local/share/pisct/state.db`; Windows remains beneath absolute
`LOCALAPPDATA`. Relative environment values fail instead of silently falling
through.

The state path is also the normalized local runtime authority selector; runtime
sidecars are derived from it. Explicit paths and `PISCT_STATE` retain the
library contract that their secure containing directory already exists. For a
default selection only, startup may create the single `pisct` application
directory with private `0700` Unix permissions. It does not recursively create
the data base and rejects symbolic links, non-directories, redirected paths,
insecure parents, or an existing redirected state file before host startup.
`--help` and `--version` do not resolve state or start the host.

See [public-contract acceptance](docs/acceptance.md) for executable examples,
coverage boundaries, response-size measurements, and reproduction commands.
