# PISCT Engineering Invariants

## Contents

1. Product compass
2. Repository ownership
3. Component roles
4. Dependency and adapter direction
5. Rust modeling standard
6. Public API standard
7. Absolute unsafe prohibition
8. Dependencies, features, and compatibility
9. Tests and generated artifacts
10. Change hygiene
11. External software installation

## 1. Product Compass

PISCT is a project-agnostic coordination system for Project, Initiative,
Sequence, Cycle, and Task work. It supplies workflow and evidence contracts; the
current target repository supplies product, architecture, language, package,
workspace, integration, and deployment facts.

For every design, ask:

- Can the API and its invariants be explained in one paragraph?
- Can behavior be tested in the owning repository or component?
- Is the boundary supported by current source rather than a cached topology?
- Can repository policy remain authoritative without duplicating it in PISCT?
- Does the boundary reduce future coordination rather than merely relocate complexity?

Public APIs, internals, tests, docs, commands, defaults, and errors are all product quality.

Rust-specific clauses apply only when current repository source or the assigned
change contains Rust. They do not make Rust, Cargo, Clippy, crates, or MSRV a
requirement of PISCT coordination. Use the separately scoped `$pisct:rust-modeling`
or `$pisct:clippy` skill when its focused trigger applies.

## 2. Repository Ownership

- Repository ownership does not depend on Codex project, task, thread, worktree, or parent-workspace topology. A worker receives write authority only for the repository named in its assignment and inside the coordinator envelope.
- Resolve every repository's role from its committed policy, manifests, source,
  and configured checks. PISCT has no fixed repository family or integration
  topology.
- Cross-repository problems become complete handoffs to the owning repository;
  they are not patched across a boundary for convenience.
- Add a component or repository only for a durable ownership boundary, never to
  disguise coupling.

## 3. Component Roles

Resolve the current component and repository inventory from committed policy,
manifests, source, workspace declarations, dependency metadata, and integration
configuration that actually exist at the reviewed revisions. Those versioned
files are the source of truth; this skill does not maintain a duplicate roster.

Each component exposes an intentional front door appropriate to the current
repository. When ownership is ambiguous, stop implementation and resolve the
boundary in the specification. Do not create a shared grab-bag component.

## 4. Dependency And Adapter Direction

Dependencies must remain directional and acyclic. A small feature requiring
edits across many components or repositories is an architecture warning, not a
reason to add convenience dependencies.

Resolve exact allowed and prohibited edges from the same committed policy and
manifests used to resolve component roles. Review the actual dependency graph rather
than a cached skill snapshot.

Adapter and conversion ownership comes from the current architecture and
committed policy. Never reach through another component's private surface,
duplicate a cross-boundary conversion, or introduce a cycle to avoid designing
a contract.

## 5. Rust Modeling Standard

This section applies only to Rust modeling work. An active workflow, worker, or
investigation loads `rust-modeling-guide.md` directly for the complete model
procedure. `$pisct:rust-modeling` is only the standalone entry point.

Types name ownership, phase, invariants, and allowed behavior; they are not merely storage.

- Prefer semantic newtypes for IDs, units, handles, spans, revisions, and bounded values.
- Keep invalid states unconstructable with private fields, smart constructors, and `TryFrom` where validation can fail.
- Separate authored, normalized, resolved, algorithm, runtime, backend, and fixture phases when their invariants differ.
- Use typestates for meaningful call-order/state-machine constraints, not ornamental generics.
- Keep conversion boundaries narrow, named, owned, and tested. Use `From` only for unsurprising infallible conversion; use `TryFrom` or contextual named methods otherwise.
- Keep symbolic values symbolic until the layer with the required context resolves them.
- Prefer semantic error types over prose strings inside framework boundaries.
- Use traits for real shared behavior; use concrete types or closed enums when ownership or implementation is closed.
- Normalize cross-boundary commands, patches, and transactions before application rather than interpreting them ad hoc at call sites.
- Keep fake and production paths aligned on commands, validation, state transitions, events, and failure semantics.
- Model backend limitations as explicit, testable capability contracts.
- Treat a broad enum as a smell when its variants cross phases or callers reject most variants.

