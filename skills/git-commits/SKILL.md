---
name: git-commits
description: Use whenever composing, creating, amending, or validating an authored Git commit message in a PISCT repository. Standardizes type and scope tags, summaries, bodies, trailers, and correction checks without loading delivery workflow or defining CI behavior.
---

# PISCT Git Commits

Produce concise, truthful messages for one logical change. This skill governs
message structure only; the caller owns permission to stage, commit, amend,
rewrite, or publish.

## Authority

- Load `references/commit-convention.md`; it owns types, scopes, grammar, bodies,
  trailers, special cases, and validation.
- The packaged `scripts/pisct-commit` is machine authority for syntax. Missing tooling or any
  invalid result blocks `VALID`.
- The agent verifies semantic truth against the staged/committed diff. Git owns
  tree, ancestry, author, object ID, and message readback; the plane derives
  assignment attribution at submission.
- This skill grants no hook, CI, release, branch, merge, or publication policy.
  Apply it to new authored commits without normalizing old history.

## Compose Or Commit

1. Inspect the staged diff and path inventory. Unrelated staged work blocks one
   truthful message.
2. Select type from observable result and the narrowest stable owning scope. If
   the diff requires unrelated types/scopes, split only with existing authority;
   otherwise return the conflict.
3. Compose the subject, necessary body, and applicable immutable trailers. Do
   not encode tests, verdicts, projection state, mutable status, or agent identity.
4. Resolve this skill's actual directory and check its `scripts/pisct-commit`
   executable with `--version`. Follow the convention's file-input validation
   procedure for the exact full proposal. Correct every error; never replace
   this gate with manual syntax inspection or the legacy MCP.
5. When commit authority exists, use normal Git porcelain and never bypass
   hooks. Read the full message, object, stat, and diff back; revalidate and
   confirm one intentional logical change.
6. Return full SHA or `not-created`, exact message, parsed trailers, paths,
   proposed/readback validation, semantic checks, and any blocker. This evidence
   neither replaces plane submission nor grants publication.

## Correction

A message defect does not authorize history rewriting. Amend unpublished work
only with explicit amend authority and no dependent concurrent work. Never amend
an already-submitted assignment; return it for a modeled correction and fresh
Git basis. Never rewrite or force-push published history. Temporary autosquash
subjects must not survive into reviewed or published candidates.

For message-only work, return the proposed subject, body requirement, trailers,
and validation result.
