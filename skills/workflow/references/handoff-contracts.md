# PISCT Cross-Repository Handoff Contracts

Use these contracts only when the coordinator envelope explicitly includes more
than one repository or requires a durable transfer to another repository owner.
PISCT assumes no fixed repository family, package layout, integration model,
dependency mechanism, generator, or hosting arrangement. Derive all such facts
from current committed policy, manifests, source, and configured checks.

## Contents

1. Transfer rules
2. Work directive
3. Repository candidate
4. Blocker
5. Integration promotion

## 1. Transfer Rules

- Every write assignment names one owning repository and its exact authorized
  paths. Access through a parent workspace does not transfer ownership.
- A source repository returns an immutable published candidate; it never edits
  another repository's dependency pointer, adapter, generated output, or code.
- An integration repository exists only when current committed evidence says it
  does. Its coordinator selects candidates deliberately and owns only the
  integration artifacts assigned by that evidence.
- Plane state carries lifecycle; Git carries source provenance. A handoff records
  immutable transfer evidence and never becomes a second lifecycle ledger.
- Live assigned roles receive only `{workspace, attempt}`, then call
  `inspect.read` for that exact frozen assignment. The work directive below is
  coordinator-to-coordinator transfer evidence, not a replacement role prompt
  or authority to submit another role's result.
- Use full Git object IDs, exact revisions, exact checks, and exact repository
  identities. A local object alone is not publication evidence.
- Distinguish external command and remote-readback evidence from the plane's
  passive Git observation and recorded attestations. An attestation receipt
  proves the coordinator's recorded answer, not independent external checks.
- Do not include credentials, secrets, transient paths that another actor cannot
  resolve, unbounded logs, or copied source trees.

## 2. Work Directive

When an authorized transfer needs a durable packet, the issuing coordinator
provides one self-contained directive:

```text
PISCT_HANDOFF: WORK_DIRECTIVE
handoff_id: stable unique identifier
workspace: exact coordination workspace
canonical_path: Pxx/Ixx/Sxx/Cxx/Txx
issuer_repository: repository identity and absolute path when shared
issuer_base_sha: full issuer SHA
owning_repository: repository identity and absolute path when shared
owning_base_sha: full owning-repository SHA
authority_remote: remote name, URL, and publication branch

objective:
- one bounded observable outcome

write_scope:
- exact owned files or directories

read_only_context:
- exact external files, revisions, or public contracts needed for evidence

non_goals:
- nearest work that remains outside this assignment

planning_packet:
- exact specification, sequence, and cycle revisions and relevant sections

acceptance:
- observable predicates

commands:
- exact owning-repository checks

publication_boundary: commit-only | publish owning candidate
stop_condition: exact expected result or blocker
```

The recipient validates every mutable fact against its current repository before
authoring the necessary planning or checking out a role. A contradiction or
stale base returns a blocker; it never authorizes silent scope expansion. The
recipient performs its own scoped inspection and planning confirmation. Only
the exact role assignment authorizes the role's work and own submission.

## 3. Repository Candidate

After the owning repository's required reviews, checks, publication, and remote
readback, return:

```text
PISCT_HANDOFF: REPOSITORY_CANDIDATE
handoff_id: stable unique identifier
workspace: exact coordination workspace
canonical_path: Pxx/Ixx/Sxx/Cxx
repository: exact identity
candidate_sha: full immutable reviewed SHA
authority_remote: remote name and URL
publication_branch: exact branch
observed_remote_sha: full readback SHA
candidate_reachable: yes

planning_evidence:
- exact reviewed revisions and relevant sections

task_and_boundary_reviews:
- exact qualified attempts, typed verdicts, and covered Git evidence

verification:
- exact external commands, outcomes, basis, and applicable reused evidence

attestations:
- exact action, target, contract revision, and recorded receipt when applicable

public_or_behavioral_effect:
- exact compatibility and observable effect

integration_requirements:
- none, or evidence-backed adapters, dependency pins, generated outputs, docs,
  or checks owned by the receiving repository

safety:
- applicable repository-wide safety evidence

working_tree: observed state and any preserved unrelated changes
```

The receiving coordinator re-fetches the configured authority and proves the
candidate remains reachable. A later descendant does not replace the immutable
candidate named by the handoff.

## 4. Blocker

Return a blocker only after exhausting safe in-scope evidence and alternatives:

```text
PISCT_HANDOFF: BLOCKER
handoff_id: stable unique identifier
workspace: exact coordination workspace
canonical_path: exact blocked path
owning_repository: exact identity
observed_state: concrete evidence
failed_precondition: one exact requirement
commands_or_artifacts: exact supporting evidence
required_owner: user | repository coordinator | integration coordinator | external system
required_transition: smallest action that can unblock work
preserved_state: branch, worktree, commit, and residue status
```

Routine Git timing, merge method, cleanup, or a preference is not a blocker.
Never turn missing authority for another repository into permission to edit it.

## 5. Integration Promotion

Use this only when current source establishes a separate integration repository
and the integration cycle is explicitly in scope:

```text
PISCT_HANDOFF: INTEGRATION_PROMOTION
handoff_id: stable unique identifier
workspace: exact coordination workspace
canonical_path: exact integration path
integration_repository: exact identity
integration_candidate_sha: full immutable reviewed SHA
observed_remote_sha: full readback SHA

source_candidates:
- repository: immutable candidate SHA and candidate handoff ID

integration_changes:
- exact dependency pins, adapters, generated outputs, docs, tests, or pointer-only

verification:
- exact configured integration commands and outcomes

reviews:
- task review: exact attempt and typed accepted verdict
- holistic review: exact attempt and typed accepted verdict
- advisory findings: exact identities, if any; no implementation authority

publication:
- authority remote, branch, push result, and readback evidence

working_tree: observed state and any preserved unrelated changes
```

An integration promotion is invalid when a source candidate is not fetchable,
the dependency identity differs from its handoff, generated output was
hand-edited, required checks or reviews are missing, or the integration range
contains another repository's implementation.

Integration and promotion criteria belong to the ordinary task and containing
holistic reviews. No separate root-integration profile or delegated subreviewer
is required. A receiving repository must not turn a transfer packet into a
manual plane mutation, generated-plan edit, or alternate lifecycle record.
