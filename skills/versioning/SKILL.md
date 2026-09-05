---
name: versioning
description: Perform the coordinator-owned project-finalization SemVer decision and applicable version, lockfile, and plugin-manifest updates, then attest the completed work. Use after initiative reviews and required architectural resolutions; does not authorize other implementation, tags, changelogs, registry publication, or dependency changes.
---

# PISCT Versioning

Perform the external `project_finalization` work named by the standalone host's
ready attestation. SemVer classification occurs at project finalization;
task, cycle, initiative, architectural-review, cleanup, and correctness-review
transitions do not classify or change versions. The host records the
coordinator's answer and passively reconciles declared source scopes; it does
not execute versioning or verify its semantic decision.

## Start And Authority

1. Use `$pisct:coordination` to inspect the exact project's current status and
   ready `project_finalization` prompt. Read its accepted planning, lifecycle
   basis, repository evidence, applicable declared scopes, and required review
   outcomes using exact returned addresses. Follow originating-attempt or
   document reads where needed; do not invent a coordinator prompt operation.
2. Establish that all required initiative reviews and architectural reviews are
   accepted and blocking findings are resolved through their permitted paths.
   Advisory architectural findings need not be implemented to finalize and
   never authorize version or source changes themselves.
3. Resolve the authoritative version sources from current committed manifests,
   package metadata, release policy, and configured checks. Use SemVer 2.0.0
   syntax and precedence when that source uses SemVer.
4. Classify actual accepted behavior and public surface, including exported
   APIs, features, CLI/configuration, protocols, persisted formats, documented
   runtime behavior, shipped skills, profiles, and manifests. Planned impact is
   evidence, not the verdict.
5. The coordinator's authorized work covers exact version authorities,
   mechanically coupled existing lockfile/plugin entries, logical local version
   commits, applicable checks, and the finalization attestation. A ready prompt
   grants no implementation, installation, or publication authority.

## Classify

Choose the highest applicable class for each changed version set:

| Actual change | `x.y.z`, `x > 0` | `0.y.z`, `y > 0` |
| --- | --- | --- |
| Removes, renames, narrows, or incompatibly changes public API or required behavior | `MAJOR`: `(x+1).0.0` | incompatible line: `0.(y+1).0` |
| Adds compatible public functionality or deprecates API | `MINOR`: `x.(y+1).0` | compatible release: `0.y.(z+1)` |
| Compatible correction or private/tests/docs/plans/release-metadata-only change | `PATCH`: `x.y.(z+1)` | compatible release: `0.y.(z+1)` |

The project-finalization decision advances each changed versioned package by at
least one compatible increment when repository policy requires a release
transition. Do not bump unchanged packages unless their authoritative
shared-version policy requires it. For `0.0.z`, advance to `0.0.(z+1)` and
classify it as an incompatible pre-1.0 line. Never infer `1.0.0`, create a
pre-release program, or add unrelated build metadata.

For a Codex plugin paired with another package manifest,
`+codex.<cachebuster>` is installation identity only. Its SemVer core and
pre-release portion must exactly equal the version source named by repository
policy. Editing shipped metadata does not install or register the plugin.

When policy calls for no version-file change, record the source-backed decision
and run the applicable finalization checks; do not manufacture a version edit
merely to have a commit.

## Apply And Attest

1. Require current evidence of cycle publication, remote readback, cleanup,
   completed initiative reviews, architectural results, resolved blockers, and
   the exact final source basis. A correctness escalation, intervening source
   change, or stale evidence follows the coordinator's planning and recovery
   path before finalization.
2. Reconcile the repository's authority branch to the evidenced version base
   using already-authorized external Git operations. Do not rewrite history or
   overwrite a version advanced after that basis. The host does not reconcile
   branches or select Git commands.
3. Change only the owned version sources, mechanically derived existing
   lockfile entries, and paired plugin version with one fresh cachebuster when
   policy couples those artifacts. Reject source, dependency requirement, CI,
   tag, changelog, release-note, registry, or unrelated manifest changes.
4. Run authorized commands through `$pisct:process` with already-present tooling
   in offline, locked, frozen, or no-fetch mode. Perform the applicable
   metadata, version, lockfile, manifest, and Git checks. Verify each intended
   package and coupled artifact. A missing required tool is a blocker, not
   acquisition authority.
5. Inspect the complete diff and status. Reuse prior successful full-gate
   evidence only when the relevant source, selected planning, command
   definition, and toolchain/environment remain applicable. This is an external
   freshness assessment; the plane does not enforce check-policy or toolchain
   digests. A version-only change does not automatically require repeating the
   full initiative gate.
6. For an authorized version change, use `$pisct:git-commits` and its local
   helper to validate the message before creation and after reading the actual
   Git object. Use the applicable convention for a logical version commit,
   ordinarily `build(release): set version <next-version>`. Close all owned
   processes before the handoff.
7. Answer the exact `project_finalization` prompt using
   `action.answer_attestation` with `yes` only after the source-backed
   decision and all applicable work succeed. `no` records nothing and leaves
   the prompt pending. The plane passively reconciles descendant changes inside
   declared scopes and records attested completion, not verified SemVer.
8. Inspect the receipt and current readiness. Project holistic review follows
   finalization, then external accepted-plan generation and separately
   authorized project publication with remote readback. Do not publish the
   version commit early or claim that attestation performed publication.

A version-only diff is coordinator-owned finalization and does not itself reopen
completed task/cycle review. Any other field or file change returns to the
implementation gate. The declared project review remains required.

For a stale or unknown attestation outcome, follow its returned recovery.
`retry_original_unchanged` means repeat that exact plane request; do not rerun
version edits, invent a fresh epoch, or duplicate a commit. Return the semantic
classification, exact changed authorities and source evidence, check outcomes,
attestation receipt or blocker, and the next ready transition.
