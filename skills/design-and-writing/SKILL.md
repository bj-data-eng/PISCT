---
name: design-and-writing
description: Resolve material software-design decisions and create authoritative engineering guidance, requirements, or workflow policy. Use for evidence-backed design selection or normative, operational, and reference writing; ordinary user-directed design discussion remains welcome.
---

# PISCT Design Resolution And Authoritative Writing

The caller owns authorization, scope, the artifact to create or edit, review
cadence, commits, and publication. Resolve design decisions and write guidance
within that scope.

For reader-facing explanations and task guides, use
`$pisct:documentation-writing` for narrative and examples while retaining this
skill's authority and evidence requirements.

## Resolve Material Decisions

A decision is material when its alternatives change observable behavior, public
API or compatibility, ownership, dependency direction, state or error semantics,
persistence or protocol shape, migration, or delivery boundaries. Skip naming
trivia and choices already settled by current source or repository policy.

When producing an authoritative resolution, for each material decision:

1. State one question and the behavior or boundary it controls.
2. Gather only decisive evidence: objective and non-goals, affected source and
   callers, public contracts, repository precedent, ownership and dependency
   direction, relevant model guidance, and tests.
3. Compare at most three viable alternatives. Reject any that violates scope,
   ownership, dependency, compatibility, safety, or the caller's authorization.
4. Rank survivors by required behavior, ownership and model invariants, existing
   contracts, testability and failure semantics, irreversible public surface and
   coordination cost, then internal reversibility.
5. Select the highest-ranked alternative. Break a tie with the narrowest owner
   and smallest irreversible public surface.
6. Ask a bounded user question when tied choices still produce materially
   different product behavior or public commitments and evidence cannot establish
   intent. Continue independent in-scope work where possible.
7. Record the outcome, decisive evidence, and material rejections compactly in
   the caller-authorized artifact.

Do not create unrequested durable brainstorm logs, preference surveys, unbounded
alternative lists, or competing sources of authority. This does not restrict
ordinary user-directed design conversation or brainstorming: when the user asks
to explore, compare, or discuss options, do so directly and preserve their chosen
decision point. Routine approval is unnecessary unless intent is unresolved or
the next action requires additional authority.

Before implementation relies on the result, ensure applicable behavior,
ownership, API or model, state, conversion, error, capability, test, dependency,
artifact, migration, and cross-repository choices require no implementer
invention. Split independently releasable work only at durable ownership,
public-contract, or phase boundaries.

## Write The Authoritative Artifact

Classify the artifact before writing:

| Class | Purpose |
| --- | --- |
| Normative policy | Mandatory authority, constraints, and prohibited states. |
| Operational procedure | Ordered trigger-to-evidence transition. |
| Reference | Stable concepts, ownership, models, or commands without a second workflow. |

Classification grants no artifact authority. A reference may link to policy but
must not paraphrase it into competing authority.

For every normative or operational artifact, make these objective fields
explicit:

| Field | Requirement |
| --- | --- |
| Authority | One owner and precedence relative to product facts and higher instructions. |
| Audience and trigger | Actor and observable applicability condition. |
| Scope | Included repositories, artifacts, or ranges and nearest excluded work. |
| Transition | Required action or resulting state in direct language. |
| Prohibition | Only forbidden states needed to close a real ambiguity. |
| Evidence | Command, artifact, comparison, or observable pass predicate. |
| Stop condition | Advance, retry, return, blocker, or need for additional authority. |
| Exceptions | Narrow owner and evidence, or an explicit statement that none exist. |

Define specialized terms once and label examples separately from requirements.
Prefer tables for repeated mappings, numbered lists for stateful procedures, and
rationale only when it changes application. Keep commands executable and resolve
placeholders explicitly.

## Authority Discipline

- One artifact owns each rule; others link without restatement.
- Skills own stable operating and engineering guidance. Committed repository
  policy and source own mutable product inventory, paths, features, and commands.
- Do not create copied policy, mirrors, synchronization, or enforcement unless
  explicitly authorized.
- Keep required decisions directly discoverable; do not hide them behind chains
  of forwarding references.

## Deterministic Checks

Before the caller's handoff, commit, publication, or other completion boundary:

1. require UTF-8, LF endings, no trailing whitespace, and one final newline;
2. reject unresolved work or question markers, template placeholders, broken
   links, and example values presented as facts;
3. verify every named path, command, component, phase, and authority against
   current source;
4. inspect the complete changed-artifact inventory and diff against the
   authorized envelope and single-owner rules;
5. record the checks and observable predicates that passed.

Rerun applicable deterministic checks after every material edit. This skill
neither requires nor suppresses a review: use only the review cadence owned by
the caller, repository policy, or governing delivery workflow.
