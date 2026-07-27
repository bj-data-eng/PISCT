# Surgeist Commit Convention

This convention extends
[Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/)
with a closed Surgeist type set, a required scope, and Git-native trailers. Git's
[`git commit`](https://git-scm.com/docs/git-commit),
[`git interpret-trailers`](https://git-scm.com/docs/git-interpret-trailers), and
[`pretty-formats`](https://git-scm.com/docs/pretty-formats) define the underlying
creation, trailer, and readback mechanisms. The stricter
`validate_commit_message` MCP contract owns Surgeist acceptance.

## Contents

- [Message Shape](#message-shape)
- [Classification Tags](#classification-tags)
- [Types](#types)
- [Scopes](#scopes)
- [Summary](#summary)
- [Body](#body)
- [Trailers](#trailers)
- [Special Cases](#special-cases)
- [Validation](#validation)
- [Examples](#examples)

## Message Shape

Every normal authored commit has this shape:

```text
type(scope)!: imperative summary

Optional body explaining why or non-obvious consequences.

Optional-Trailer: immutable value
```

The `!`, body, and trailers are conditional. Type, one scope, colon, one space,
and summary are required. Use UTF-8 with LF line endings.

## Classification Tags

The type and scope are the only required classification tags. They occupy fixed
positions in the first line, so consumers can classify a commit from its subject
without parsing prose or loading another file.

Do not add bracket prefixes, hashtags, comma-separated scope piles, duplicate
classification trailers, or hierarchy codes to the subject. A commit that needs
two unrelated type/scope pairs needs separate commits or an explicit blocker.

## Types

Use exactly one lowercase type from this closed set.

| Type | Use when the commit primarily... |
| --- | --- |
| `feat` | Adds or expands observable product behavior or a public capability. |
| `fix` | Corrects behavior that was defective. |
| `refactor` | Restructures production code without intended behavior change. |
| `perf` | Improves measured or structurally evident performance without changing the contract. |
| `test` | Changes tests, fixtures, or test infrastructure without production behavior change. |
| `docs` | Changes prose, rustdoc, plans, specifications, review records, guides, or generated API documentation only. |
| `build` | Changes manifests, dependencies, lockfiles, toolchains, generators, or build mechanics. |
| `ci` | Changes tracked continuous-integration configuration; this taxonomy defines no CI behavior. |
| `chore` | Performs repository maintenance that fits none of the types above. |
| `revert` | Intentionally reverses one earlier commit. |

Select by resulting behavior, not file extension or task label. A regression fix
with a new test is `fix`, not `test`; a feature with docs is `feat`, not `docs`.
Generated artifacts committed with their source use the source change's type.

Do not use domain names such as `style`, `layout`, or `render` as types. They are
scopes. Do not use custom `plan`, `review`, `api`, `pointer`, `security`, or
`release` types; use the standard type with the reserved scope below.

## Scopes

Every normal authored commit requires exactly one scope. A scope is one stable,
lowercase kebab-case noun matching `[a-z0-9]+(?:-[a-z0-9]+)*`.

Use the narrowest owning module, domain, or artifact class. Repository identity
is already available from Git, so use `repo` for a genuinely repository-wide
change instead of repeating the repository name.

These scopes have fixed cross-repository meanings:

| Scope | Meaning |
| --- | --- |
| `agents` | `AGENTS.md`, plugin skills, agent profiles, or agent policy. |
| `api` | Public API definitions or generated API audit artifacts. |
| `deps` | Dependency declarations or lockfile resolution. |
| `integration` | Root facade composition or one indivisible cross-crate integration. |
| `msrv` | Rust version or toolchain compatibility. |
| `plan` | Specifications, sequences, cycle plans, task briefs, or plan state. |
| `pointer` | Root submodule pointer movement without another primary change. |
| `release` | Version and release metadata. |
| `review` | Review findings, adjudication, or review evidence documents. |
| `repo` | A truly repository-wide change with no narrower stable owner. |

Other scopes come from stable source modules or domain nouns such as `layout`,
`parser`, `runtime`, `coordination`, or `dashboard`. Do not use a temporary branch,
worker, reviewer, cycle code, task code, or file name as a scope.

## Summary

The summary must:

- use imperative present tense and begin with a lowercase verb;
- name the concrete behavior or artifact changed;
- contain no trailing period, emoji, ticket prefix, hierarchy code, or status;
- avoid vague verbs such as `update`, `change`, `adjust`, `tweak`, `work on`, or
  `misc` when a precise action is available;
- keep the complete subject at 72 characters or fewer and target 50 when clarity
  is unchanged.

Useful verbs include `add`, `allow`, `bind`, `centralize`, `clarify`, `complete`,
`correct`, `document`, `enforce`, `expose`, `preserve`, `prevent`, `record`,
`reject`, `remove`, `require`, `restore`, `route`, and `verify`. This is guidance,
not a closed verb list.

## Body

Omit the body when the subject completely explains a small change. Add a body
when the reason, migration, ownership boundary, non-obvious consequence, or
source/generated-artifact coupling matters.

Describe why the change is needed and what contract now differs. Do not paste
test logs, review verdicts, task status, a changed-file inventory, or a summary
that merely repeats the subject. Wrap prose near 72 characters when practical.

## Trailers

Trailers are optional and contain immutable facts only. Add them with
`git commit --trailer` when possible. Allowed trailer tokens are:

| Trailer | Rule |
| --- | --- |
| `BREAKING-CHANGE:` | Required with `!` for an incompatible public contract; explain the migration. |
| `Refs:` | Optional real issue, pull request, specification, or external reference. |
| `Closes:` | Optional real issue closed by the commit. |
| `Reverts:` | Required for `revert`; use the full reverted commit object ID. |
| `Co-authored-by:` | Use only for a real human co-author with the required identity. |
| `Signed-off-by:` | Use only when the repository or user explicitly requires sign-off. |
| `Reviewed-by:` | Use only for a real named reviewer who explicitly supplied that attestation. |

Use `BREAKING-CHANGE` with a hyphen so both Conventional Commits and Git's
trailer parser can consume it. Do not invent people, agents, sessions, or review
attestations.

Do not encode check results, verification status, priority, blockers, workspace,
actor, hierarchy identity, or Git attribution in trailers. Those facts change
after commit creation or already belong to the coordination plane. Rewriting an
immutable commit to refresh mutable status would invalidate its object ID.

## Special Cases

- A breaking change uses both `!` and `BREAKING-CHANGE:`.
- A revert uses `revert(scope): ...`, explains why in the body, and includes
  `Reverts:` with the full SHA.
- Temporary `fixup!` and `squash!` subjects are permitted only before autosquash;
  they never satisfy a reviewed or published candidate.
- Git-generated merge commits are not a template for authored subjects. Do not
  create a merge merely to bypass this convention.
- Existing nonconforming history is grandfathered. Do not rewrite it solely for
  message consistency.

## Validation

Before creating a commit, call the read-only MCP tool `validate_commit_message`
with the exact full proposed message:

```json
{
  "message": "fix(parser): reject empty selector"
}
```

The tool deterministically checks:

- the closed type set, required lowercase kebab-case scope, header delimiters,
  lowercase summary start, 72-character subject limit, and trailing period;
- LF line endings, subject/body separation, and single-line trailer syntax;
- one final contiguous trailer block, with misplaced, malformed, and unknown
  trailer-like lines rejected;
- the exact trailer allowlist and non-empty trailer values;
- one-to-one `!` and `BREAKING-CHANGE:` pairing;
- a revert body, exactly one `Reverts:` trailer, and its full 40- or
  64-character hexadecimal object ID;
- that `Reverts:` does not appear on another commit type.

Every returned error is blocking. Continue only when `valid` is `true`. The tool
also returns the parsed subject, type, scope, breaking marker, trailers, and typed
errors; it does not inspect the repository or mutate Git or coordination state.

After Git creates the commit, read back the exact object:

```sh
sha=$(git rev-parse HEAD)
git show -s --format=%B "$sha"
git show --stat --oneline "$sha"
```

Call `validate_commit_message` again with that exact full readback. Independently
inspect the committed diff to confirm the selected type and scope are truthful,
the summary and body accurately describe the change, every committed path belongs
to that one change, and every reference or human identity is real. These semantic
checks cannot be inferred from message syntax alone.

## Examples

```text
feat(coordination): support modeled assignment correction
fix(layout): preserve native worktree paths
refactor(text): model inline alignment explicitly
test(parity): cover explicit root fixtures
docs(plan): define atomic layout generation cycle
docs(agents): codify repository guide layout
build(msrv): raise Rust version to 1.97
chore(pointer): advance surgeist-render
docs(api): refresh public API audit
```

Invalid subjects include plain imperative titles without tags, `docs:` without a
scope, `style:` with a domain used as a type, `plan(generator):` with a custom
type, `[layout] fix ...` with bracket tags, and any multi-scope header.
