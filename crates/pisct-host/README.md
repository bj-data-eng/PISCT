# pisct-host

`pisct-host` is the runnable composition boundary for the standalone PISCT
kernels. It elects one local leader through `pisct-runtime`, opens one
`pisct-db` database only after leadership is acquired, and supplies that owner
to `pisct-core` and `pisct-ledger`. Every authenticated runtime session is
served by the typed `pisct-mcp` kernel.

The initial catalog contains exactly six tools:

- `inspect` reads bounded core, repository, and ledger projections, including
  one merged workspace page with independent core/ledger cursors;
- `plan` performs coordinator-owned planning transitions;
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
apply to the whole tool. The six tools expose 22 operations:

| Tool | Operations |
| --- | --- |
| `inspect` | `status`, `read`, `preview` |
| `plan` | `create_project_draft`, `start_draft`, `patch_draft`, `rebase_draft`, `abandon_draft`, `publish_draft`, `establish_lifecycle_basis`, `resolve_finding`, `confirm_candidate`, `abandon_candidate`, `set_project_archived` |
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
frozen evidence, outcome, and exact findings/resolutions.

Workspace discovery merges independently guarded core and ledger name pages;
it does not promise a cross-domain atomic snapshot. Scoped pages carry exact
owner guards, and stale continuation fails instead of mixing states. Planning
purge previews pair their impact and workspace-wide live owners in one core
snapshot. Ledger purge confirms quiescence again inside the host mutation gate.

The host accepts encoded MCP input frames up to 16 MiB. This admits the
repository's adversarial 388-row parity-batch fixture, including multi-kibibyte
row content. It does not imply that every multi-gibibyte batch allowed by the
standalone ledger's semantic limits fits in one transport frame; callers split
larger imports into successive revision-guarded batches.

## Ownership

The runtime owns election, peer authentication, session cancellation, and the
shutdown deadline. MCP owns protocol parsing, discovery, schemas, and request
cancellation. Core and ledger remain the sole owners of their domain
invariants and persistence formats. The host owns only composition, tool
routing, trusted execution-context construction, and serialization of
cross-domain mutations.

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
pisct-host serve --state /absolute/path/to/pisct.db
```

The state path is also the normalized local runtime authority selector; runtime
sidecars are derived from it. Its containing directory must already exist and
meet `pisct-runtime`'s platform security requirements.
