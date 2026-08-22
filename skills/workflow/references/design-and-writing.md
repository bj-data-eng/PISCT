# PISCT Design Resolution And Authoritative Writing

Use this reference before a specification when material design decisions are not
already settled, and whenever writing normative PISCT guidance, requirements,
or workflow policy. Design resolution is a bounded input to the specification,
not another persistent planning layer.

## 1. Bounded Design Resolution

A decision is material when different answers would change observable behavior,
public API, compatibility, ownership, dependency direction, state or error
semantics, persistence/protocol shape, migration, or the implementation-cycle
boundary. Do not run this process for naming trivia or choices already determined
by source evidence and repository policy.

For each unresolved material decision:

1. State the decision as one question and name the exact behavior or boundary it
   controls.
2. Gather only the evidence needed to decide it: the user objective and non-goals,
   affected source and callers, existing public contracts, repository precedent,
   repository and component ownership, dependency direction, modeling guidance,
   and test evidence.
3. Form at most three viable alternatives. Do not include an option that violates
   a hard requirement, ownership rule, dependency rule, compatibility constraint,
   the unsafe prohibition, or the immutable coordinator envelope.
4. Compare the remaining alternatives in this order:
   - satisfaction of stated behavior and acceptance criteria;
   - preservation of repository and component ownership, dependency direction,
     and model invariants;
   - consistency with existing public contracts and observed repository precedent;
   - strength of focused test evidence and failure semantics;
   - size of irreversible public commitment and cross-repository coordination;
   - reversibility of later internal implementation changes.
5. Select the highest-ranked alternative automatically. If candidates remain
   tied, choose the one with the narrowest owning boundary and smallest
   irreversible public surface.
6. Ask the user only when at least two tied alternatives produce materially
   different product behavior or public commitments and the available evidence
   cannot establish which behavior is intended. Ask one concise question that
   names the alternatives and their user-visible consequence. Pause only that
   unresolved decision; continue independent evidence gathering when useful.
7. Record the selected outcome, evidence, and rejected material alternatives in
   the specification. One sentence per rejected alternative is sufficient unless
   its rejection defines an important invariant.

The user does not approve routine design stages. A separate specification review
tests whether the recorded design is complete and supported. Do not create a
brainstorm log, preference survey, unbounded alternative catalog, or a second
design document that competes with the specification.

## 2. Specification Handoff

Design resolution is complete only when the specification can state all
applicable behavior, ownership, API/model, state, conversion, error, capability,
test, dependency, artifact, migration, and cross-repository decisions without a
worker inventing one during coding.

If evidence exposes more than one independently releasable initiative, split at a
durable ownership, public-contract, or phase boundary before writing detailed
specification clauses. Do not split merely to reduce line count.

## 3. Classify The Written Artifact

Before writing, classify the artifact:

- **Normative policy:** defines mandatory constraints, authority, and prohibited
  states.
- **Operational procedure:** defines an ordered trigger-to-evidence workflow.
- **Reference:** explains stable concepts, ownership, models, or commands without
  creating a second workflow.

Do not mix these roles silently. A reference may link to a normative policy; it
must not paraphrase that policy into a competing rule set. The artifact itself
must already belong to the coordinator envelope; classification never creates
authority to add it.

## 4. Authoritative Writing Standard

Every normative or operational document must make these facts objective:

1. **Authority:** name the single owning artifact and its precedence relative to
   local product facts and higher-priority instructions.
2. **Audience and trigger:** state who acts and the observable condition that makes
   the rule applicable.
3. **Scope and non-scope:** name affected repositories, artifacts, code, or commit
   ranges and the nearest excluded work.
4. **Required transition:** state the action or resulting state. Use direct verbs;
   avoid “consider,” “usually,” “appropriate,” or “best” unless a measurable
   decision rule follows.
5. **Prohibition:** state forbidden states only where they close a real ambiguity.
6. **Evidence:** name the command, artifact, comparison, or observable predicate
   that proves the rule was satisfied.
7. **Stop or blocker:** state when work advances, retries, returns to an earlier
   gate, or needs undelegated user authority.
8. **Ownership of exceptions:** either define a narrow explicit exception and its
   evidence, or state that no exception exists. Do not imply discretionary waiver.

Define each specialized term once and use it consistently. Distinguish normative
rules from examples. Examples and counterexamples must be small, labeled as such,
and unable to override the rule they illustrate.

Prefer tables for repeated exact mappings and numbered lists for stateful
procedures. Use prose for rationale only when it changes how a rule is applied.
Keep commands executable and stable; use placeholders only when the document
defines how to resolve them.

## 5. Authority And Reference Discipline

- One artifact owns each rule. Other documents link to it; they do not restate it
  with slightly different wording.
- The skill owns workflow and stable engineering invariants. Committed repository
  policy and source own mutable product facts such as component inventory,
  dependency maps, paths, features, and configured commands.
- Do not create or update a copied policy, mirror, synchronization mechanism, or
  enforcement artifact unless it is inside the immutable coordinator envelope.
- Planning references remain one hop deep. A required decision cannot be hidden
  behind a chain of documents.

## 6. Deterministic Writing Checks

Before committing or publishing authoritative guidance, requirements, workflow,
reference, handoff, or other repository-owned documentation:

1. normalize UTF-8 text to LF endings, remove trailing whitespace, and retain
   exactly one final newline;
2. scan for unresolved unfinished-work or question markers, template brackets,
   missing links, or example values presented as final facts;
3. check every named path, command, package or component, phase, and authority against current
   source;
4. inspect the complete changed-artifact inventory and diff against the immutable
   coordinator envelope and the single-authority rules above;
5. record the exact checks and observable predicates that passed.

Do not dispatch an independent reviewer for these repository documents.
Structured project, initiative, sequence, cycle, and task documents live in the
coordination plane and receive their path-selected planning review under
`canonical-gate.md`. A repository document changed inside an implementation
range is reviewed as part of that range. Any material edit requires rerunning the
applicable deterministic checks.
