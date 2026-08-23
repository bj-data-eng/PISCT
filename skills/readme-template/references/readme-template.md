# Root README Portal Template

This reference owns the minimal root-README schema and its four companion
document roles. Headings may vary; semantic completeness and repository truth
take precedence over fixed wording.

## Resolve Sources Before Writing

Derive every claim from current committed evidence. Prefer the source that owns
the fact:

| Fact | Evidence |
| --- | --- |
| Identity, version, compatibility, package shape | Manifests and package metadata |
| Audience, value, status, limitations, non-goals | Existing documentation, public entry points, tests, and committed policy |
| Shortest start and expected result | Tracked examples, tests, executable targets, task configuration, and source-backed CLI help |
| Support, contribution, security, maintenance, license | Existing stewardship files and source-backed repository links |

Committed instructions constrain the work but are not adoption copy. When
authoritative sources conflict, report their exact paths and stop on the affected
claim. Omit unsupported optional content; never convert absence into policy.

## Select The First-Success Proof

Use exactly one shortest action that demonstrates the repository's primary
value. State its observable expected result and link deeper setup to the getting
started document.

| Repository type | Suitable proof |
| --- | --- |
| Library or SDK | Minimal import, call, or smallest authoritative test/example |
| CLI | Supported invocation with a bounded output or created artifact |
| Service or application | Supported local start or focused smoke check with a visible response |
| Plugin or integration | Verified discovery, registration, or smallest host interaction |
| Data, specification, or documentation | Authoritative validation, render, query, or canonical artifact location |
| Workspace or monorepo | One supported top-level action that proves the integrated entry point; route component detail onward |

Do not substitute installation alone for success. Do not run a command that may
fetch, install, publish, contact a production system, or remain running. If no
safe, source-backed proof exists, state that limitation and fail the start-proof
check rather than inventing one.

## Root README Contract

Keep the root `README.md` to these four content groups:

1. **Project identity.** Name the project and state what it is, who it serves,
   the value it provides, current status, and material limitations. Include a
   logo or evidence-bearing badge only when an owned asset or authoritative
   target already exists; omit decorative badges.
2. **Start.** Present one copyable action or minimal example, its expected result,
   and a relative link to the full getting-started guide. Keep prerequisites and
   troubleshooting out of the portal.
3. **Documentation map.** Link exactly one document for each role: getting
   started, how-to, reference, and explanation. Use established equivalent paths
   when an existing document clearly owns a role; otherwise use the default
   paths below.
4. **Stewardship links.** Link existing support, contribution, security,
   maintenance, and license sources when they apply. Omit an absent source; do
   not create or imply its policy.

Exclude manual tables of contents, exhaustive API or configuration material,
roadmaps, changelogs, FAQ dumps, repeated setup paths, and unsupported claims.

## Companion Document Contracts

| Role | Default path | Required content |
| --- | --- | --- |
| Guided first success | `docs/getting-started.md` | Outcome, prerequisites, ordered steps, observable verification, and the next useful link. |
| Goal-oriented procedures | `docs/how-to.md` | Distinct user goals with preconditions, actions, and verification; assume the reader already completed first success. |
| Neutral facts | `docs/reference.md` | Source-derived interfaces, commands, configuration, data shapes, compatibility, or repository structure without tutorial narrative. |
| Concepts and rationale | `docs/explanation.md` | Architecture, concepts, decisions, tradeoffs, limitations, and non-goals without step-by-step procedures. |

One existing document may own one category when its purpose is clear and its
link remains stable. Do not point multiple categories to one catch-all document.
Do not rename an established equivalent merely to match the defaults.

If evidence proves a category has no applicable content, its authorized
companion document contains a title, a concise not-applicable rationale, and a
relative link to the repository source that proves the rationale. The root map
labels the category as not applicable. Never use an empty page, unresolved task
marker, placeholder text, or speculative future content.

## Normalize Without Losing Content

Classify existing root-README material by the four roles before editing. Keep
identity, the shortest start, navigation, and stewardship links in the root.
Move detailed tutorials, procedures, neutral catalogs, and conceptual material
only when the applicable mutation mode authorizes their destination. Preserve
project-specific facts, cautions, and attribution; deduplicate only after the
surviving owner is clear.

For an existing README without pack authority, reuse established companions.
If a required category has no owning document, report the missing category and
do not create it, relocate content into a new file, or claim full conformance.

## Semantic Check

Check content rather than exact headings:

- the root remains a concise portal with all four permitted groups;
- identity, value, audience, status, limitations, and expected result have
  repository evidence;
- the start action is the shortest safe proof and every command is
  source-supported;
- all repository-relative links resolve with exact path and case;
- each companion has one role, sufficient source-backed content, or a proven
  not-applicable rationale;
- stewardship links resolve to existing authority and create no new policy;
- unique existing material is preserved or moved to an authorized owner; and
- files use valid Markdown, LF endings, no trailing whitespace, one final
  newline, and no unresolved placeholders.

In `check` mode, return pass/fail per item with exact paths and evidence. Never
repair a failure. In mutating modes, re-run the full check after edits and report
any unresolved blocker.
