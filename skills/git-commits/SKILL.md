---
name: git-commits
description: Use whenever composing, creating, amending, or validating an authored Git commit message in a PISCT-governed repository. Standardizes type and scope tags, summaries, bodies, trailers, and correction checks without loading delivery workflow or defining CI behavior.
---

# PISCT Git Commits

Produce concise, truthful messages for one logical change. This skill governs
message structure only; the caller owns permission to stage, commit, amend,
rewrite, or publish. The convention is a closed extension of
[Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/).

## Authority

- The installed `pisct commit validate` command owns syntax acceptance; missing
  or incompatible tooling and invalid syntax block acceptance.
- The agent verifies semantic truth against the staged/committed diff. Git owns
  tree, ancestry, author, object ID, and message readback.
- This skill grants no hook, CI, release, branch, merge, or publication policy.
  Apply it to new authored commits without normalizing old history.

## Compose Or Commit

1. Inspect the staged diff and path inventory. Unrelated staged work blocks one
   truthful message.
2. Select type from observable result and the narrowest stable owning scope. If
   the diff requires unrelated types/scopes, split only with existing authority;
   otherwise return the conflict.
3. Compose the subject, necessary body, and applicable immutable trailers. Do
   not encode tests, verdicts, projection state, mutable status, or agent identity,
   and write the message under
   [public text](../coordination/references/public-text.md).
4. Apply the Validation procedure below to the proposal and exact Git readback.
5. With commit authority, use normal Git porcelain without bypassing hooks;
   confirm one intentional logical change from the actual object and diff.
   Chain the validator and the commit
   (`pisct commit validate --file F && git commit -F F`) so an invalid message is
   never committed. Never use `git stash`, whose stack every worktree and session
   shares; set work aside in a temporary commit with a valid message.
6. Return full SHA or `not-created`, exact message, parsed trailers, paths,
   proposed/readback validation, semantic checks, and any blocker. This evidence
   neither grants review acceptance nor publication.

## Grammar

```text
type(scope)!: imperative summary

Optional body explaining why or non-obvious consequences.

Optional-Trailer: immutable value
```

`type`, one `scope`, `: `, and summary are required. `!`, body, and trailers are
conditional. Use UTF-8/LF. The complete subject is at most 72 characters and
targets 50 when clarity is unchanged.

No bracket prefix, hashtag, hierarchy code, comma-separated scope, duplicate
classification trailer, emoji, trailing period, or status belongs in the
subject. Two unrelated type/scope pairs require separate commits or a blocker.

## Type And Scope

Choose one lowercase type by resulting behavior, not file extension:

| Type | Primary result |
| --- | --- |
| `feat` | Adds or expands observable behavior or public capability. |
| `fix` | Corrects defective behavior. |
| `refactor` | Restructures production code without intended behavior change. |
| `perf` | Improves measured or structurally evident performance without contract change. |
| `test` | Changes tests, fixtures, or test infrastructure only. |
| `docs` | Changes prose, rustdoc, plans, reviews, guides, or generated API docs only. |
| `build` | Changes manifests, dependencies, lockfiles, toolchains, generators, or build mechanics. |
| `ci` | Changes tracked CI configuration without defining CI behavior. |
| `chore` | Maintenance fitting no other type. |
| `revert` | Intentionally reverses one earlier commit. |

A fix with tests is `fix`; a feature with docs is `feat`; generated output uses
its source change's type. Do not invent domain or workflow types such as
`style`, `plan`, `review`, `api`, `pointer`, `security`, or `release`.

Scope is exactly one stable lowercase kebab-case noun matching
`[a-z0-9]+(?:-[a-z0-9]+)*`, chosen from the narrowest owning module, domain, or
artifact class. Never use a branch, role, cycle/task code, or filename.

| Reserved scope | Meaning |
| --- | --- |
| `agents` | Repository guidance, plugin skills, profiles, or agent policy. |
| `api` | Public definitions or generated API audit artifacts. |
| `deps` | Dependency declarations or lockfile resolution. |
| `integration` | One indivisible cross-component/repository integration. |
| `msrv` | Rust/toolchain compatibility. |
| `plan` | Specifications, sequences, cycle plans, task briefs, or plan state. |
| `pointer` | Dependency-pointer movement without another primary change. |
| `release` | Version and release metadata. |
| `review` | Findings, adjudication, or review evidence. |
| `repo` | Truly repository-wide work without a narrower owner. |

