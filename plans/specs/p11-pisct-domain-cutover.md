# P11 PISCT Domain Cutover

## P11-S00 Outcome

Rename the complete current product domain from Surgeist Agent/Surgeist to
PISCT. The resulting repository is a project-agnostic local coordination plane
for Project, Initiative, Sequence, Cycle, and Task work. Its package, executable,
plugin, bundled skills, committed agent profiles, MCP discovery, UI resources,
runtime configuration, persistence identities, checks, tests, and current
guidance expose only the PISCT domain.

The cutover is atomic in one repository and one implementation cycle. No
half-renamed candidate is published.

## P11-S01 Scope and ownership

This repository owns the complete change. Included artifacts are current tracked
source, manifests, configuration, checks, tests, fixtures, assets, documentation,
bundled plugin skills, and committed agent profiles.

The following are not part of this initiative:

- root or sibling repository edits;
- installation or modification of skills or profiles under `~/.codex`;
- GitHub repository settings, the local checkout directory, Git remotes, or the
  authority remote URL used for this initiative's publication;
- historical files under `plans/`, except the new P11 planning packet and its
  administrative status transitions;
- the frozen `no-mcp/` backup;
- compatibility aliases, data migration, or dual PISCT/Surgeist operation;
- changes to P/I/S/C/T lifecycle semantics, MCP operation names, the 28-tool
  inventory, dashboard capabilities, or authorization boundaries.

Repository metadata may name the future canonical URL
`https://github.com/bj-data-eng/pisct`; publication still targets the currently
configured authority remote. The user owns the later repository rename.

## P11-S02 Canonical identity

Current product identities use the following exact replacements.

| Surface | PISCT identity |
| --- | --- |
| Human-readable product | `PISCT` |
| Cargo package and Rust library | `pisct` |
| Executable | `pisct-mcp` |
| Plugin namespace | `pisct` |
| Bundled skill invocation | `$pisct:<skill>` |
| Committed role/profile prefix | `pisct-` |
| MCP server registration | `pisct-coordination` |
| MCP implementation name | `pisct-coordination` |
| Dashboard resource prefix | `pisct-coordination-dashboard` |
| Widget URI | `ui://pisct/dashboard-launcher.html` |
| Repository check policy | `.pisct/checks.json` |
| Default data folder | `pisct` |
| Runtime and harness environment prefix | `PISCT_` |
| Schema and digest domain prefix | `pisct:` |
| Future repository URL | `https://github.com/bj-data-eng/pisct` |

Role meanings remain worker, planning reviewer, task reviewer, holistic
reviewer, root-integration reviewer, adjudicator, instruction reviewer, sprawl
reviewer, and sprawl sub-reviewer. Their committed profile identifiers become
the corresponding `pisct-*` names.

PISCT is the expansion Project, Initiative, Sequence, Cycle, Task. Current
product prose must describe project-agnostic repositories and workspaces rather
than a Surgeist crate family, facade, root, or sibling topology.

## P11-S03 Public and compatibility contract

The rename is intentionally incompatible at every named public identity:

- Cargo callers import `pisct` rather than `surgeist_agent`.
- Operators invoke `pisct-mcp` rather than the former executable.
- Plugin prompts invoke `$pisct` or `$pisct:<skill>`.
- Repository policy is discovered only at `.pisct/checks.json`.
- runtime overrides and conformance controls use only `PISCT_*` names;
- MCP discovery, UI resources, emitted schema labels, and diagnostics use PISCT;
- fresh stores require exact `pisct:coordination:v8` and the PISCT projection
  identity;
- generated plan manifests, renderer versions, receipts, attestations, cursors,
  and deterministic digests use PISCT domain-separation frames.

There are no legacy aliases and no fallback reads of former names. Existing
databases, generated manifests, stored receipts, environment variables, policy
paths, binaries, and skill invocations from the former domain are rejected or
ignored by the same existing closed-boundary behavior. The user has established
that no database migration is required.

The data model, SQL catalog, event grammar, serialization fields, tool schemas,
error codes, method names, limits, ordering, atomicity, and lifecycle transitions
do not otherwise change.

The package and plugin advance from `0.8.0` to incompatible pre-1.0 line
`0.9.0`. The plugin build metadata receives one fresh `+codex.<cachebuster>` and
its SemVer core equals Cargo. Dependencies, features, edition 2024, and Rust 1.97
remain unchanged.

## P11-S04 Runtime, persistence, and protocol invariants

The runtime resolves its default database below a `pisct` application-data
folder and honors only the renamed PISCT database and dashboard environment
variables. Shared leader/follower ownership, line bounds, cancellation,
loopback-only dashboard binding, and fail-closed path checks remain identical.

The canonical store identity is `pisct:coordination:v8`. This is an identity
cutover, not schema version 9: catalog structure and v8 behavior remain exact.
Pre-PISCT identities are foreign or unsupported under existing error semantics.

