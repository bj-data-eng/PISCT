# PISCT Engineering Invariants

These constraints apply whenever the complete workflow or worker loads this
reference. Target-repository policy may be stricter and owns mutable product
facts; it never weakens these boundaries.

## Product And Ownership

PISCT coordinates Project, Initiative, Sequence, Cycle, and Task work without
assuming a language, package layout, repository family, or integration topology.
The target repository owns its product, architecture, components, dependencies,
features, commands, compatibility, and deployment facts.

- Derive ownership from committed policy, manifests, source, dependency metadata,
  and configured checks at the reviewed revision. Never cache that inventory in
  PISCT guidance.
- A worker writes only the named repository scopes in its frozen assignment.
  Workspace placement, Codex identity, branch, or worktree does not transfer
  ownership. Cross-repository work becomes a complete handoff.
- Add a component only for a durable boundary. Each component exposes one
  intentional front door; avoid grab bags, private reach-through, duplicated
  conversions, convenience dependencies, and cycles.
- Dependencies remain directional and acyclic. Adapters and conversions live at
  the boundary selected by current architecture and policy.
- Prefer boundaries whose invariants are explainable, testable by their owner,
  source-backed, and cheaper to coordinate over time.

Public APIs, internals, tests, documentation, commands, defaults, and errors are
all product quality.

## Models And Public APIs

For Rust model or API work, load `rust-modeling-guide.md`; use
`$pisct:rust-modeling` only as a standalone entry point. Rust-specific rules do
not make Rust a requirement for other targets.

The model must make ownership, phases, invariants, transitions, errors, and
capabilities explicit. Keep invalid states unconstructable, conversions narrow
and owned, symbolic values unresolved until their owner has context, and fake
and production semantics aligned. Prefer semantic types and errors; use traits,
enums, typestates, and newtypes only when their constraints justify them.

Public surfaces follow these rules:

| Decision | Requirement |
| --- | --- |
| Front door | Expose the repository's intentional public entry point; keep internals private. |
| Compatibility | Classify each public change as additive, breaking, or internal. |
| Review | Include affected exports, protocol shapes, implementations, errors, features, defaults, docs, and examples. |
| Artifacts | Source is authority; refresh generated API evidence only with its owning generator. |
| Verification | Run configured source-derived API, semver, feature, and compatibility checks. |

Avoid public fields that prevent later invariant enforcement and half-modeled
feature states that expose unsupported combinations.

## Absolute Unsafe Prohibition

PISCT-owned Rust contains no executable `unsafe`, with no approval escape. Owned
code includes repository-authored and generated libraries, binaries, build
scripts, macros, tests, examples, benches, and compiled fixtures. Dependency
internals are outside ownership but must be consumed through safe APIs.

- Never write, retain, propose, plan, approve, or allow unsafe blocks,
  functions, traits, impls, externs, attributes, mutable statics, or lint policy
  that permits them.
- Preserve or add `#![forbid(unsafe_code)]` when repository policy and scope allow.
- Redesign an interface that appears to require unsafe or return a blocker;
  never request an exception.
- Scan the complete owning Rust source at final verification. Any executable
  match blocks completion even when pre-existing.

## Dependencies And Compatibility

- Prefer already-owned workspace or repository dependencies. Justify a new
  dependency by API need, ownership layer, license/advisory posture,
  compatibility, optionality, artifact cost when relevant, and cycle risk.
- Preserve configured host/backend/executor and feature boundaries. Run the real
  feature matrix; do not assume all combinations or `--all-features` are valid.
- Preserve the declared MSRV and configured platform/language compatibility.
- Run repository dependency-policy checks. Never bypass CI, credentials,
  advisories, network controls, or policy to clear a gate.

## Tests And Generated Artifacts

Load `testing.md` whenever behavior or tests change. The owning repository tests
its behavior; a separate integration repository tests composition only when
current source establishes that topology.

- Behavior changes require focused regression evidence through the smallest real
  front door, including applicable edge and failure paths.
- Test doubles preserve relevant validation, mutation, ordering, lifecycle,
  events, errors, cancellation, capabilities, and cleanup. Interaction counts
  are assertions only when interaction is the observable contract.
- Async evidence waits for observable state with a bounded diagnostic deadline;
  arbitrary sleeps are valid only when elapsed time is the contract.
- Run configured feature, platform, snapshot, parity, fuzz, generator, and
  dependency checks when applicable. An invalid broad command requires the exact
  reason and documented valid matrix, not silence.
- Change generated files only through their owner and commit expected inputs and
  outputs together. Explain every snapshot, fixture, API, binding, or generated
  delta; never weaken an oracle to make it green.

## Change And Clippy Hygiene

- Preserve unrelated work. Inspect status, changed-file inventory, detailed diff,
  and commit range before review or publication. Keep secrets, credentials,
  build output, editor files, and runtime residue out of Git.
- Do not edit another repository, nested checkout, dependency pin, or integration
  pointer unless the assignment names it.
- Report an out-of-range defect as an observation or owning-repository handoff;
  it does not expand the task. Executable owned unsafe is the sole exception and
  blocks completion.
- For Rust governed by adopted Clippy policy, Required warning-denied checks must
  pass and applicable Advisory diagnostics and review markers must be inspected.
  Use `$pisct:clippy` for configuration precedence, probes, classification, and
  markers. Never alter policy, suppress output broadly, or use a candidate config
  to clear an implementation or review gate.

## External Software Acquisition

No agent may acquire or enable external software without explicit permission for
that exact software and scope. Implementation, debugging, testing, review,
validation, build, or publication authority is not installation authority.

Acquisition includes package or dependency installs and updates, toolchains,
binaries, scripts, plugins, MCP servers, extensions, services, containers,
models, bootstrap commands, vendoring, source builds, and downloaded executables,
even in temporary environments or caches. Authorized fetch or publication of the
in-scope Git repository is not installation.

Before a command that could acquire dependencies, prove it uses already-present
artifacts and select offline, locked, frozen, or no-fetch mode. If required
software is absent, use an installed equivalent or request permission naming the
software, source, constraint when known, scope, and need. Without permission,
return a missing-tooling blocker.

Execute authorized noninteractive tests, builds and subprocess-producing probes
through `$pisct:process`. Repository policy still owns commands and long-running
service shutdown. Close exact owned sessions; unknown ownership is a blocker,
never a kill target. Cleanup failure is distinct from correctness failure.

After unauthorized acquisition, stop; safely remove only the exact agent-created
installation, report it, and invalidate every gate that relied on it.