Other scopes come from stable source/domain nouns such as `layout`, `parser`,
`runtime`, `coordination`, or `dashboard`.

## Summary And Body

Begin the summary with a precise lowercase imperative verb and name the concrete
behavior or artifact. Avoid vague verbs such as `update`, `change`, `adjust`,
`tweak`, `work on`, or `misc` when a specific action exists.

Omit the body when the subject explains a small change. Add it for rationale,
migration, ownership boundaries, non-obvious consequences, or source/generated
coupling. Explain why and what contract differs; do not paste logs, verdicts,
status, changed-file inventories, agent identity, or a repeated summary.

## Trailers And Special Cases

Use only immutable facts and prefer `git commit --trailer`:

| Trailer | Rule |
| --- | --- |
| `BREAKING-CHANGE:` | Required with `!`; explain incompatible contract and migration. |
| `Refs:` | Optional real issue, PR, specification, or external reference. |
| `Closes:` | Optional real issue closed by the commit. |
| `Reverts:` | Required for `revert`; full reverted object ID. |
| `Co-authored-by:` | Real human co-author with required identity only. |
| `Signed-off-by:` | Only when repository policy or the user requires it. |
| `Reviewed-by:` | Real named reviewer who supplied that attestation only. |

Never encode checks, priority, blockers, workspace, actor, hierarchy, projection
state, or Git attribution. Do not invent identities or attestations.

- Breaking changes require both `!` and `BREAKING-CHANGE:`.
- Reverts use `revert(scope): ...`, explain why in the body, and carry exactly
  one full 40- or 64-hex `Reverts:` value.
- `fixup!` and `squash!` are temporary unpublished autosquash subjects and never
  reviewed or published candidates.
- Do not use Git-generated merge subjects as authored templates or create a
  merge to evade this convention.
- Grandfather existing history; never rewrite it solely for normalization.

## Validation

Preflight `pisct` through PATH, rejecting alias/function shadowing or an earlier
unrelated executable. Check `pisct --version` once; supported output is
`pisct 0.2.x`, `pisct 0.3.x`, `pisct 0.4.x`, `pisct 0.5.x`, `pisct 0.6.x`, `pisct 0.7.x`, or `pisct 0.8.x`,
where `x` is a nonnegative patch number. Reuse `pisct:process`'s
discovery/version evidence while PATH and shell
resolution remain unchanged;
otherwise repeat preflight. Use the checked command by name. A missing, non-executable,
or incompatible binary is a CLI availability blocker; report the observed
PATH/version problem. Never substitute manual validation or acquire a
replacement merely to unblock a commit. Explicitly pre-approved CLI setup needs
no renewed approval; complete it separately, then repeat discovery and validation.

Before creation, write the exact full proposal to an invocation-owned temporary
message file. Following `pisct:process`'s direct-command policy, invoke the
validator directly and correct every error:

```text
pisct commit validate --file /absolute/message-file
```

The command must resolve to the preflighted executable. File input preserves the
exact proposal for validation and possible retry. The validator
reads only that bounded regular file, never Git or coordination state. Exit 0
means valid, 1 means syntax-invalid, and 2 means invocation, I/O, encoding, or
output failure. It neither normalizes the file nor creates a commit.

It checks grammar, line endings, subject/body separation, one final contiguous
allowed trailer block, breaking
pairing, and revert requirements, returning bounded code/line diagnostics.

After creation, read the exact full message into a separate temporary file using
normal Git tooling; validate that readback file again. Inspect the object ID,
stat, and diff. Remove only the owned temporary files after validation.
Independently confirm type/scope truth, message accuracy, editorial rules such as
the emoji prohibition, one logical changed-path
set, and real references/identities. Syntax validation cannot prove those facts.

Examples:

```text
feat(coordination): support modeled assignment correction
docs(agents): compress coordination guidance
build(msrv): raise Rust version to 1.97
```

## Correction

A message defect does not authorize history rewriting. Amend unpublished work
only with amend authority, explicit or standing under `pisct:coordination`, and
no dependent concurrent work. Do not amend a commit already used as a review,
integration, publication, or dependent-work basis without explicit authority
covering those consequences; otherwise create a corrective commit or return the
conflict. Never rewrite or force-push published history; `pisct:pull-requests`
owns the one exception, for a branch that has not landed. Temporary autosquash
subjects must not survive into reviewed or published candidates.

For message-only work, return the proposed subject, body requirement, trailers,
and validation result.
