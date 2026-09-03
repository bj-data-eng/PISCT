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
- `repository` previews or confirms passive repository attachment changes;
- `purge` confirms an exact planning or ledger purge after a separate preview.

The host exposes no raw database access, universal core command/query escape
hatch, script-specific import API, target-repository executor, or managed-effect
tool. It never invokes guidance or runs a target-repository command. Large
tabular inventories use the ordinary typed ledger batch operation.

The merged workspace page reports whether each name is present in planning,
ledger state, or both. Its continuation cursor carries independent
`core_after` and `ledger_after` fields so either standalone domain can advance
without skipping names that exist only in the other. Both domains enforce the
same canonical workspace-name language.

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

Discovery exposes closed tagged action and success unions and a canonical
role-attempt authority string. Role and attestation operations, action
authority, and provider-neutral execution/completion inspection use exact typed
host adapters. Other initial planning, repository, purge, and ledger routes
retain their object adapters until their owning domains expose schema seams.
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
