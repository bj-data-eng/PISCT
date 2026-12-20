---
name: invariants
description: Apply shared PISCT engineering invariants for ownership, safe Rust, dependencies, compatibility, generated artifacts, change hygiene, software acquisition, and process cleanup. Use during implementation, review, or coordinated delivery; the caller retains task and lifecycle authority.
---

# PISCT Engineering Invariants

Apply these constraints to engineering work. The caller owns authorization,
repository and file scope, deliverables, review cadence, commits, and publication.
Committed repository policy may be stricter and owns mutable product facts; it
never weakens these boundaries.

## Product And Ownership

Derive product, architecture, component, dependency, feature, command,
compatibility, and deployment facts from the current repository's committed
policy, manifests, source, dependency metadata, and configured checks. Do not
cache that inventory in this skill.

- Write only within the repositories and scopes authorized by the caller.
  Workspace placement, Codex identity, branch, or worktree does not transfer
  ownership. Treat work in another repository as separately authorized work or
  a handoff.
- Add a component only for a durable boundary. Give each component one
  intentional front door; avoid grab bags, private reach-through, duplicated
  conversions, convenience dependencies, and cycles.
- Keep dependencies directional and acyclic. Put adapters and conversions at
  the boundary selected by current architecture and policy.
- Prefer boundaries whose invariants are explainable, testable by their owner,
  source-backed, and cheaper to coordinate over time.

Public APIs, internals, tests, documentation, commands, defaults, and errors are
all product quality.

## Models And Public APIs

For Rust model or API work, use `pisct:rust-modeling`. That technical discipline
does not expand the caller's authority or require Rust in other targets.

Make ownership, phases, invariants, transitions, errors, and capabilities
explicit. Keep invalid states unconstructable, conversions narrow and owned,
symbolic values unresolved until their owner has context, and fake and production
semantics aligned. Prefer semantic types and errors; use traits, enums, typestates,
and newtypes only when their constraints justify them.

Name APIs for their semantic roles. Do not use version or temporal qualifiers
solely to distinguish successive designs; retain them for domain,
protocol, format, lifecycle, or required external-contract distinctions.

Expose intentional public front doors and keep internals private. Classify a
change as additive, breaking, or internal, then inspect affected exports,
protocol shapes, implementations, errors, features, defaults, documentation,
and examples. Refresh API artifacts through their owner and run applicable
configured API, SemVer, feature, and compatibility checks. Do not expose fields
that bypass invariants or feature states admitting unsupported combinations.

## Absolute Unsafe Prohibition

PISCT-governed Rust contains no executable `unsafe`, with no approval escape. This
covers repository-authored and generated libraries, binaries, build
scripts, macros, tests, examples, benches, and compiled fixtures. Dependency
internals are outside this prohibition but must be consumed through safe APIs.

- Never write, retain, propose, plan, approve, or allow unsafe blocks,
  functions, traits, impls, externs, attributes, mutable statics, or lint policy
  that permits them in PISCT-governed Rust.
- Preserve or add `#![forbid(unsafe_code)]` when repository policy and the
  caller's authorized scope allow the edit.
- Redesign an interface that appears to require unsafe or return a blocker;
  never request an exception.
- Scan the complete PISCT-governed Rust source at final verification. Any
  executable match blocks completion even when pre-existing.

For repositories not governed by PISCT, follow their authoritative safety policy;
this skill does not invent permission to alter it.

## Dependencies And Compatibility

Establish once per project: does it require backward compatibility, and with
what? Reuse the decision in `AGENTS.md`; if absent, inspect existing contracts
and resolve remaining product choices with the user. Record the decision there,
including the supported contracts and versions or an explicit absence of
obligations. Revisit only when requirements change. A pre-1.0 version alone does
not answer this question. In a read-only assignment, report a missing decision
to the caller instead of editing policy. Add or retain compatibility shims and
migration machinery only for the recorded obligations.

- Prefer already-owned workspace or repository dependencies. Justify a new
  dependency by API need, ownership layer, license and advisory posture,
  compatibility, optionality, artifact cost when relevant, and cycle risk.
- Preserve configured host, backend, executor, and feature boundaries. Run the
  real feature matrix; do not assume every combination or `--all-features` is
  valid.
