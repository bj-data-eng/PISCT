# Skill Maintenance

Use for authorized changes to the PISCT source bundle. Read available platform
skill-creator guidance, including its metadata instructions when needed. Source
edits do not install skills, models, native executables, or workspace registrations.

## Repository Independence

Skills must contain no repository-specific instructions or descriptions. This
applies to entrypoints, references, templates, examples, and interface metadata.
Do not embed any repository's identity, architecture, component inventory, paths,
local policies, or verification gates, including those of the repository that
develops PISCT. Obtain such facts and requirements from the
target repository's current instructions and source when performing the task.

PISCT as a plugin is distinct from its development repository. Guidance for using
the plugin's skills, CLI, ledger, and other capabilities is allowed. Reusable
engineering guidance and clearly illustrative examples must not assume that the
target repository is PISCT or has adopted PISCT's repository policies.

This skill-maintenance reference is the sole exception: it may contain
repository-specific guidance only where necessary to maintain the skill bundle.
Keep that guidance scoped to maintenance; do not export it into other skills or
use this exception to house unrelated repository policy.

## Bound The Change

| Change | Evidence |
| --- | --- |
| Behavioral: trigger, authority, decision, action, blocker, or verdict changes | Structural checks and independent forward-testing of affected behavior. |
| Structural: add, remove, split, or reroute a resource | Structural checks and independent forward-testing of affected routes. |
| Editorial: wording without changed decisions | Structural checks and proportionate review. |

Treat uncertainty as behavioral. Review cadence follows the caller's selected
delivery authority; do not invent additional roles. Independent behavioral tests
do not replace a required review, and authors do not provide their own independent
acceptance. Keep ordinary documentation review proportional to its actual risk.

Before editing, identify the deficient decision/route, expected observable result,
invariants to preserve, canonical owner, and distinguishing evidence. Test real
requests and raw artifacts rather than checking that prose contains the desired
words. Do not introduce scripts, mirrors, registries, or artifact classes outside
the authorized scope.

## Canonical Owners

| Owner | Responsibility |
| --- | --- |
| `pisct:coordination` | Coordination and adaptive delegation. |
| `pisct:worker-brief` | The content of a brief for a subagent or another session, written from the current skill and guide text. |
| `pisct:thread-capacity-recovery` | Capability-aware subagent capacity recovery and bounded retries. |
| `pisct:planning` | Explicitly requested plan authoring and saving to an authorized destination. |
| `pisct:invariants` | Shared engineering constraints. |
| `pisct:design-and-writing` | Material design resolution and authoritative writing. |
| `pisct:documentation-writing` | Reader-facing handwritten technical narrative and examples; preserves technical authority and existing page roles. |
| Focused worker/reviewer skills | Execution discipline and review rubrics. |
| `review-protocol.md` | Shared independent review evidence, findings, and neutral conclusions. |
| `pisct:rust-modeling`, `pisct:testing`, `pisct:debugging` | Self-contained technical discipline; callers retain execution authority. |
| `pisct:process` | Sole direct-versus-supervised invocation policy and bounded subprocess cleanup. |
| `pisct:git-commits` | Commit syntax, semantic message checks, and validation workflow. |
| `pisct:versioning`, `pisct:clippy` | Version and lint-policy discipline; caller selects timing and report destination. |
| `pisct:agents-template`, `pisct:readme-template` | Repository authority discovery versus human adoption/documentation navigation. |
| `pisct:tracking` | Issue tracker, label, closure, and review-record discipline; the target repository's guide owns its tracker and label dimensions. |
| `pisct:pull-requests` | The branch, readiness, landing, readback, and recovery convention for pull requests, including the unlanded-branch exception to history rewriting; a repository's guide records only what differs. |
| `pisct:repository-setup` | GitHub settings, the default-branch ruleset, the hygiene workflow, and tracker labels that the pull-request and tracking conventions assume. |
| `pisct:pause-resume` | Local pause handoffs and reconciliation on resume. |
| `public-text.md` | Rules for text others read: no owner details, no tool attribution or local paths, no emphasis words, tracked files that describe the product as it is, minimal provenance, and commit hashes only once landed. |
| `one-of-each.md` | The prose rule for every text an agent writes: one of each structure in a sentence. |
| `issue-template.md` | The sections of an issue body and the content of each, for `pisct:tracking`. |
| `working-material.md` | Scratch, captured output, build-cache retention, and cleanup, shared by coordination, pull requests, and pause/resume. |
| `pisct:attribution` | Source-backed NOTICE.md and licenses/ material within the caller's inventory and acquisition scope. |
| `pisct:asd-ste100`, `pisct:plain-language`, `pisct:de-ai` | Writing styles copied from writing-skills, as `NOTICE.md` records. Their text stays identical to the recorded upstream commit, except for the changes that `NOTICE.md` lists. |
| `pisct:pragmatic-rust`, `pisct:pragmatic-typescript` | Adapted language guideline indexes cited by rule ID; repository policy takes precedence. |

The table identifies ownership, not a preload list. Load only the owner being
changed and its affected consumers. Shared resources are loaded directly without
invoking their containing coordinator. No forwarding aliases or copies of removed
guidance.

## Edit, Validate, And Trace

1. Edit canonical owners and current callers together. Keep skills focused on
   current instructions; omit change histories and explanations of superseded
   behavior. Keep interface metadata and examples consistent with invocation.
2. Run platform skill validation and structured plugin/configuration checks.
   Verify direct skill/reference resolution, conditional loading, and absence of
   repository-specific instructions outside the maintenance exception, duplicate
   decision owners, or forwarding-only routes. Do not recreate a source-
   text behavior checker. Source presence is not proof of callable capability.
3. For behavioral/structural changes, give a fresh independent evaluator realistic
   user requests, the affected source skills, and necessary raw fixtures. Do not
   include the intended answer or author's conclusion. Permit instruction reads;
   constrain actual actions to the isolated fixture and its task authority.
4. Observe which instructions it loaded, decisions made, evidence produced, and
   side effects attempted. Exercise neighboring authority, safety, missing-tool,
   cleanup, and failure cases. Correct the owning guidance only from demonstrated
   failures, then rerun affected cases without weakening the expected contract.
5. When measuring load costs, distinguish discovery metadata, per-agent required
   and conditional resources, substantive references, redundant rereads, and
   dynamic evidence. Do not count a parent coordinator's context in a clean child
   or report words/bytes as exact tokens.

Test selected CLI routes against isolated registries and workspaces or explicit
fixtures, not live user data. Validate against current command behavior. Missing
required validation tools remain reported limitations, not installation authority.

Run authorized commands through `pisct:process`; close owned sessions. Use
`pisct:git-commits` for proposed/readback validation of authorized logical
commits. Report changed owners, structural outcomes, independent behaviors,
measurements, preserved decisions, and unresolved limitations separately.
