# P10 Transport Boundary Corrections Specification

## P10-S00. Authority and outcome

This specification defines one `surgeist-agent` initiative correcting three
confirmed transport-boundary defects. Source remains authoritative for unchanged
behavior. A reviewed current cycle plan will own task ordering, exact commands,
and implementation commits.

P10 has one implementation cycle in this repository. It needs no implementation
sequence because there is no later cycle or cross-repository dependency.

P10 makes malformed JSON-RPC observable, gives leader and follower MCP input the
same byte ceiling, and makes the documented dashboard method contract match its
existing read-only HTTP behavior.

## P10-S01. Scope and non-goals

P10 is owned entirely by this repository. It may change the MCP line transport,
shared-runtime stdio admission, dashboard method tests, README, dashboard
documentation, the bundled coordination skill's dashboard description, and
directly coupled tests.

P10 does not change tool inventory or schemas, request authority, lifecycle or
review semantics, persistence, dependencies, features, MSRV, dashboard routes or
mutation authority, root or sibling repositories, or the absolute prohibition on
Surgeist-owned `unsafe`. It adds no migration or compatibility path.

## P10-S02. Confirmed current evidence

| Defect | Confirmed cause | Required regression behavior |
| --- | --- | --- |
| Malformed JSON is discarded | `StatelessIoTransport::receive` clears a line when `PreservedJson` deserialization fails and emits nothing. A production stdio probe with one malformed line exits with zero stdout bytes. | Invalid JSON returns MCP `ParseError` (`-32700`) with the unreadable `id` member omitted, then a following valid request remains serviceable. |
| Leader stdio is unbounded | Followers wrap authenticated MCP input in `BoundedLineReader` at 2 MiB; `LeaderRuntime::serve_stdio` passes direct stdin to the same line-buffering transport without that wrapper. The unbounded accumulator is the repository-owned transport, not RMCP's default async-RW transport. | Direct leader stdio accepts a complete line containing exactly 2 MiB before LF and rejects 2 MiB plus one byte without unbounded accumulation. |
| Dashboard methods disagree with docs | Routing accepts `GET` and `HEAD`, response writing suppresses `HEAD` bodies while retaining GET content length, and `Allow` advertises both; the README, dashboard documentation, and bundled coordination skill say GET-only. | The public contract states `GET` and `HEAD`; a `HEAD` response matches the corresponding GET status and headers, advertises the GET body length, and contains no body. |

No corrective implementation has been attempted. Diagnosis used no source
instrumentation and left no diagnostic residue.

## P10-S03. MCP line-transport contract

`StatelessIoTransport` remains the owner of newline-delimited JSON-RPC admission.
Syntactically invalid JSON must produce the canonical RMCP
`ErrorData::parse_error("Parse error", None)` response with the unreadable `id`
member omitted, as required by the pinned MCP 2026-07-28 error model. This is
distinct from `InvalidRequest` (`-32600`) for well-formed JSON with an invalid
JSON-RPC shape and from `InvalidParams` (`-32602`) after request admission.

After sending a parse error, the transport clears only the rejected complete line
and continues reading the same session. Empty lines retain their existing ignored
behavior. A write failure or input I/O failure retains the existing fail-closed
session termination.

Every production path into the line transport has the same 2 MiB pre-LF ceiling.
`StatelessIoTransport::new` must install the existing bounded-reader semantics so
every `CoordinationService::serve` caller, including direct leader stdio and
authenticated followers, reaches one bound: LF resets the counter, the delimiter
is not charged, exactly 2 MiB is accepted, and the next non-LF byte returns
`InvalidData` and ends the session. Remove the redundant follower-only wrapping;
no oversized line is parsed or dispatched.

The correction adds no public Rust type, dependency, alternate transport, or new
limit. It reuses the single existing `MAX_MCP_MESSAGE_BYTES` authority and keeps
leader/follower request semantics aligned.

## P10-S04. Dashboard HTTP contract

The loopback dashboard is a read-only `GET`/`HEAD` surface on its existing routes.
`HEAD` uses the same routing, selection, status, content type, security headers,
cache headers, and content length as `GET`, but sends no response body. The
`Allow` header remains `GET, HEAD`. Other methods expose no mutation and retain
their existing fail-closed route behavior.

README, dashboard documentation, and `skills/coordination/SKILL.md` must say
`GET`/`HEAD`, not GET-only. No route, query, response model, projection, UI
behavior, or dashboard mutation authority changes.

## P10-S05. Implementation and test outline

- `src/coordination/protocol_transport.rs` owns the universal line bound and parse
  error response. `src/coordination/shared_runtime/mod.rs` removes the
  follower-only bound while `leader.rs` continues through
  `CoordinationService::serve`; no parallel stdio implementation is added.
- `src/coordination/mcp_tests/protocol_admission.rs` adds a raw-byte session test
  named for malformed JSON returning `-32700` and preserving the following valid
  request. Existing request-shape ordering coverage continues to prove `-32600`.
- `tests/coordination_runtime_contract.rs` starts isolated production leader
  processes with piped stdio. One sends a complete line with exactly 2 MiB before
  LF and observes a JSON-RPC response; another sends 2 MiB plus one and observes
  bounded session termination without dispatch. These tests bypass any client-side
  protocol-line preflight.
- `src/coordination/dashboard.rs` uses its real loopback request helper to compare
  GET and HEAD status and headers and prove the HEAD body is empty. Existing
  unsupported-method coverage remains authoritative.
- `README.md`, `docs/dashboard.md`, `skills/coordination/SKILL.md`, and their
  existing source-contract assertions adopt the tested `GET`/`HEAD` wording.

## P10-S06. Compatibility and evidence

The Rust public front door, MCP tool schemas, database schema, dependencies,
features, and MSRV are unchanged. Protocol behavior is a corrective tightening:
malformed JSON gains the standard parse-error response and over-limit direct
stdio input is rejected consistently with follower input. Dashboard documentation
is corrected to existing behavior.

Focused evidence must include:

1. a raw malformed JSON line receives `-32700` with no `id` member and a following
   valid request succeeds;
2. well-formed malformed request objects still receive `-32600`;
3. direct leader input accepts exactly 2 MiB before LF and rejects 2 MiB plus one;
4. follower bounded-input regressions remain green;
5. dashboard GET/HEAD pairs have equal status and headers, the HEAD body is empty,
   and unsupported methods remain non-mutating; and
6. README, dashboard documentation, and the bundled coordination skill agree with
   the tested method contract.

## P10-S07. Initiative acceptance

P10 is complete when all three defects have the behavior in P10-S03 and P10-S04,
focused tests prove P10-S06, the full offline test and lint gates pass, every
Surgeist-owned Rust file remains free of `unsafe`, documentation contains no
GET-only dashboard claim, and no unrelated product or architectural change is
present.
