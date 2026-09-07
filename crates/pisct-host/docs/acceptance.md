# Historical 0.1 MCP acceptance

This is the retained 2026-09-05 record for the retired MCP host, not the current
application contract or a current reproduction procedure. Its source paths and
commands refer to the pre-cutover tree at Git revision
`1e53ab91a1633191dad69ea310ff7d5f5b02d5f9`. Inspect that historical tree to recover
the old fixtures; do not run its commands against the CLI-first workspace.
Current invocation and validation guidance is in the
[CLI README](../../pisct-cli/README.md) and [host README](../README.md).

## Recorded public-contract acceptance

The acceptance client in `tests/raw_support/mod.rs`
speaks handcrafted JSON-RPC to the executable. It imports no core/ledger DTOs,
domain constructors, host library, or MCP client. Authored project content is
input; subsequent guards, allocated identities, offers, and continuation
requests come from public responses. Every started host is closed and joined.

`tests/agent_journeys.rs` exercises planning and explicit
confirmation, frozen review evidence, cold role resumption, workspace-qualified
R01/R02 identities, stale-context recovery, purge blockers and guarded retry,
restart/V01 reuse, all ledger column kinds, paging, and oversized content.
The existing attestation journey additionally covers changes requested,
same-version W02/R02 rework, exact finding resolutions, and all seven
attestations. Other retained integration tests cover passive repository
evidence, cancellation, and leader/follower parity.

The hand-authored `tests/fixtures/operations.json` and
`tests/fixtures/selectors.json` are executable protocol
documentation. `wire_fixtures.rs` checks 57 shapes against real MCP decoding:
the original 22 operations, four status scopes, twelve read selectors, four previews,
and every role-outcome family. It compares this inventory with the advertised
schemas, rejects unknown fields and old envelopes, and checks that malformed
requests did not create planning or ledger state. Valid absent-scope requests
must not terminate the owner.

These tests establish information completeness for specified deterministic
journeys, not reliable behavior by every possible model or correctness of all
possible command sequences. Contextual invariants remain constructor- and
owner-enforced; schema admission alone does not establish lifecycle authority.

## Measured protocol cost

Measured on 2026-09-05 with the six-tool catalog. Counts include complete
JSON-RPC request/response lines, including metadata and newline framing.
First-create and complete-journey totals include discovery; cold resumption and
recovery are separately measured segments, not whole-session totals.

| Segment | Calls | Request bytes | Response bytes |
| --- | ---: | ---: | ---: |
| Full catalog only | 1 | 251 | 326,930 |
| First project creation, including discovery | 3 | 1,451 | 327,367 |
| Cold project and role resumption | 2 | 800 | 4,136 |
| Conflicting stale write plus directed context read | 2 | 886 | 2,208 |
| Complete planning journey | 32 | 15,221 | 363,900 |
| Workspace-qualified role and purge journey | 35 | 16,452 | 363,284 |
| 388-row ledger journey | 18 | 242,348 | 639,691 |
| Oversized-content / 1,024-row journey | 10 | 173,132 | 472,376 |

The catalog is the dominant first-use cost; a six-tool surface is not a claim
that its complete schemas are small. Resumption does not require reloading it.
Measurements are reproducible fixture observations, not universal cost bounds.

The 388-row acknowledgement is 33,928 bytes. A complete 1,024-row
acknowledgement is 97,493 bytes and succeeds despite exceeding the default
navigation cap. An 8,192-byte-budget page defers a large escaped-text row in a
997-byte response; its exact read returns all 44,356 encoded bytes even when
the request specifies a one-byte navigation budget. The continuation presents
the next allocated row without skipping or repeating the deferred row.

## Historical reproduction (pre-cutover tree only)

From the repository root, with already-present tooling:

```sh
CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 \
  pisct run --timeout-seconds 900 -- \
  cargo test --offline --locked -p pisct-host \
  --test agent_journeys --test wire_fixtures -- --nocapture
```

Tests require permission to create local loopback listeners and their own
temporary repositories/processes; they require no external network. The full
validation also runs separate default and `json-schema` domain suites,
warning-denying Clippy with unsafe code forbidden, formatting, and dependency
inspection. The current cutover adds `plan.generate` as operation 23, covered by
the generation journeys. Domain schemas remain optional;
supporting database, state-machine, Git, and runtime kernels gain no schema
dependency.
