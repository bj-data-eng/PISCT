---
name: repository-setup
description: Set up or audit a GitHub repository for the PISCT delivery convention - merge settings, a default-branch ruleset, pull-request hygiene checks, tracker labels, security and Actions settings, and the guide section that records them. Use when creating a repository, adopting PISCT in an existing one, or checking a repository against the convention.
---

# Repository Setup

Bring a GitHub repository to the convention `pisct:pull-requests` and
`pisct:tracking` assume, or report how it differs. Changing a repository's
settings needs the user's authority for that repository; an audit only reads.

## Read First

Confirm `gh` is signed in with admin permission on the repository
(`gh api repos/OWNER/REPO -q .permissions.admin`). Then read its current state:
the repository settings (`gh api repos/OWNER/REPO`), rulesets
(`gh api repos/OWNER/REPO/rulesets` and each ruleset by id), classic branch
protection on the default branch (a 404 means none), Dependabot alerts
(`gh api repos/OWNER/REPO/vulnerability-alerts` answers 204 when on and 404 when
off), Actions workflow permissions, labels, `.github/workflows/` and the
workflows GitHub has registered (`gh api repos/OWNER/REPO/actions/workflows`),
and the repository guide. Report every difference from the sections below, and
any registered workflow whose file no longer exists, before changing anything.
Keep any setting the guide deliberately records differently.

Rulesets need a public repository or a paid plan. When GitHub refuses them,
report that the convention cannot be enforced there, apply the rest, and land
pull requests by a manual merge commit whose subject is the title with the pull
request number.

## Merge Settings

Set merge commits as the only merge method, the merge-commit title from the pull
request title and its message from the pull request body, auto-merge on, head
branches deleted after merge, and the update-branch button off, since a branch
is brought up to date by rebasing:

```sh
gh api -X PATCH repos/OWNER/REPO \
  -F allow_merge_commit=true -F allow_squash_merge=false -F allow_rebase_merge=false \
  -f merge_commit_title=PR_TITLE -f merge_commit_message=PR_BODY \
  -F allow_auto_merge=true -F delete_branch_on_merge=true -F allow_update_branch=false
```

## Pull Request Checks

Copy [the hygiene workflow](references/pr-hygiene.yml) to
`.github/workflows/pr-hygiene.yml` unchanged. Its four jobs check the title as
the merge subject and the trailers its body needs, closing keywords, banned
text, and the branch name; [the check requirements](references/checks.md) state
exactly what each job accepts and rejects. Use them to explain a failure or to
check a title and body before opening a pull request.

Banned text is the repository's own choice. Put one case-insensitive extended
regular expression per line in `.github/hygiene/banned`, and one glob per line
in `.github/hygiene/exempt` for paths whose names and contents are not checked,
as git pathspec globs from the repository root (use `**/` to match at any
depth); write a pattern so the file does not match itself, for example `[w]ord`.
With no patterns the job passes. Ask the user for the list; never copy another
repository's.

Land the workflow through a pull request before the ruleset requires its checks.
Nothing is required of that first pull request yet, so GitHub may refuse
auto-merge for it: once its four checks pass, merge it with the subject and
body the merge settings would give:

```sh
gh pr view N --json body -q .body | gh pr merge N --merge --subject "TITLE (#N)" --body-file -
```

## Default-Branch Ruleset

Create the ruleset in [the check requirements](references/checks.md#ruleset): it
targets the default branch, rejects force pushes, requires a pull request with
no required approvals and the merge-commit method only, and requires the four
hygiene checks with the branch up to date. It has no bypass actors. Save its
JSON to a file outside the repository and pass that file:

```sh
gh api -X POST repos/OWNER/REPO/rulesets --input RULESET_FILE
```

Update an existing ruleset for the default branch with `PUT` on its id instead
of adding a second one. When the guide requires reviews or further checks, add
them to this ruleset. With no bypass actors, nobody can push to the default
branch directly once the ruleset is active, administrators included: every later
change, this skill's own guide update among them, goes through a pull request.

## Labels

Create these baseline tracker labels when they are missing, for review
acceptance, scope exclusion, and scheduling priority, unless the guide or the
user sets other names; leave existing labels unchanged:

| Label | Colour | Description |
| --- | --- | --- |
| `review-clean` | `0e8a16` | Required review accepted for the issue's scope. |
| `not-planned` | `cfd3d7` | Considered explicitly and excluded from the supported product scope. |
| `P0` | `b60205` | Scheduling priority P0 (highest). |
| `P1` | `d93f0b` | Scheduling priority P1. |
| `P2` | `fbca04` | Scheduling priority P2. |
| `P3` | `c5def5` | Scheduling priority P3 (lowest). |

Ownership and component labels depend on the repository's structure; create them
only from the user's direction or the guide.

## Security And Actions

Turn on secret scanning and push protection, and Dependabot alerts. Leave
Dependabot security updates as they are unless the user asks: its pull requests
use their own branch names and titles and do not meet the hygiene checks.

```sh
gh api -X PATCH repos/OWNER/REPO --input - <<'JSON'
{"security_and_analysis": {"secret_scanning": {"status": "enabled"},
 "secret_scanning_push_protection": {"status": "enabled"}}}
JSON
gh api -X PUT repos/OWNER/REPO/vulnerability-alerts
gh api -X PUT repos/OWNER/REPO/actions/permissions/workflow \
  -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
```

## Record And Verify

Record the conventions in the repository guide's Administration section with
`pisct:agents-template`: the tracker and its label dimensions, the required
checks, the scratch location, and anything that differs from
`pisct:pull-requests`. Correct any guide statement the new checks make untrue,
such as one saying pull requests start no workflows. Create a README with
`pisct:readme-template` or a NOTICE with `pisct:attribution` only when the user
asks.

Read back every setting, the ruleset, and the labels, and report each one with
its value and any setting that could not be applied.