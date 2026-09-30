---
name: readme-template
description: Use when creating, normalizing, or checking a repository-root README.md and its four-part documentation portal. Does not govern nested READMEs or invent product, policy, support, compatibility, or stewardship facts.
---

# PISCT README Portal

Create a concise human entry point backed by current repository evidence. The
root README owns adoption and documentation navigation; `AGENTS.md` separately
owns agent discovery, authority mapping, and command inventory.

Use `$pisct:documentation-writing` for the reader-facing explanations and examples
within the portal's pages; this skill retains ownership of their roles and scope.

## Choose The Mode

| Mode | Mutation authority |
| --- | --- |
| `create` | When the root README is absent, create it and the four-document pack. The README request implicitly authorizes that pack. |
| `normalize` | Revise an existing root README. Create missing companion documents only when the user or coordinator envelope explicitly authorizes the pack; otherwise preserve existing paths and report the missing category. |
| `check` | Inspect and report only. Never modify files. |

The caller must select or clearly imply one mode. This skill grants no source,
policy, installation, commit, publication, or nested-README authority.

## Resolve Evidence

1. Resolve the exact repository root and inspect status without disturbing
   unrelated work.
2. Read applicable committed instructions, manifests, package metadata, public
   entry points, examples, tests, existing documentation, source-backed CLI
   help, and stewardship files only as needed.
3. Load [the README portal template](references/readme-template.md) and apply its
   repository-type proof, document roles, and semantic checks.
4. Treat conflicting authoritative sources, an unverifiable start action, or
   unauthorized missing companions as a blocker. Report exact evidence instead
   of guessing.

Use relative links for repository files. Run a start command only when source
supports it and all required tooling is already present; use offline/no-fetch
mode. Never invent commands, badges, URLs, channels, policies, compatibility,
status, maintenance, license, security, contribution, or product claims.

## Required Result

Preserve valuable project-specific material: keep portal content in the root
README and, when mutation authority permits, move deeper material to its owning
companion category. Do not silently delete unique content.

Report the mode, changed or checked paths, sources used for each mutable fact
class, link and start-proof results, preserved or moved material, and every
unresolved conflict or authorization blocker.
