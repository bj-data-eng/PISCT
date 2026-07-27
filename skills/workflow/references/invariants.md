# Surgeist Engineering Invariants

## Contents

1. Product compass
2. Repository ownership
3. Crate roles
4. Dependency and adapter direction
5. Rust modeling standard
6. Public API standard
7. Absolute unsafe prohibition
8. Dependencies, features, and MSRV
9. Tests and generated artifacts
10. Change hygiene
11. External software installation

## 1. Product Compass

Surgeist is a reusable Rust UI framework built from strict, typed, composable primitives. Keep framework contracts host-adapter-agnostic unless a crate explicitly owns a host, runtime, or backend.

For every design, ask:

- Can the API and its invariants be explained in one paragraph?
- Can behavior be tested in the owning crate?
- Is the layer reusable outside one app?
- Can an app replace policy without forking internals?
- Does the boundary reduce future coordination rather than merely relocate complexity?

Public APIs, internals, tests, docs, commands, defaults, and errors are all product quality.

## 2. Repository Ownership

- Root `surgeist` owns the thin facade, public composition, cross-crate integration, submodule pins, root-owned adapters, API artifact generation, and whole-workspace verification.
- Each `surgeist-*` repo owns only its crate's domain implementation, focused verification, commits, and published `main` candidate.
- Root agents may inspect leaf repos but do not implement there. Leaf agents do not edit siblings or root pointers.
- Repository ownership does not depend on Codex project, task, thread, worktree, or parent-workspace topology. A worker receives write authority only for the repository named in its assignment and inside the coordinator envelope.
- Cross-repo problems become complete handoffs to the owning repository coordinator; they are not patched across a boundary for convenience.
- Add a crate only for a durable API/ownership boundary, never to disguise coupling.

## 3. Crate Roles

Resolve the current crate roster and exact role of each crate from committed root
policy, the root workspace manifest, submodule declarations, and the owning leaf's
committed policy at the reviewed revisions. Those versioned files are the source of
truth; this skill does not maintain a duplicate roster.

Root owns cross-crate composition and compatibility pins. Each leaf owns one
coherent reusable domain and exposes an intentional front door. When ownership is
ambiguous, stop implementation and resolve the boundary in the specification. Do
not create a shared grab-bag crate.

## 4. Dependency And Adapter Direction

Dependencies must remain directional and acyclic. A small feature requiring edits across many crates is an architecture warning, not a reason to add convenience dependencies.

Resolve exact allowed and prohibited edges from the same committed policy and
manifests used to resolve crate roles. Review the actual dependency graph rather
than a cached skill snapshot.

Surgeist-to-Surgeist lowering belongs in root or root-owned tools. Leaves expose intentional front-door domain APIs. A leaf may own a backend-local adapter only when that backend is part of its domain.

Never reach through a sibling's private module, duplicate a cross-crate conversion, or introduce a cycle to avoid designing a contract.

## 5. Rust Modeling Standard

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

- Expose intentional front doors from `lib.rs`; keep internals private by default.
- Avoid public fields whose invariants later require a breaking change, half-modeled feature states, and helper modules that obscure ownership.
- Classify every public-facing change as additive, breaking, or internal-only.
- Include public types, reexports, trait impls, errors, features, docs, examples, defaults, and MSRV in API review.
- Source is the authority. Generated API reports are audit artifacts, never handwritten truth tables.
- Resolve API artifact ownership, generator paths, and authoritative commands from
  committed root policy and source. Do not infer or duplicate a generator path in
  a leaf.
- Refresh root-owned API artifacts only after the owning leaf source is committed,
  pushed, and visible to root. Commit them in root with the pointer/integration
  change.
- Run configured source-derived API or semver checks for release-facing changes.

## 7. Absolute Unsafe Prohibition

Surgeist-owned code contains no `unsafe` code. This is not a risk tier and has no approval escape hatch. “Surgeist-owned” includes all repository-authored or repository-generated Rust targets in root and leaf repos: libraries, binaries, build scripts, macros, tests, examples, benches, fixtures compiled as Rust, and generated Rust. External dependency internals are outside ownership, but Surgeist must consume them through safe APIs.

