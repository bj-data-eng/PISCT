# Skill Maintenance

Use for authorized changes to the PISCT source bundle. Read available platform
skill-creator guidance, including its metadata instructions when needed. Source
edits do not install skills, models, native executables, or workspace registrations.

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
| `$pisct:coordination` | Standalone coordination and adaptive delegation. |
| `$pisct:plane-coordination` | Explicit plane operations and coordinator phase gates. |
| `$pisct:plane-protocols` | Exact assigned-role retrieval, authority, evidence, typed submission/return, and recovery. |
| `../../plane-protocols/references/role-bindings.md` | Single plane role/discipline/model/effort mapping. |
| `$pisct:invariants` | Shared engineering constraints. |
| `$pisct:design-and-writing` | Material design resolution and authoritative writing. |
| Focused worker/reviewer skills | Standalone execution discipline and role rubrics, without transport or lifecycle prerequisites. |
| `review-protocol.md` | Shared independent review evidence, findings, and neutral conclusions. |
| `$pisct:rust-modeling`, `$pisct:testing`, `$pisct:debugging` | Self-contained technical discipline; callers retain execution authority. |
| `$pisct:process` | Sole direct-versus-supervised invocation policy and bounded subprocess cleanup. |
| `$pisct:git-commits` | Commit syntax, semantic message checks, and validation workflow. |
| `$pisct:versioning`, `$pisct:clippy` | Version and lint-policy discipline; caller selects timing and report destination. |
| `$pisct:agents-template`, `$pisct:readme-template` | Repository authority discovery versus human adoption/documentation navigation. |
| `$pisct:attribution` | Source-backed NOTICE.md and licenses/ material within the caller's inventory and acquisition scope. |

The table identifies ownership, not a preload list. Load only the owner being
changed and its affected consumers. Plane-only requirements must not become
conditional transport branches inside standalone disciplines. Shared resources
are loaded directly without invoking their containing coordinator. No forwarding
aliases or copies of a removed owner's guidance.

## Edit, Validate, And Trace

1. Edit canonical owners and current callers together. Keep historical audit
   records historical. Preserve interface metadata consistent with the actual
   invocation; an assigned-role example starts at the adapter, a standalone
   example at its discipline.
2. Run platform skill validation and structured plugin/configuration checks.
   Verify direct skill/reference resolution, conditional loading, and absence of
   duplicate decision owners or forwarding-only routes. Do not recreate a source-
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

Testing selected plane routes requires the source CLI against isolated registries
and workspaces or explicit fixtures, not a live production assignment. Never substitute retired commands,
claim plane-enforced command/toolchain freshness, or repair a frozen legacy
prose parser to match new wording. Missing required validation tools remain
reported limitations, not installation authority.

Run authorized commands through `$pisct:process`; close owned sessions. Use
`$pisct:git-commits` for proposed/readback validation of authorized logical
commits. Report changed owners, structural outcomes, independent behaviors,
measurements, preserved decisions, and unresolved limitations separately.