Every deterministic frame authored by this repository changes to the `pisct:`
domain. A producer and all validators, replay paths, fixtures, and exact tests
must agree on the new bytes. No frame retains a former-domain prefix in current
source.

MCP `server/discover`, resources, help, the dashboard launcher, and compact
results expose PISCT titles and identifiers. The modern protocol version,
capability set, 28 operations, JSON shapes, and tool behavior remain byte-for-byte
equivalent except for explicitly renamed identity strings and the package
version.

## P11-S05 Plugin, roles, and project-agnostic guidance

The plugin manifest is named `pisct`, points to the future PISCT repository, and
uses PISCT display text and default prompts. All bundled skills remain separate
focused skills; the router topology and skill responsibilities do not change.

Committed agent profile filenames, role identifiers, and prompts use PISCT. The
profiles retain their current authority separations and review scopes.

Bundled workflow, review, investigation, worker, versioning, Clippy,
Rust-modeling, Git-commit, instruction-review, sprawl-review, coordination, and
AGENTS-template guidance must be project-agnostic where it describes PISCT.
Repository-specific product facts continue to come from a target repository's
committed policy, manifest, source, and configured checks. PISCT guidance must
not assume a Surgeist root, crate roster, sibling set, facade, API generator, or
submodule topology.

Specialized Rust and Clippy skills may remain Rust-specific because their own
triggers are explicitly scoped; they must not present Rust or Surgeist as a
requirement of PISCT coordination generally.

The repository's `AGENTS.md` describes this repository as the PISCT owner and
uses the installed current workflow only as transition-time execution authority.
It must not instruct users to install PISCT or claim that PISCT is already
installed.

## P11-S06 UI, checks, fixtures, and documentation

Dashboard HTML, widget metadata, JavaScript-visible labels, accessibility text,
MCP resource annotations, and documentation use PISCT. Routes, queries, response
headers, read-only behavior, limits, and presentation logic remain unchanged.

The tracked check policy moves from `.surgeist/checks.json` to
`.pisct/checks.json`. Source and test fixtures discover only the new path. Check
IDs and generic role/stage values remain unchanged unless they themselves embed
the former domain. The release-build target becomes `pisct-mcp`.

All repository checks, Node harnesses, conformance controls, retained-artifact
markers, rerun commands, and test binary variables use `PISCT_*`. Exact fixtures
and generated-plan test artifacts are regenerated or updated from their owning
code so that identities and digests remain mutually consistent.

Current README, docs, MCP conformance plan, plugin guidance, templates, and
validation assertions describe PISCT and its new commands. Historical planning
evidence and `no-mcp/` remain unchanged and are excluded from current-domain
absence checks.

## P11-S07 Implementation and test outline

The implementation must cover these coupled surfaces:

1. Cargo/package metadata, library imports, executable/help/error text, lockfile,
   release target, and future repository metadata.
2. Runtime environment names, application-data path, policy path, MCP server and
   UI identifiers, schema identities, deterministic frames, and every producer,
   validator, replay path, and fixture that consumes them.
3. Plugin manifest, bundled skill invocations, project-agnostic workflow
   authority, committed profile names and prompts, AGENTS template, UI assets,
   README/docs, validation scripts, and conformance guidance.
4. Focused exact-contract tests for Cargo/MCP identity, PISCT-only environment
   admission, `.pisct` policy discovery, fresh v8 storage, dashboard resource
   identity, generated artifacts, role/profile inventory, and absence of current
   former-domain identifiers.

Behavior-bearing RED evidence must show current assertions still expose the
former package, runtime, protocol, policy, UI, or role identities before the
corresponding implementation changes. Mechanical prose-only replacements require
deterministic writing validation rather than artificial failing tests.

The existing full Rust, comprehensive/stress conformance, Node, plugin,
guidance, formatting, Clippy, release-build, diff, and unsafe gates remain
authoritative after their commands are updated to PISCT.

## P11-S08 Acceptance

The initiative is accepted only when:

- current tracked product files outside `plans/` and `no-mcp/` contain no
  case-sensitive `surgeist`, `Surgeist`, or `SURGEIST` token and no tracked path
  outside those exclusions contains that token;
- Cargo metadata exposes only package/library `pisct` version `0.9.0` and binary
  `pisct-mcp`; the plugin has the same SemVer core;
- MCP discovery, resource metadata, dashboard UI, runtime variables, policy
  discovery, schema identities, frames, fixtures, skills, and committed profiles
  expose only PISCT identities;
- the unchanged 28-tool behavioral contract and all existing resource, storage,
  lifecycle, review, generation, publication, and dashboard invariants pass;
- no dependency, feature, MSRV, SQL catalog, lifecycle, authorization, or
  operation-set change is present;
- all required repository gates pass with no PISCT-owned `unsafe`;
- the reviewed candidate is published and read back from the current authority
  remote on `main`, ready for the user's subsequent repository rename.
