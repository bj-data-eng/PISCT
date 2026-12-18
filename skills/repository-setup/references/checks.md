# Pull Request Checks And Ruleset

The [hygiene workflow](pr-hygiene.yml) runs on every pull request when it is
opened, edited, reopened, or synchronized. Each job's name is the exact context
the ruleset requires.

## Title is a valid merge subject

The title becomes the merge-commit subject with ` (#N)` appended, and the body
becomes the merge commit's body. The job fails when any of these holds:

- The title does not match
  `^(feat|fix|refactor|perf|test|docs|build|ci|chore|revert)\([a-z0-9]+(-[a-z0-9]+)*\)!?: [a-z]`:
  one type from `pisct:git-commits`, one lowercase kebab-case scope of letters
  and digits, an optional `!`, then `: ` and a summary starting with a lowercase
  ASCII letter.
- The title ends with a period.
- The title plus ` (#N)`, with the real pull request number, is longer than 72
  characters.
- The title has `!` and the body does not contain exactly one line matching
  `^BREAKING-CHANGE: ` followed by a non-space character.
- The title has no `!` and the body contains a `BREAKING-CHANGE: ` line.
- The title type is `revert` and the body does not contain exactly one line
  starting `Reverts:`, matching `^Reverts: ([0-9a-f]{40}|[0-9a-f]{64})$`.
- The title type is `revert` and the body has no other line of explanation: a
  line that is neither blank nor of the form `Token: value`.
- The title type is not `revert` and the body contains a line starting
  `Reverts:`.

Carriage returns in the body are ignored. These rules agree with
`pisct commit validate` on the subject and on the breaking-change and revert
trailers; the validator also rejects trailer-like lines in the middle of a body,
which this job does not check.

## One closing keyword per issue

The job reads the pull request body and every commit message, ignoring fenced
code blocks and inline code. It fails when a closing keyword (`close`, `closes`,
`closed`, `fix`, `fixes`, `fixed`, `resolve`, `resolves`, `resolved`, with or
without a colon) is followed by more than one issue reference joined by a comma,
semicolon, slash, `&`, `and`, or `or`, because GitHub links only the first issue
of such a list. It lists the issues the pull request closes in the job summary.

## No banned text in the pull request, commits, paths or files

The job reads `.github/hygiene/banned`: one case-insensitive extended regular
expression per line, ignoring blank lines and lines starting with `#`. With no
patterns it passes. It fails when:

- the patterns do not form a valid extended regular expression;
- a pattern matches a line of the pull request title or body;
- a pattern matches a line of any commit message;
- a pattern matches a tracked path; or
- a pattern matches a line of a tracked text file.

Paths matching a glob in `.github/hygiene/exempt` (git pathspec globs from the
repository root, one per line) are skipped in the path and file checks, and so
is `.github/hygiene/` itself. A failed read from GitHub fails the job.

## Suggested Banned Text

This is the list the convention's repositories use; offer it as the starting
point. The first two patterns name development tools, so text, commits, and
files say what changed rather than which tool helped; the rest are words kept
out of the project's prose and identifiers. Drop a pattern the repository must
contain, such as a tool name in a repository that integrates with that tool.

`.github/hygiene/banned`:

```text
# Development tool names
[c]odex
[c]laude
# Words kept out of prose and identifiers
[h]onest
[n]obody
[g]enuine
```

`.github/hygiene/exempt`:

```text
**/README
**/README.*
references/**
.claude/skills/**
.gitignore
```

README files may name the tools, retained specification captures under
`references/` keep their original wording, a local tool folder's committed skill
links keep their paths, and `.gitignore` may name the local tool folder it
ignores. Each exemption skips every pattern, in both the path and the content
checks. Remove an exemption the repository does not need.

## Branch follows branch/\<topic\>

The job passes on every branch. It warns when the head branch does not start
with `branch/` followed by at least one character, because an assignment may
name another branch.

## Ruleset

Save this JSON to a file and create the ruleset from it. Every required check
context matches a job name above exactly, and `15368` is the GitHub Actions
integration.

```json
{
  "name": "default branch",
  "target": "branch",
  "enforcement": "active",
  "bypass_actors": [],
  "conditions": {
    "ref_name": {
      "include": ["~DEFAULT_BRANCH"],
      "exclude": []
    }
  },
  "rules": [
    { "type": "non_fast_forward" },
    {
      "type": "pull_request",
      "parameters": {
        "allowed_merge_methods": ["merge"],
        "dismiss_stale_reviews_on_push": true,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "required_approving_review_count": 0,
        "required_review_thread_resolution": false
      }
    },
    {
      "type": "required_status_checks",
      "parameters": {
        "do_not_enforce_on_create": false,
        "strict_required_status_checks_policy": true,
        "required_status_checks": [
          { "context": "Title is a valid merge subject", "integration_id": 15368 },
          { "context": "One closing keyword per issue", "integration_id": 15368 },
          { "context": "No banned text in the pull request, commits, paths or files", "integration_id": 15368 },
          { "context": "Branch follows branch/<topic>", "integration_id": 15368 }
        ]
      }
    }
  ]
}
```
