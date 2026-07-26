---
name: versioning
description: Use after the required whole-crate sprawl review when classifying or applying the Surgeist SemVer change that closes a completed initiative, synchronizing Cargo package and lockfile versions, or synchronizing a Codex plugin manifest with its crate version. Does not define CI, tags, changelogs, registry publication, or ordinary dependency requirements.
---

# Surgeist Versioning

Close one completed initiative with one deterministic version change. Perform
this procedure after every planned cycle in the initiative is published and
remotely verified and its required sprawl review has reached `CLEAN` or a
published valid `REPORT`, but before declaring the initiative complete or
handing its final candidate to another coordinator.

## Authority And Boundary

- [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html) owns version
  syntax and post-`1.0.0` precedence rules.
- [Cargo SemVer compatibility](https://doc.rust-lang.org/cargo/reference/semver.html)
  owns Rust compatibility guidance, including the leftmost-nonzero convention
  for `0.y.z` packages.
- The active specification, reviewed cycles, current coordination projection,
  and Git diffs own what the initiative actually changed.
- Repository policy and source own the declared public API. For a Surgeist
  package this includes applicable Rust exports, features, CLI and configuration
  contracts, MCP tools and resources, persisted formats, and documented runtime
  behavior. For an agent plugin it also includes installed skills, profiles,
  manifests, and their required decisions.
- This skill owns only version classification, version authorities, the
  version-only closure commit, verification, and initiative attribution. It
  grants no authority for CI, tags, changelogs, release notes, registry or
  marketplace publication, dependency-range changes, or implementation edits.

## Classify The Initiative

Classify each changed versioned package independently from the initiative's
actual final behavior. Planned impact is evidence, not the verdict. The highest
applicable class wins for that package.

| Actual package change | `x.y.z`, `x > 0` | `0.y.z`, `y > 0` |
| --- | --- | --- |
| Removes, renames, narrows, or incompatibly changes declared public API or required behavior | `MAJOR`: `(x+1).0.0` | incompatible Cargo line: `0.(y+1).0` |
| Adds backward-compatible public functionality or deprecates public API | `MINOR`: `x.(y+1).0` | compatible pre-1.0 release: `0.y.(z+1)` |
| Corrects behavior compatibly, or changes only private implementation, tests, docs, plans, or release metadata | `PATCH`: `x.y.(z+1)` | compatible pre-1.0 release: `0.y.(z+1)` |

Every completed initiative that changes a versioned package advances that
package by at least the compatible release increment. Do not bump an unchanged
package merely because it shares a workspace. Version `1.0.0` remains an
explicit public-API stability decision; never promote a `0.y.z` package to
`1.0.0` implicitly.

Packages that inherit one `workspace.package.version` are one version set.
Classify the set by its highest package impact and advance every inheriting
package together; do not replace the shared authority with per-package versions.

For `0.0.z`, advance to `0.0.(z+1)` for every completed initiative and classify
the result as an incompatible Cargo line; Cargo has no compatible update within
`0.0.z`. Do not promote it to `0.1.0` implicitly.

Pre-release identifiers follow SemVer precedence. Do not create one unless the
initiative specification explicitly defines a pre-release program. Surgeist
release versions do not use build metadata. A Codex plugin's
`+codex.<cachebuster>` is the sole exception and is installation identity, not
release precedence.

## Apply The Closure

1. Load `$surgeist-agent:coordination`. Read a fresh initiative-scoped projection
   and `get_review_commits` result. Require every planned cycle and task complete,
   every cycle candidate published and remotely verified, no current blocker,
   and every current attribution resolvable in Git. Require one verified
   sprawl-review result for the exact final-cycle candidate:
   - `CLEAN` has complete coverage, no opportunity, escalation, limitation, or
     prior report, literal `none` report path/digest/commit, no reviewer change
     or commit, and sets `version_base` to `reviewed_sha`;
   - `REPORT` has the canonical report path, normalized digest, no escalation,
     one published report-only commit attributed directly to the initiative,
     exact parent `reviewed_sha`, and sets `version_base` to that report commit.
   Reject `REPORT_WITH_ESCALATIONS`, `BLOCKED`, missing reviewer IDs, and any
   status/field mismatch.
2. Reconcile the repository's authority `main` and read the current version from
   its owning Cargo manifest after that reconciliation. Require clean `main` at
   exact `version_base`; any intervening source or history commit requires a
   fresh sprawl review. Never compute from a stale initiative base or overwrite
   a version advanced by another completed initiative.
3. Inspect the exact recursively attributed initiative commits, including the
   report commit only for `REPORT`, their resulting source, and the declared
   public API. Record the package, previous version, selected class, concrete
   reason, and next version. Resolve the highest class from actual behavior
   changes; do not average classifications, count commits, or let an optional
   documentation-only report lower the actual classification.
4. Change only the authoritative version fields:
   - set the owned Cargo package's `package.version`, or its inherited
     `workspace.package.version`, to the next release version;
   - regenerate the existing `Cargo.lock` with already-installed Cargo in
     offline mode and require only the intended local package version entries to
     change;
   - for `surgeist-agent`, set `.codex-plugin/plugin.json` to the exact Cargo
     release version plus one fresh `+codex.<cachebuster>` suffix. The SemVer
     core and any pre-release identifiers before `+` must equal the Cargo
     package version exactly.
5. Reject dependency requirement edits, unrelated manifest fields, source
   changes, changelog or release-note creation, tags, publication commands, and
   CI or hook changes. Any such work returns to its normal owning workflow.
6. Parse the result with `cargo metadata --offline --format-version 1`, then
   rerun it with `--locked`. Confirm the selected package and lockfile version
   equal the next version. For a plugin, parse its JSON and confirm the release
   portion before `+codex.` equals the Cargo version and exactly one cachebuster
   suffix exists.
7. Run the repository's complete final command set from committed policy.
   Require a clean diff limited to the authorized version authorities and
   derived lockfile entries.
8. Use `$surgeist-agent:git-commits` to create one distinct
   `build(release): set version <next-version>` commit. Validate the exact
   message before creation and after Git readback.
9. Record that commit directly against the initiative path, never against its
   last task or cycle. Publish it to authority `main` through the normal
   compare-and-readback procedure. The versioned commit is the initiative's
   final candidate SHA.
10. Declare the initiative complete only after local `main`, its authority
    tracking ref, and observed remote `main` agree and contain the versioned
    commit. A failed deterministic check or remote readback leaves the
    initiative incomplete.

## Review Boundary

A diff containing only the exact version fields and derived lockfile entries
above is a coordinator-owned administrative closure. It does not reopen
completed task or cycle ranges and receives no worker, task review, or holistic
review. Any other changed field or file invalidates this exception.

## Return

Return the initiative path, sprawl status, parent and leaf reviewer IDs,
reviewed SHA, status-valid report path/digest/commit fields, version base,
changed packages, previous and next versions, classification and reason for
each, exact version files, final command results, version commit SHA, direct
initiative attribution, push/readback evidence, and any blocker. Do not claim
initiative completion from a local manifest edit.
