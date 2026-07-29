---
name: agents-template
description: Use when creating, replacing, normalizing, or checking a Surgeist root or leaf repository AGENTS.md against the canonical repository-guide template. Does not load the complete delivery workflow or invent mutable repository facts.
---

# Surgeist AGENTS.md Template

Create or normalize one repository-local `AGENTS.md` as a concise discovery
guide. The guide maps mutable facts to their authoritative sources and records
repository ownership and boundaries. It does not duplicate the Surgeist
workflow.

## Scope

- Use this skill only for an `AGENTS.md` in the root `surgeist` repository or an
  independent `surgeist-*` leaf repository.
- A requested create, replacement, or normalization authorizes changes only to
  that `AGENTS.md`. Do not change source, manifests, plans, CI, generated
  artifacts, plugin policy, or sibling repositories unless separately requested.
- Do not stage, commit, publish, or mutate the coordination plane unless the user
  explicitly requests that separate action. When a commit is authorized, use
  `$surgeist-agent:git-commits` for its message.
- When updating an existing guide, preserve correct repository-specific facts,
  stricter constraints, and specialized command notes. Normalize their placement
  without erasing them.

## Build The Guide

1. Resolve the exact Git root and classify it as root or leaf. Inspect status and
   preserve unrelated work.
2. Read the current `AGENTS.md` when present, `Cargo.toml`, `src/lib.rs`, README,
   tracked tests, task runner and CI configuration when present, and root
   integration sources when that relationship is described.
3. Load `references/repository-guide-template.md`. Select exactly one root or
   leaf layout and resolve every declared template field from current source.
4. Keep the standard section order. Put repository-specific detail under its
   owning section instead of creating another workflow, planning, review, or Git
   procedure.
5. If authoritative sources disagree, do not guess or widen scope. Preserve the
   conflict in the report and stop before writing the disputed fact as policy.
6. Write the smallest complete guide. Remove every unused optional block and
   every template marker.

## Required Properties

The resulting guide must:

- begin with the exact two-line standalone-skill selector in the template;
- identify one repository and its root-or-leaf ownership role;
- distinguish repository facts from standalone-skill-owned workflow;
- map package, public-front-door, behavior, test, command, and integration facts
  to current authoritative sources;
- state the narrow domain boundary and nearest exclusions;
- identify the root-owned API generator and artifacts without copying them into
  leaves;
- list only commands supported by present manifests or tracked configuration;
- end with an observable discovery-completion predicate; and
- contain no copied general-development workflow or authority to install,
  mutate, commit, or publish.

## Validate

After every material edit:

1. scan the final guide for unresolved `[[` or `]]` template markers and
   placeholder prose;
2. verify every named path, package, feature, command, repository, and ownership
   statement against current source;
3. confirm the standard headings appear once and in the selected layout order;
4. confirm the exact standalone-skill selector appears once and no legacy
   plugin selector remains;
5. check LF endings, one final newline, trailing whitespace, and
   `git diff --check -- AGENTS.md`;
6. inspect the complete `AGENTS.md` diff and prove no unrelated file was changed.

Do not dispatch an independent reviewer for this documentation-only task.
Return the guide state, authoritative sources used, checks run, and any exact
source conflict that blocked completion.
