# PISCT Design Resolution And Authoritative Writing

Use this reference when material design decisions remain unsettled before a
specification, or when writing normative PISCT guidance, requirements, or
workflow policy. Design resolution feeds the specification; it is not another
planning layer.

## Resolve Material Decisions

A decision is material when its alternatives change observable behavior, public
API or compatibility, ownership, dependency direction, state/error semantics,
persistence or protocol shape, migration, or cycle boundaries. Skip naming
trivia and choices already settled by source or repository policy.

For each material decision:

1. State one question and the behavior or boundary it controls.
2. Gather only decisive evidence: objective and non-goals, affected source and
   callers, public contracts, repository precedent, ownership and dependency
   direction, model guidance, and tests.
3. Compare at most three viable alternatives. Reject any that violates scope,
   ownership, dependency, compatibility, safety, or the coordinator envelope.
4. Rank survivors by required behavior, ownership and model invariants, existing
   contracts, testability and failure semantics, irreversible public surface and
   coordination cost, then internal reversibility.
5. Select the highest-ranked alternative. Break a tie with the narrowest owner
   and smallest irreversible public surface.
6. Ask one bounded user question only when tied choices still produce materially
   different product behavior or public commitments and evidence cannot establish
   intent. Continue independent work where possible.
7. Record the outcome, evidence, and each material rejection compactly in the
   specification.

Do not create brainstorm logs, preference surveys, unbounded alternative lists,
or competing design documents. Specification review—not routine user approval—
tests whether the decision is complete and supported.

Design is ready for specification only when applicable behavior, ownership,
API/model, state, conversion, error, capability, test, dependency, artifact,
migration, and cross-repository choices require no worker invention. Split
independently releasable initiatives only at durable ownership, public-contract,
or phase boundaries.

## Write The Authoritative Artifact

Classify the artifact before writing:

| Class | Purpose |
| --- | --- |
| Normative policy | Mandatory authority, constraints, and prohibited states. |
| Operational procedure | Ordered trigger-to-evidence transition. |
| Reference | Stable concepts, ownership, models, or commands without a second workflow. |

Classification does not authorize a new artifact. A reference may link to
policy but must not paraphrase it into competing authority.

Every normative or operational artifact states these objective fields:

| Field | Requirement |
| --- | --- |
| Authority | One owner and precedence relative to product facts and higher instructions. |
| Audience and trigger | Actor and observable applicability condition. |
| Scope | Included repositories/artifacts/ranges and nearest excluded work. |
| Transition | Required action or resulting state in direct language. |
| Prohibition | Only forbidden states needed to close a real ambiguity. |
| Evidence | Command, artifact, comparison, or observable pass predicate. |
| Stop condition | Advance, retry, return, blocker, or need for undelegated authority. |
| Exceptions | Narrow owner and evidence, or an explicit statement that none exist. |

Define specialized terms once. Separate requirements from labeled examples.
Prefer tables for repeated mappings, numbered lists for stateful procedures, and
prose rationale only when it changes application. Keep commands executable and
resolve placeholders explicitly.

## Authority Discipline

- One artifact owns each rule; others link without restatement.
- Skills own workflow and stable engineering invariants. Committed repository
  policy and source own mutable product inventory, paths, features, and commands.
- Do not create copied policy, mirrors, synchronization, or enforcement unless
  explicitly authorized.
- Planning references remain one hop deep; no required decision hides behind a
  reference chain.

## Deterministic Checks

Before committing or publishing authoritative text:

1. require UTF-8, LF endings, no trailing whitespace, and one final newline;
2. reject unresolved work/question markers, template placeholders, broken links,
   and example values presented as facts;
3. verify every named path, command, component, phase, and authority against
   current source;
4. inspect the complete changed-artifact inventory and diff against the envelope
   and single-owner rules;
5. record the checks and observable predicates that passed.

Do not dispatch a reviewer for ordinary repository documentation. Plane planning
documents receive their path-selected planning review; documentation inside an
implementation range is reviewed with that range. Rerun applicable deterministic
checks after every material edit.