- Preserve the declared MSRV and configured platform or language compatibility.
- Run applicable repository dependency-policy checks. Never bypass CI,
  credentials, advisories, network controls, or policy to clear a gate.

## Tests And Generated Artifacts

Use `pisct:testing` whenever behavior or tests change. It owns independent
oracles, focused RED/GREEN evidence, faithful doubles, and deterministic waits;
the caller still owns mutation and command scope. The owning repository tests
its behavior. A separate integration repository tests composition only when
current source establishes that topology.

- Run configured feature, platform, snapshot, parity, fuzz, generator, and
  dependency checks when applicable. If a broad command is invalid, report the
  exact reason and use the documented valid matrix.
- Change generated files only through their authoritative owner and keep
  expected inputs and outputs together. Explain every snapshot, fixture, API,
  binding, or generated delta; never weaken an oracle to make it green.

## Change And Clippy Hygiene

- Preserve unrelated work. Inspect status, changed-file inventory, detailed
  diff, and the relevant commit range before handoff, review, or publication.
  Keep secrets, credentials, build output, editor files, and runtime residue out
  of Git.
- Do not edit another repository, nested checkout, dependency pin, or integration
  pointer unless the caller explicitly authorizes it.
- In the code a change touches, remove code that nothing can reach, a default
  arm included: no caller, input, configuration or test, with the public
  surface and outside callers counted. An input check at a boundary that
  outside callers can reach stays. An internal parameter that every caller
  fills is not optional. A mutant that survives because its branch cannot be
  reached means the branch is removed.
- Every changed text file ends with one newline; a generated file gets it from
  its generator, which is fixed within scope or reported. When an item is
  inserted beside a documented one, each doc comment still describes the item
  it sits on.
- Report an out-of-scope defect as an observation or owning-repository handoff;
  it does not expand the task. Executable unsafe in PISCT-governed Rust is the sole
  exception and blocks completion.
- For Rust governed by adopted Clippy policy, Required warning-denied checks
  must pass and applicable Advisory diagnostics and review markers must be
  inspected. Use `pisct:clippy` for configuration precedence, probes,
  classification, and markers. Never alter policy, suppress output broadly, or
  use a candidate configuration to clear an implementation or review gate.

## Downloads And Software Acquisition

Task-relevant documentation, license/notice text, and other non-executable
reference material may be downloaded without separate approval. Prefer exact
authoritative sources and already-present files; retrieve only what the task
needs. This does not authorize execution, installation, unrelated writes, or
changing a read-only assignment. Explicit network or download restrictions still
apply.

External software requires explicit approval for the software and acquisition
scope. Approval in a user-approved plan or earlier instruction is sufficient
at acquisition time; do not ask again when the planned acquisition remains within
that approval. A proposal or incidental mention is not approval. Ask only for an
uncovered acquisition or a change outside the approved scope, source, or version
constraints; respect later restrictions or withdrawn permission. Download
approval does not authorize installation or enabling software unless covered too.
General implementation, testing, review, or publication authority alone is not
software-acquisition authority.

Approval to add a dependency covers package-manager retrieval of its required
dependency graph within the stated constraints, not unrelated tools or upgrades.

Acquisition includes package or dependency installs and updates, toolchains,
binaries, scripts, plugins, MCP servers, extensions, services, containers,
models, bootstrap commands, vendoring, source builds, and downloaded executables,
even in temporary environments or caches. Authorized fetch or publication of the
in-scope Git repository is not installation.

Classify by intended use, not extension: scripts or source bundles for execution,
building, or vendoring are software, not reference-file downloads.

Before acquisition, match the software and operation to existing approval.
Complete approved acquisition as a bounded setup step, then validate with
already-present artifacts and offline, locked, frozen, or no-fetch mode. If
required software is absent and not approved, use a permitted installed equivalent
or request permission naming the software, source, constraint when known, scope,
and need. Without permission, return a missing-tooling blocker.

Execute authorized noninteractive tests, builds, and subprocess-producing probes
through `pisct:process`. Repository policy still owns commands and long-running
service shutdown. Close exact owned sessions; unknown ownership is a blocker,
never a kill target. Cleanup failure is distinct from correctness failure.

After unauthorized acquisition, stop. Safely remove only the exact
agent-created installation, report it, and invalidate dependent evidence until
an authorized rerun.