- Do not write or retain unsafe blocks, unsafe functions, unsafe traits, unsafe impls, unsafe extern declarations, unsafe attributes, or lint allowances that permit them.
- Do not include unsafe as an implementation option, fallback, future task, or accepted reviewer finding.
- Preserve or add `#![forbid(unsafe_code)]` when the owning crate's policy and scope permit it.
- If an external interface appears to require unsafe, redesign the safe boundary or return a blocker. Never ask for approval to bypass this invariant.
- Scan the complete owning repository for executable unsafe constructs at final verification. A pre-existing match blocks the no-unsafe completion claim and requires removal or a blocker; it cannot be demoted to an unrelated observation.

## 8. Dependencies, Features, And MSRV

- Prefer workspace and existing crate-local dependencies.
- Justify every new dependency at the owning layer, including API need, license/advisory posture, MSRV, binary size, optionality, and cycle impact.
- Keep executor, host, and backend implementations behind crate-owned contracts and features.
- Verify the real feature matrix. Do not assume `--all-features` is meaningful when combinations are exclusive, host-specific, backend-specific, or generator-only.
- Preserve the MSRV declared by the current root/workspace; public API choices and dependencies must compile under it when configured.
- Run configured dependency-policy checks. Never bypass CI, credentials, advisories, or network controls to make a gate pass.

## 9. Tests And Generated Artifacts

- The owning crate tests its behavior. Root tests composition and integration.
- A behavior change requires focused regression evidence and appropriate edge/error coverage.
- Each focused test names the triggering condition and observable outcome. Tests use real public or crate front-door behavior by default and assert behavior rather than implementation trivia.
- Never add production-visible surface solely for tests. Before substituting a dependency, identify the validation, mutation, ordering, lifecycle, event, error, cancellation, capability, and cleanup semantics relevant to the behavior; use the narrowest typed fake that preserves them.
- Assert mock calls or counts only when that interaction is itself the owned observable contract. Keep fake and real command, validation, transition, event, failure, and capability semantics aligned.
- Asynchronous tests wait for an observable event or state with a bounded diagnostic deadline. Polling re-reads fresh state; arbitrary sleeps are allowed only when elapsed timing is the contract and the interval, tolerance, and reason are explicit.
- Run documented feature, platform, snapshot, parity, fuzz, generator, or dependency checks in addition to baseline Cargo commands.
- Generated files are changed only by their authoritative generator. Commit expected inputs and outputs together in the owning repository.
- Explain every snapshot, fixture, API, binding, or generated delta. Never weaken an oracle merely to make a check green.
- If a broad command is invalid or blocked by a known platform/feature constraint, report the exact reason and run the documented valid matrix. Silence is not a pass.

## 10. Change Hygiene

- Preserve unrelated user and agent work. Never revert, rewrite, or publish it implicitly.
- Keep implementation tasks narrow and logical; inspect status, diff stat, detailed diff, and commit range before every review and publication.
- Every Rust worker result and implementation-review gate is clean under the
  repository's adopted warning-denied Required Clippy command. Every new
  Advisory diagnostic and affected review marker is inspected under the
  applicable adopted non-denying Advisory command when present. Required diagnostics are fixed;
  intentional Advisory occurrences use only the narrow review-marker contract
  owned by `$surgeist-agent:clippy`.
- Before accepting any Clippy result, resolve its working directory,
  `CLIPPY_CONF_DIR`, affected `CARGO_MANIFEST_DIR` values,
  precedence-selected roots, and complete config chains under
  `$surgeist-agent:clippy`. An unowned effective config blocks; do not delete,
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
- Do not hand-edit a submodule from root and call it complete. Do not hand-edit root from a leaf repository assignment.
- A pre-existing defect outside the implementation range is reported as an observation or owning-repo handoff; it does not silently expand the active cycle. The absolute unsafe prohibition is the exception: discovered executable unsafe blocks completion until removed or reported as a blocker.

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

Fetching and publishing the already-authorized Surgeist Git repositories within the
task's repository scope is normal coordination, not software installation. Do not
use that exception to clone, vendor, or execute a third-party tool.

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
