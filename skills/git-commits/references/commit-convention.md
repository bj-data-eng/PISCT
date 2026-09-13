# PISCT Commit Convention

This is a closed extension of
[Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/).
Git owns message creation, trailers, and readback; the local `pisct commit validate`
command owns PISCT syntax acceptance.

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
`pisct 0.2.x`, `pisct 0.3.x`, `pisct 0.4.x`, or `pisct 0.5.x`, where `x` is a
nonnegative patch number. Reuse `$pisct:process`'s discovery/version evidence while PATH and shell
resolution remain unchanged;
otherwise repeat preflight. Use the checked command by name. A missing, non-executable,
or incompatible binary is a CLI availability blocker; report the observed
PATH/version problem. Never substitute manual validation or acquire a
replacement merely to unblock a commit. Explicitly pre-approved CLI setup needs
no renewed approval; complete it separately, then repeat discovery and validation.

Before creation, write the exact full proposal to an invocation-owned temporary
message file. Following `$pisct:process`'s direct-command policy, invoke the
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
