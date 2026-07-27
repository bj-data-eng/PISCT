---
name: versioning
description: Use for the P02 initiative-closing SemVer action after a clean whole-crate sprawl review, including Cargo-led classification, lockfile synchronization, and Codex plugin manifest synchronization. Does not authorize implementation, CI, tags, changelogs, registry publication, or dependency changes.
---

# Surgeist Versioning

Apply one plane-selected initiative version transition after every planned cycle
is accepted and published and sprawl review is clean or reports only retained
mechanical opportunities.

## Start And Authority

1. Call `coordinator_prompt` with the canonical version-action path and obey its
   frozen initiative revisions, accepted Git evidence, repository basis, write
   scope, checks, and return contract.
2. Cargo package or workspace version is authoritative. Cargo SemVer
   compatibility owns Rust compatibility guidance; SemVer 2.0.0 owns syntax and
   precedence.
3. Classify actual accepted behavior and public surface, including Rust exports,
   features, CLI/configuration, MCP tools, persisted formats, documented runtime
   behavior, installed skills, profiles, and manifests. Planned impact is
   evidence, not the verdict.
4. This action owns only exact version authorities, derived lockfile entries, one
   version commit, verification, and the coordinator's bounded submission.

## Classify

Choose the highest applicable class for each changed version set:

| Actual change | `x.y.z`, `x > 0` | `0.y.z`, `y > 0` |
| --- | --- | --- |
| Removes, renames, narrows, or incompatibly changes public API or required behavior | `MAJOR`: `(x+1).0.0` | incompatible line: `0.(y+1).0` |
| Adds compatible public functionality or deprecates API | `MINOR`: `x.(y+1).0` | compatible release: `0.y.(z+1)` |
| Compatible correction or private/tests/docs/plans/release-metadata-only change | `PATCH`: `x.y.(z+1)` | compatible release: `0.y.(z+1)` |

Every completed initiative that changed a versioned package advances it at least
one compatible increment. Do not bump unchanged packages unless they inherit one
shared `workspace.package.version`; then classify and advance the set together.
For `0.0.z`, advance to `0.0.(z+1)` and classify it as an incompatible Cargo
line. Never infer `1.0.0`, create a pre-release program, or add build metadata.

The Codex plugin `+codex.<cachebuster>` is installation identity only. Its SemVer
core and pre-release portion must exactly equal the Cargo version.

## Apply

1. Require the frozen evidence to show every cycle accepted and published, exact
   final Git basis, no current blocker, and a valid sprawl result for that basis.
   Any correctness escalation, blocked review, intervening source change, or
   stale prompt returns to the coordinator.
2. Reconcile authority `main` to the exact frozen version base without rewriting
   history. Read the current version from its owning Cargo manifest; never
   overwrite a version advanced by another initiative.
3. Change only the owned Cargo version, derived local package entries in the
   existing lockfile, and for `surgeist-agent` the plugin version with one fresh
   cachebuster. Reject source, dependency requirement, CI, tag, changelog,
   release-note, registry, or unrelated manifest edits.
4. Use already-present Cargo offline. Validate with `cargo metadata --offline
   --format-version 1`, then `cargo metadata --offline --locked --format-version
   1`; verify the intended package, lockfile, and plugin versions.
5. Run every frozen check and `coordinator_verify`. Require a clean diff limited
   to the authorized version files.
6. Compose and validate one `build(release): set version <next-version>` message
   through `$surgeist-agent:git-commits`, create the commit, and validate Git
   readback.
7. Return the exact frozen contract. The coordinator calls
   `coordinator_submit`, which derives the version span and initiative evidence
   from the reserved worktree, then performs the separately attested publication
   and remote readback.

A version-only diff is coordinator-owned administrative closure and does not
reopen completed task/cycle review. Any other changed field or file invalidates
that exception and returns to the implementation gate.
