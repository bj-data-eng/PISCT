---
name: versioning
description: Classify the semantic version impact of an evidenced change, apply authorized version and mechanically coupled metadata updates, and verify the result. Use for source-led SemVer decisions; it does not authorize unrelated implementation, dependencies, tags, changelogs, publication, or release workflow.
---

# PISCT Versioning

Classify and apply one source-backed version transition without requiring a
specific delivery workflow or lifecycle stage. The caller owns repository and
change scope, mutation authority, review cadence, commit permission, and any
release or publication workflow. This skill owns only semantic classification,
authorized version edits, their mechanically coupled metadata, verification,
and an explicitly authorized logical commit.

## Start And Authority

1. Resolve the exact repository, evidenced change range, affected version sets,
   and caller-authorized mutation scope. Do not infer release or commit authority
   from the existence of a version file, branch, plan, review, or plugin.
2. Resolve the authoritative version sources from current committed manifests,
   package metadata, release policy, and configured checks. Use SemVer 2.0.0
   syntax and precedence when that source uses SemVer.
3. Classify actual behavior and public surface in the evidenced range, including
   exported APIs, features, CLI/configuration, protocols, persisted formats,
   documented runtime behavior, shipped skills, profiles, and manifests. Planned
   impact is evidence, not the verdict.
4. Identify only the authoritative version fields and existing lockfile or plugin
   entries mechanically coupled to them. Any source, dependency requirement,
   CI, tag, changelog, release-note, registry, or unrelated manifest change needs
   separate authority.

## Classify

Choose the highest applicable class for each changed version set:

| Actual change | `x.y.z`, `x > 0` | `0.y.z`, `y > 0` |
| --- | --- | --- |
| Removes, renames, narrows, or incompatibly changes public API or required behavior | `MAJOR`: `(x+1).0.0` | incompatible line: `0.(y+1).0` |
| Adds compatible public functionality or deprecates API | `MINOR`: `x.(y+1).0` | compatible release: `0.y.(z+1)` |
| Compatible correction or private/tests/docs/plans/release-metadata-only change | `PATCH`: `x.y.(z+1)` | compatible release: `0.y.(z+1)` |

Advance each changed versioned package by at least one compatible increment when
repository policy requires a release transition. Do not bump unchanged packages
unless their authoritative shared-version policy requires it. For `0.0.z`,
advance to `0.0.(z+1)` and classify it as an incompatible pre-1.0 line. Never
infer `1.0.0`, create a
pre-release program, or add unrelated build metadata.

For a Codex plugin paired with another package manifest,
`+codex.<cachebuster>` is installation identity only. Its SemVer core and
pre-release portion must exactly equal the version source named by repository
policy. Editing shipped metadata does not install or register the plugin.

When policy calls for no version-file change, record the source-backed decision
and run the applicable version checks; do not manufacture a version edit
merely to have a commit.

## Apply And Check

1. Confirm that the working source and version authorities still match the
   evidenced basis. Stop on an intervening source change, conflicting version
   advance, stale classification evidence, or unrelated work; do not reconcile
   branches or rewrite history without separate caller authority.
2. Change only the owned version sources, mechanically derived existing
   lockfile entries, and paired plugin version with one fresh cachebuster when
   policy couples those artifacts. Reject source, dependency requirement, CI,
   tag, changelog, release-note, registry, or unrelated manifest changes.
3. Run authorized commands through `$pisct:process` with already-present tooling
   in offline, locked, frozen, or no-fetch mode. Perform the applicable
   metadata, version, lockfile, manifest, and Git checks. Verify each intended
   package and coupled artifact. A missing required tool is a blocker, not
   acquisition authority.
4. Inspect the complete diff and status. Reuse prior successful check
   evidence only when the relevant source, governing decision, command definition,
   and toolchain/environment remain applicable. This is an external freshness
   assessment. A version-only change does not automatically require repeating an
   unrelated full repository gate.
5. When the caller explicitly authorizes the version commit, use
   `$pisct:git-commits` and its local helper to validate the message before
   creation and after reading the actual Git object. Use the applicable convention
   for a logical version commit, ordinarily
   `build(release): set version <next-version>`. Close all owned processes before
   the handoff.

Return the semantic classification, old and new versions, exact changed
authorities and source evidence, check outcomes, commit identity or
`not-created`, and any blocker. Do not claim a tag, release, publication,
or broader lifecycle completion.
