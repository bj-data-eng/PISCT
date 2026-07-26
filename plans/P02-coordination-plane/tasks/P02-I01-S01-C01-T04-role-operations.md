# P02/I01/S01/C01/T04 Role Operations

## 01. Objective

Expose the minimal role-oriented MCP surface and construct frozen prompts and
verification evidence from current plane state.

## 02. Work

- Implement coordinator, worker, reviewer, document, commit, dashboard, and
  administrative tool families from the P02 directive.
- Make `coordinator_next` select and check out one deterministic action.
- Compile path-only role prompts from exact relevant sections and runtime state.
- Bind prompts and submissions to assignment generation and context digest.
- Implement typed check providers and strict `.surgeist/checks.json`
  declarations loaded from the accepted Git tree, including schema denial of
  unknown fields, provider-specific argument validation, and policy
  blob/content digests.
- Add the initial `surgeist-agent` check declaration and require a valid
  declaration during P02 project repository registration.
- Keep worker and reviewer tools read-only.
- Make compact summaries the default and complete JSON explicit.
- Generate fully inlined MCP schemas from Rust types.

## 03. Acceptance

1. The normal tool list is role-readable and contains no P01 aliases.
2. A worker or reviewer cannot mutate coordination state.
3. The same state always selects the same next action.
4. Prompts omit unrelated documents and workflow material.
5. Stale, wrong-role, wrong-path, and replay-conflicting submissions fail
   deterministically.
6. No check accepts a shell string.
7. Check output and duration are bounded.
8. Compact output supports ordinary decisions without loading full JSON.
9. A worktree policy edit cannot govern the assignment created from its base.
10. Invalid or missing committed check declarations fail project registration.

## 04. Evidence

Cover route annotations and schemas, role authorization, deterministic
selection, prompt dependency slicing, stale contexts, provider validation,
process outcomes, and compact/JSON parity.
