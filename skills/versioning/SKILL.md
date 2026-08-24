---
name: versioning
description: Use for the project-finalization SemVer action after all initiative reviews and sprawl resolutions are complete, including source-led classification, applicable lockfile synchronization, and Codex plugin manifest synchronization. Does not authorize implementation, CI, tags, changelogs, registry publication, or dependency changes.
---

# PISCT Versioning

Apply one plane-selected project-finalization SemVer action after every
initiative review is accepted and every sprawl result is resolved. SemVer
classification occurs only at project finalization; task, cycle, initiative,
sprawl, cleanup, and correctness-review transitions do not classify or change
versions.

## Start And Authority

1. Call `coordinator_prompt` with the canonical version-action path and obey its
   frozen project revisions, accepted Git evidence, repository basis, write
   scope, checks, and return contract.
2. Resolve the authoritative version source from current committed manifests,
   package metadata, release policy, and configured checks. SemVer 2.0.0 owns
   syntax and precedence when that source uses SemVer.
3. Classify actual accepted behavior and public surface, including exported
   APIs, features, CLI/configuration, protocols, persisted formats, documented
   runtime behavior, installed skills, profiles, and manifests. Planned impact
   is evidence, not the verdict.
4. This action owns only exact version authorities, derived lockfile entries, one
   version commit, verification, and the coordinator's bounded submission.

## Classify

Choose the highest applicable class for each changed version set:

| Actual change | `x.y.z`, `x > 0` | `0.y.z`, `y > 0` |
| --- | --- | --- |
| Removes, renames, narrows, or incompatibly changes public API or required behavior | `MAJOR`: `(x+1).0.0` | incompatible line: `0.(y+1).0` |
| Adds compatible public functionality or deprecates API | `MINOR`: `x.(y+1).0` | compatible release: `0.y.(z+1)` |
| Compatible correction or private/tests/docs/plans/release-metadata-only change | `PATCH`: `x.y.(z+1)` | compatible release: `0.y.(z+1)` |

The single plane-selected project-finalization action advances every changed
versioned package at least one compatible increment when repository policy
requires a release transition.
Do not bump unchanged packages unless their authoritative shared-version policy
requires it. For `0.0.z`, advance to `0.0.(z+1)` and classify it as an
incompatible pre-1.0 line. Never infer `1.0.0`, create a pre-release program, or
add build metadata.

For a Codex plugin paired with another package manifest, `+codex.<cachebuster>`
is installation identity only. Its SemVer core and pre-release portion must
exactly equal the version source named by repository policy.

## Apply

1. Require the frozen evidence to show every cycle accepted and published, exact
   final Git basis, no current blocker, and a valid sprawl result for that basis.
   Any correctness escalation, blocked review, intervening source change, or
   stale prompt returns to the coordinator.
2. Reconcile authority `main` to the exact frozen version base without rewriting
   history. Read the current version from its owning source; never overwrite a
   version advanced after the frozen project-finalization basis.
3. Change only the owned version source, mechanically derived existing lockfile
   entries, and a paired plugin version with one fresh cachebuster when those
   artifacts exist and repository policy couples them. Reject source,
   dependency requirement, CI, tag, changelog, release-note, registry, or
   unrelated manifest edits.
4. Use only already-present tooling in offline, locked, frozen, or no-fetch mode
   and run the repository's configured metadata and version checks. Verify every
   intended package, lockfile, and plugin version that applies.
5. Run every frozen check and `coordinator_verify`. Require a clean diff limited
   to the authorized version files.
6. Load `../git-commits/references/commit-convention.md` and follow its complete
   creation/readback gate with subject
   `build(release): set version <next-version>`.
7. Return the exact frozen contract. The coordinator calls
   `coordinator_submit`, which derives the version span and project-finalization
   evidence from the reserved worktree, then performs the separately attested
   publication and remote readback. Project review consumes that evidence
   without rerunning the action while its basis remains current.

A version-only diff is coordinator-owned administrative closure and does not
reopen completed task/cycle review. Any other changed field or file invalidates
that exception and returns to the implementation gate.