The specification must state, and its reviewer must verify, why the chosen model makes the next feature easier to explain, test, and integrate.

## 6. Public API Standard

- Expose intentional public front doors appropriate to the current language and
  package layout; keep internals private by default.
- Avoid public fields whose invariants later require a breaking change, half-modeled feature states, and helper modules that obscure ownership.
- Classify every public-facing change as additive, breaking, or internal-only.
- Include applicable exported types, reexports, protocol shapes, implementations,
  errors, features, docs, examples, defaults, and compatibility policy in API
  review.
- Source is the authority. Generated API reports are audit artifacts, never handwritten truth tables.
- Resolve API artifact ownership, generator paths, and authoritative commands
  from the current repository's committed policy and source. Do not infer that a
  generator exists or duplicate one across repositories.
- Refresh generated artifacts only through their authoritative generator and in
  the repository that owns them.
- Run configured source-derived API or semver checks for release-facing changes.

## 7. Absolute Unsafe Prohibition

This section applies only to Rust owned by PISCT or an explicitly scoped target
repository. It does not require target repositories to use Rust.

PISCT-owned Rust code contains no `unsafe` code. This is not a risk tier and has
no approval escape hatch. “PISCT-owned” includes all repository-authored or
repository-generated Rust targets in the scoped repository: libraries,
binaries, build scripts, macros, tests, examples, benches, fixtures compiled as
Rust, and generated Rust. External dependency internals are outside ownership,
but PISCT-owned code must consume them through safe APIs.

- Do not write or retain unsafe blocks, unsafe functions, unsafe traits, unsafe impls, unsafe extern declarations, unsafe attributes, or lint allowances that permit them.
- Do not include unsafe as an implementation option, fallback, future task, or accepted reviewer finding.
- Preserve or add `#![forbid(unsafe_code)]` when the owning Rust target's policy
  and scope permit it.
- If an external interface appears to require unsafe, redesign the safe boundary or return a blocker. Never ask for approval to bypass this invariant.
- Scan the complete owning repository for executable unsafe constructs at final verification. A pre-existing match blocks the no-unsafe completion claim and requires removal or a blocker; it cannot be demoted to an unrelated observation.

## 8. Dependencies, Features, And Compatibility

- Prefer workspace and existing repository-local dependencies when those
  concepts exist in the current project.
- Justify every new dependency at the owning layer, including API need,
  license/advisory posture, configured platform or language compatibility,
  artifact size when relevant, optionality, and cycle impact.
- Keep executor, host, and backend implementations behind owner-defined
  contracts and feature boundaries.
- Verify the real feature matrix. Do not assume `--all-features` is meaningful when combinations are exclusive, host-specific, backend-specific, or generator-only.
- Preserve the MSRV declared by the current Rust package or workspace; public
  API choices and dependencies must compile under it when configured.
- Run configured dependency-policy checks. Never bypass CI, credentials, advisories, or network controls to make a gate pass.

## 9. Tests And Generated Artifacts

- The owning repository or component tests its behavior. A separate integration
  repository tests composition only when current source establishes that model.
- A behavior change requires focused regression evidence and appropriate edge/error coverage.
- Each focused test names the triggering condition and observable outcome. Tests
  use the smallest real public or component front door by default and assert
  behavior rather than implementation trivia.
- Never add production-visible surface solely for tests. Before substituting a dependency, identify the validation, mutation, ordering, lifecycle, event, error, cancellation, capability, and cleanup semantics relevant to the behavior; use the narrowest typed fake that preserves them.
- Assert mock calls or counts only when that interaction is itself the owned observable contract. Keep fake and real command, validation, transition, event, failure, and capability semantics aligned.
- Asynchronous tests wait for an observable event or state with a bounded diagnostic deadline. Polling re-reads fresh state; arbitrary sleeps are allowed only when elapsed timing is the contract and the interval, tolerance, and reason are explicit.
- Run documented feature, platform, snapshot, parity, fuzz, generator, or
  dependency checks in addition to the repository's configured baseline commands.
