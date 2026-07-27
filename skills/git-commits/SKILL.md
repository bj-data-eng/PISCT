---
name: git-commits
description: Use whenever composing, creating, amending, or validating an authored Git commit message in a Surgeist repository. Standardizes type and scope tags, summaries, bodies, trailers, and correction checks without loading delivery workflow or defining CI behavior.
---

# Surgeist Git Commits

Produce concise commit messages that are consistent for humans and cheap for
future automation to parse. This skill governs message structure only.

## Authority

- The caller's active Surgeist skill or explicit user request owns permission to
  stage, commit, amend, rewrite, or publish. Invoking this skill grants none of
  those actions.
- `references/commit-convention.md` owns the allowed types, required scope,
  summary grammar, body rules, trailer vocabulary, and exceptions.
- The read-only `commit_validate` MCP tool is the machine authority for
  subject syntax, message shape, allowed trailers, breaking-change pairing, and
  revert requirements. A missing tool or `valid: false` result blocks `VALID`.
- The agent remains responsible for semantic checks that require the staged or
  committed diff: truthful type and scope, concrete imperative wording, body
  accuracy, and real reference or human identities.
- Git owns the staged tree, commit object, ancestry, author information, and
  generated object ID. The coordination plane derives current assignment spans
  and attribution from the reserved worktree at coordinator submission.
- This skill does not define commit hooks, CI jobs, workflow triggers, release
  automation, branch policy, merge strategy, or publication procedure.
- Apply the convention to new authored commits. Never rewrite existing history
  merely to normalize old messages.

## Compose And Commit

1. Inspect the exact staged diff and changed-file inventory. Stop if unrelated
   staged work prevents one truthful message.
2. Load `references/commit-convention.md`. Select the type from observable
   behavior, then select one stable scope from the narrowest owning surface.
3. If the staged diff requires more than one type or unrelated scope, split it
   only when the caller already has authority to change commit boundaries.
   Otherwise return the exact scope conflict.
4. Write the subject, optional body, and only applicable immutable trailers.
   Do not encode tests, review verdicts, projection state, or agent identity.
5. Call `commit_validate` with the exact proposed full message. Correct
   every returned error and repeat until `valid: true`; never override or replace
   this gate with manual syntax inspection.
6. Create the commit through normal Git porcelain. Prefer `git commit --trailer`
   for trailers so Git performs canonical placement and duplicate handling.
   Never bypass repository hooks with `--no-verify`.
7. Read the resulting full message and object ID back from Git. Call
   `commit_validate` again with the exact Git message, then confirm the
   commit contains exactly the intended change and passes the semantic checks.
8. Return the full SHA, subject, parsed trailers, changed-file inventory, and
   validation result to the caller. This evidence does not replace the plane's
   worktree-derived submission result or grant publication authority.

## Correct A Message

A message defect does not itself authorize rewriting history.

- Before publication, amend only when the caller has amend authority and no
  concurrent work depends on the old object ID.
- If the assignment was already submitted, do not amend. Return the conflict so
  the coordinator can select the modeled correction path and a fresh Git basis.
- After publication, do not rewrite or force-push. Return the exact convention
  violation to the owning workflow for a forward correction decision.
- Temporary `fixup!` or `squash!` subjects are allowed only on unpublished
  autosquash work and must not remain in a reviewed or published candidate.

## Return

For message-only composition, return the proposed subject, body requirement,
and trailers. For an authorized commit or validation, return:

```text
SURGEIST_COMMIT_RESULT
status: VALID | INVALID | BLOCKED
sha: full object ID or not-created
subject: exact first line
trailers: parsed immutable trailers or none
files: exact committed paths or proposed staged paths
checks: proposed MCP validation, Git-readback MCP validation, and semantic diff checks
blocker: none or exact authority/scope/convention conflict
```
