---
name: documentation-writing
description: Write or revise human-readable handwritten technical documentation as interlinked Markdown readable directly on GitHub. Use for explanations, task guides, and editorial improvement; generated API documentation and technical policy decisions have separate owners.
---

# Documentation Writing

Help a reader understand the software and accomplish a task without sacrificing
technical precision. Work within the caller's authorized documents and existing
information architecture; editing prose does not authorize changing implementation
or deciding new product behavior.

## Establish The Reader And Evidence

Identify who will read the document, what they need to understand or do, and the
knowledge they can reasonably bring. Infer these from the request and neighboring
pages; ask only when an unresolved audience or purpose materially changes the
result. Read the relevant source, interfaces, tests, examples, and current docs
before explaining behavior. Distinguish shipped implementation from intended
design, and state uncertainty rather than filling evidence gaps with plausible
claims.

Use `pisct:design-and-writing` when the task requires resolving material design
or policy decisions or establishing authoritative requirements. It owns technical
authority and evidence; this skill owns reader-facing explanation. Use
`pisct:readme-template` when the request concerns a root README portal and its
page roles. Preserve those roles without imposing a new pack or layout on an
ordinary documentation edit. Neither companion needs loading for every prose
revision.

## Build The Explanation

Lead with the reader's purpose and the mental model needed to follow the normal
path. Introduce specialized terms when they become useful. Explain how the parts
relate and why a step or distinction matters before presenting exhaustive
contracts, variants, or internal details. Keep a caveat beside the action or
claim it qualifies when postponing it would mislead the reader.

Use paragraphs to connect claims, causes, and consequences. Choose headings for
reader questions or tasks, lists for actual steps or parallel choices, and tables
for comparisons. Avoid converting a dense inventory into a differently formatted
inventory. Do not impose word limits, a fixed heading count, or a universal page
template; a narrow reference can remain compact while a guide develops its ideas.

For a task guide, give a progressive example with enough setup to use it: the
starting state, inputs, action, observable result, and an explanation of that
result. Build on the same example where useful. Keep identifiers and commands
source-backed; distinguish illustrative output from observed results. Address
relevant failure or recovery behavior after the normal path, while keeping any
prerequisite or safety condition before the action it governs. Do not imply an
example was executed when it was only inspected.

When revising, integrate changes into the owning explanation. Remove obsolete
or repeated prose while preserving unique useful information. Do not append
development summaries, conversation history, or a second account of the same
behavior. Preserve exact semantics, identifiers, conditions, ownership, limits,
and failure/completion behavior even when shortening the explanation. An
unresolved technical conflict belongs with its authority; do not smooth it away
as an editorial choice.

## Connect And Check The Documents

Keep each substantial explanation in its canonical page and link to it where
readers need it. Use meaningful relative `.md` links and heading links for
repository navigation. Respect existing page locations; if an authorized heading
or path change breaks incoming links, repair the affected links within scope or
report the remaining navigation work.

Write under [public text](../coordination/references/public-text.md). Use
ordinary GitHub-renderable Markdown: hierarchical headings, paragraphs,
lists, tables where useful, and language-tagged fenced examples. Do not require
site-specific macros, includes, tabs, or a documentation build to understand the
page. Adapt editorial patterns from other documentation without importing its
publishing syntax.

Read the resulting page in order as the intended reader. Check that the normal
path is understandable, prerequisites precede use, examples have interpreted
outcomes, and advanced details do not obscure the main explanation. Compare the
finished claims and examples with their evidence, including caveats and
implementation status. Resolve local links and heading targets and use existing
Markdown/documentation checks where applicable. Execute examples only within
existing authority and available tooling; report any that remain unverified.

Return the changed documents, significant fidelity or navigation corrections,
checks actually performed, and unresolved evidence or scope limits. This skill
does not grant installation, publication, or source-change authority.