- Generated files are changed only by their authoritative generator. Commit expected inputs and outputs together in the owning repository.
- Explain every snapshot, fixture, API, binding, or generated delta. Never weaken an oracle merely to make a check green.
- If a broad command is invalid or blocked by a known platform/feature constraint, report the exact reason and run the documented valid matrix. Silence is not a pass.

## 10. Change Hygiene

- Preserve unrelated user and agent work. Never revert, rewrite, or publish it implicitly.
- Keep implementation tasks narrow and logical; inspect status, diff stat, detailed diff, and commit range before every review and publication.
- When the repository uses Rust and has adopted Clippy policy, every Rust worker
  result and implementation-review gate is clean under the
  repository's adopted warning-denied Required Clippy command. Every new
  Advisory diagnostic and affected review marker is inspected under the
  applicable adopted non-denying Advisory command when present. Required diagnostics are fixed;
  intentional Advisory occurrences use only the narrow review-marker contract
  owned by `$pisct:clippy`.
- For an applicable Clippy result, resolve its working directory,
  `CLIPPY_CONF_DIR`, affected `CARGO_MANIFEST_DIR` values,
  precedence-selected roots, and complete config chains under
  `$pisct:clippy`. An unowned effective config blocks; do not delete,
  mask, or override it. Required, adopted Advisory, correctness-review, and
  sprawl-review commands never use an invocation-owned candidate config.
- A candidate Clippy probe uses only one dedicated disposable directory
  selected by explicit `CLIPPY_CONF_DIR`, records its config digest, removes
  the exact directory on every exit, and proves it absent. Never place
  `clippy.toml` or `.clippy.toml` at a shared temporary root, repository
  ancestor, home directory, or another unowned path.
- Do not add broad `#[allow(...)]` attributes to quiet warnings. Source `allow`
  is not lint policy. A worker or reviewer cannot reclassify a lint, alter the
  central Disabled policy, or add a review marker outside its assignment merely
  to clear output. Pending classification blocks policy adoption.
- Keep secrets, credentials, build output, editor residue, and runtime residue out of Git.
- Do not edit another repository, nested checkout, dependency pin, or integration
  pointer unless the assignment explicitly names that repository or artifact.
- A pre-existing defect outside the implementation range is reported as an
  observation or owning-repository handoff; it does not silently expand the
  active cycle. For scoped Rust, the absolute unsafe prohibition is the
  exception: discovered executable unsafe blocks completion until removed or
  reported as a blocker.

## 11. External Software Installation

No agent may acquire or enable external software without explicit user permission.
Permission must name or unambiguously identify the exact software and the intended
scope; authorization to implement, debug, test, review, validate, build, or publish
does not imply authorization to install anything.

“Install” includes:

- OS, language, and project package-manager installs or updates;
- new project dependencies when the action downloads, vendors, or executes their
  third-party artifacts;
- toolchains, compilers, interpreters, binaries, scripts, plugins, Codex plugins,
  MCP servers, browser extensions, services, containers/images, and models;
- bootstrap commands, remote installers, vendoring, source builds, and downloaded
  executables;
- temporary environments, caches, or `/tmp` targets. Ephemeral location is not an
  exception.

Before running a command capable of dependency acquisition, prove it will use only
already-present artifacts and select its offline, frozen, locked, or no-fetch mode
when available. A cache miss or missing tool is not permission to fetch it.

Fetching and publishing an already-authorized Git repository within the task's
repository scope is normal coordination, not software installation. Do not use
that exception to clone, vendor, or execute a third-party tool.

When required software is absent:

1. check for an already-installed equivalent that supplies the same evidence;
2. if none exists, stop before acquisition and ask for explicit permission naming
   the software, source, version or constraint when known, installation scope, and
   why existing tools are insufficient;
3. if permission is not granted, return a missing-tooling blocker and preserve all
   other completed evidence.

An unauthorized installation is a Critical workflow violation. Stop, remove only
the exact agent-created installation when safe, report it, and invalidate any gate
whose evidence depended on that software.
