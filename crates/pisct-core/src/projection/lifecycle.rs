use std::collections::{BTreeMap, BTreeSet};

use pisct_state_machine::Value;
use serde::{Deserialize, Serialize};

use crate::{
    ActionKind, AssignmentEvidence, CandidateDisposition, CandidateReference, CompletionReference,
    CoreError, EffectAssignment, EffectAttemptNumber, EffectCheckout, EffectRecord, ErrorKind,
    ExecutionReference, FindingResolution, LifecycleProjection, Phase, PlanningPath, ProjectEpoch,
    ProjectKey, ProjectPlanning, RepositoryKey, Result, RoleAssignment, RoleAttemptPath,
    RoleAttemptRecord,
    codec::Relation,
    lifecycle::{
        BasisObservation, CompatibilityExecutionIdentity, CompletionPayload, CompletionRecord,
        ExecutionAssignment, ExecutionRecord, LifecycleBasisAuthority, LifecycleBasisState,
        LifecycleState, PersistedCompletion, PersistedExecution,
    },
    persistence::{DocumentEncoder, PreparedDocument},
    repository::RepositoryLedger,
    state::{AuthoritativeFact, DocumentReference, DomainState},
};

use super::common::{
    conflict, corrupt, document_reference, finding_number, insert_unique, next_project_epoch,
    project_epoch, project_key, project_revision, resolve_document, role_attempt, unsigned,
    workspace_value,
};

const LIFECYCLE_BASIS_DOCUMENT: &str = "pisct.core.v3.lifecycle_basis";
const EXECUTION_DOCUMENT: &str = "pisct.core.v3.execution";
const COMPLETION_DOCUMENT: &str = "pisct.core.v3.completion";
const FINDING_RESOLUTION_DOCUMENT: &str = "pisct.core.v3.finding_resolution";
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum LifecycleBasisProducer {
    Initial,
    Completion(CompletionReference),
    Planning(CandidateReference),
    /// A destructive-rewrite checkpoint preserving basis history after the
    /// exact role, effect, or planning producer was purged. It deliberately
    /// carries no planning identity, so a released path can be reused.
    Checkpoint {
        project_revision: crate::ProjectRevision,
        draft_revision: crate::DraftRevision,
        previous: Box<LifecycleBasisAuthority>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedLifecycleBasisRevision {
    state: LifecycleBasisState,
    producer: LifecycleBasisProducer,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedFindingResolution {
    resolution: FindingResolution,
    bound_in: crate::ProjectRevision,
}

#[cfg(test)]
pub(crate) fn encode_role_outcome_document(
    submission: &crate::RoleSubmission,
    basis_after: Option<&BasisObservation>,
) -> Result<Value> {
    crate::codec::canonical_json(
        COMPLETION_DOCUMENT,
        &PersistedCompletion::from_role(submission, basis_after),
    )
}

#[cfg(test)]
pub(crate) fn encode_initial_lifecycle_basis_document(
    authority: LifecycleBasisAuthority,
) -> Result<Value> {
    crate::codec::canonical_json(
        LIFECYCLE_BASIS_DOCUMENT,
        &PersistedLifecycleBasisRevision {
            state: LifecycleBasisState::Current(authority),
            producer: LifecycleBasisProducer::Initial,
        },
    )
}

#[cfg(test)]
pub(crate) fn encode_finding_resolution_document(
    resolution: FindingResolution,
    bound_in: crate::ProjectRevision,
) -> Result<Value> {
    crate::codec::canonical_json(
        FINDING_RESOLUTION_DOCUMENT,
        &PersistedFindingResolution {
            resolution,
            bound_in,
        },
    )
}

type ExecutionRow = (ExecutionRecord, DocumentReference, AuthoritativeFact);
type CompletionRow = (CompletionRecord, DocumentReference, AuthoritativeFact);
type ResolutionRow = (
    FindingResolution,
    crate::ProjectRevision,
    ProjectEpoch,
    DocumentReference,
    AuthoritativeFact,
);

type LifecycleBasisHistoryRow = (
    LifecycleBasisState,
    LifecycleBasisProducer,
    ProjectEpoch,
    DocumentReference,
    AuthoritativeFact,
);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct DecodedLifecycleRows {
    pub(super) basis_current: BTreeMap<ProjectKey, (u64, ProjectEpoch, AuthoritativeFact)>,
    pub(super) basis_history: BTreeMap<(ProjectKey, u64), LifecycleBasisHistoryRow>,
    pub(super) executions: BTreeMap<ExecutionReference, ExecutionRow>,
    pub(super) completions: BTreeMap<CompletionReference, CompletionRow>,
    pub(super) resolutions: BTreeMap<(ProjectKey, crate::FindingReference), ResolutionRow>,
    /// Source-plane transitions produced by confirmed planning rather than a
    /// terminal lifecycle owner. Rebuild binds these to immutable confirmed
    /// candidate source selections.
    pub(super) planning_reconciliations:
        BTreeMap<(ProjectKey, u64), (CandidateReference, LifecycleBasisAuthority)>,
}

/// Canonically decoded lifecycle rows for one immutable state and epoch policy.
/// The borrow prevents reuse across a state mutation; proposed and committed
/// authority must each construct and validate their own stage.
pub(crate) struct DecodedLifecycle<'state> {
    domain: &'state DomainState,
    proposed_project: Option<&'state ProjectKey>,
    rows: DecodedLifecycleRows,
}

impl<'state> DecodedLifecycle<'state> {
    pub(crate) fn new(domain: &'state DomainState) -> Result<Self> {
        Ok(Self {
            domain,
            proposed_project: None,
            rows: decode_lifecycle_rows(domain)?,
        })
    }

    pub(super) fn for_proposal(
        domain: &'state DomainState,
        project: &'state ProjectKey,
    ) -> Result<Self> {
        Ok(Self {
            domain,
            proposed_project: Some(project),
            rows: decode_lifecycle_rows_with_epoch_policy(domain, Some(project))?,
        })
    }

    pub(super) fn rows(&self) -> &DecodedLifecycleRows {
        &self.rows
    }

    pub(crate) fn rebuild_planning(&self) -> Result<BTreeMap<ProjectKey, ProjectPlanning>> {
        super::planning::rebuild_from_lifecycle(self.domain, &self.rows, self.proposed_project)
    }

    pub(crate) fn rebuild_lifecycle(
        &self,
        projects: &BTreeMap<ProjectKey, ProjectPlanning>,
    ) -> Result<BTreeMap<ProjectKey, LifecycleState>> {
        rebuild_lifecycle_from_rows(self.domain, &self.rows, projects, self.proposed_project)
    }

    pub(crate) fn completion_references(&self) -> Result<CompatibilityCompletionReferences> {
        completion_references_from_rows(&self.rows)
    }

    pub(crate) fn validate_basis_history_sources(
        &self,
        repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    ) -> Result<()> {
        validate_basis_history_sources_from_rows(&self.rows, repositories)
    }
}

/// Provider-neutral completion identities indexed by the compatibility
/// role/effect keys retained at the public API boundary.
pub(crate) struct CompatibilityCompletionReferences {
    roles: BTreeMap<(ProjectKey, RoleAttemptPath), CompletionReference>,
    effects: BTreeMap<(ProjectKey, EffectCheckout), CompletionReference>,
}

impl CompatibilityCompletionReferences {
    pub(crate) fn role(
        &self,
        key: &ProjectKey,
        attempt: RoleAttemptPath,
    ) -> Option<&CompletionReference> {
        self.roles.get(&(key.clone(), attempt))
    }

    pub(crate) fn effect(
        &self,
        key: &ProjectKey,
        checkout: EffectCheckout,
    ) -> Option<&CompletionReference> {
        self.effects.get(&(key.clone(), checkout))
    }
}

pub(crate) fn compatibility_completion_references(
    domain: &DomainState,
) -> Result<CompatibilityCompletionReferences> {
    let rows = decode_lifecycle_rows(domain)?;
    completion_references_from_rows(&rows)
}

fn completion_references_from_rows(
    rows: &DecodedLifecycleRows,
) -> Result<CompatibilityCompletionReferences> {
    let mut roles = BTreeMap::new();
    let mut effects = BTreeMap::new();
    for (reference, (record, _, _)) in &rows.executions {
        let completion = CompletionReference::new(reference.clone());
        match record.assignment() {
            ExecutionAssignment::Role(assignment) => {
                if roles
                    .insert(
                        (reference.project().clone(), assignment.attempt()),
                        completion,
                    )
                    .is_some()
                {
                    return Err(corrupt("multiple executions claim one role attempt"));
                }
            }
            ExecutionAssignment::ManagedEffect(assignment) => {
                if effects
                    .insert(
                        (reference.project().clone(), assignment.checkout()),
                        completion,
                    )
                    .is_some()
                {
                    return Err(corrupt("multiple executions claim one effect checkout"));
                }
            }
            ExecutionAssignment::Attestation(_) => {}
        }
    }
    Ok(CompatibilityCompletionReferences { roles, effects })
}

/// Exact normalized lifecycle authority reconstructed beside planning.
pub(crate) fn rebuild_lifecycle(
    domain: &DomainState,
    projects: &BTreeMap<ProjectKey, ProjectPlanning>,
) -> Result<BTreeMap<ProjectKey, LifecycleState>> {
    DecodedLifecycle::new(domain)?.rebuild_lifecycle(projects)
}

fn rebuild_lifecycle_from_rows(
    domain: &DomainState,
    rows: &DecodedLifecycleRows,
    projects: &BTreeMap<ProjectKey, ProjectPlanning>,
    proposed_project: Option<&ProjectKey>,
) -> Result<BTreeMap<ProjectKey, LifecycleState>> {
    let planning_rows = super::planning::decode_rows_with_epoch_policy(
        domain,
        proposed_project.is_none(),
        proposed_project,
    )?;
    validate_planning_reconciliations(rows, projects)?;
    validate_resolution_bindings(rows, &planning_rows, projects)?;
    let mut rebuilt = BTreeMap::new();
    for key in projects.keys() {
        let state = lifecycle_state_for(domain, rows, key)?;
        rebuilt.insert(key.clone(), state);
    }
    for key in lifecycle_project_keys(rows) {
        if !projects.contains_key(&key) {
            return Err(corrupt(format!(
                "lifecycle authority exists for missing project `{}/{}`",
                key.workspace(),
                key.project()
            )));
        }
    }
    Ok(rebuilt)
}

pub(super) fn lifecycle_state_for(
    domain: &DomainState,
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
) -> Result<LifecycleState> {
    let projection = lifecycle_projection_for(domain, rows, key)?;
    // Storage replay must bind authoritative execution epochs before
    // validating cross-provider chronology. Public projections lack that
    // private ordering metadata and use their constructor's compatibility
    // validation instead.
    let mut state = LifecycleState::from_projection_unchecked(&projection)?;
    for (reference, (execution, _, _)) in rows
        .executions
        .iter()
        .filter(|(reference, _)| reference.project() == key)
    {
        let identity = match execution.assignment() {
            ExecutionAssignment::Role(assignment) => {
                Some(CompatibilityExecutionIdentity::Role(assignment.attempt()))
            }
            ExecutionAssignment::ManagedEffect(assignment) => Some(
                CompatibilityExecutionIdentity::ManagedEffect(assignment.checkout()),
            ),
            ExecutionAssignment::Attestation(assignment) => {
                let completion_reference = CompletionReference::new(reference.clone());
                let completion = rows
                    .completions
                    .get(&completion_reference)
                    .map(|(record, _, _)| record)
                    .ok_or_else(|| corrupt("attestation execution has no atomic completion"))?;
                let CompletionPayload::Attestation(receipt) = completion.payload() else {
                    return Err(corrupt(
                        "attestation execution has a different completion payload",
                    ));
                };
                state.insert_attestation(
                    reference.clone(),
                    crate::lifecycle::AttestationRecord::new(
                        assignment.clone(),
                        receipt.clone(),
                        completion.basis_after().cloned(),
                    )?,
                )?;
                None
            }
        };
        if let Some(identity) = identity {
            state.bind_execution_reference(identity, reference.clone())?;
        }
    }
    for ((resolution_key, finding), (_, bound_in, _, _, _)) in &rows.resolutions {
        if resolution_key == key {
            state.bind_resolution_revision(*finding, *bound_in)?;
        }
    }
    state.validate_history(domain.limits())?;
    if state.to_projection(domain.limits())? != projection {
        return Err(corrupt("lifecycle storage projection is not canonical"));
    }
    Ok(state)
}

#[cfg(test)]
pub(crate) fn rebuild_lifecycle_state_for_test(
    domain: &DomainState,
    key: &ProjectKey,
) -> Result<LifecycleState> {
    let rows = decode_lifecycle_rows(domain)?;
    lifecycle_state_for(domain, &rows, key)
}

pub(super) fn validate_planning_reconciliations(
    rows: &DecodedLifecycleRows,
    projects: &BTreeMap<ProjectKey, ProjectPlanning>,
) -> Result<()> {
    for key in rows
        .planning_reconciliations
        .keys()
        .map(|(key, _)| key)
        .collect::<BTreeSet<_>>()
    {
        let planning = projects.get(key).ok_or_else(|| {
            corrupt("planning-produced lifecycle source authority has no project")
        })?;
        let confirmed = planning
            .confirmed_source_bases()
            .map(|(candidate, source)| (candidate, source.clone()))
            .collect::<BTreeMap<_, _>>();
        validate_project_planning_reconciliations(
            rows.planning_reconciliations
                .iter()
                .filter(|((project, _), _)| project == key)
                .map(|((_, revision), (candidate, authority))| (*revision, *candidate, authority)),
            &confirmed,
        )?;
    }
    let mut seen_checkpoints = BTreeSet::new();
    for ((key, _), (state, producer, _, _, _)) in &rows.basis_history {
        let LifecycleBasisProducer::Checkpoint {
            project_revision,
            draft_revision,
            previous,
        } = producer
        else {
            continue;
        };
        let LifecycleBasisState::Current(authority) = state else {
            return Err(corrupt("purge checkpoint has no current authority"));
        };
        let planning = projects
            .get(key)
            .ok_or_else(|| corrupt("purge checkpoint has no planning project"))?;
        let exact = planning
            .purge_checkpoints()
            .any(|(project, draft, source)| {
                let scopes = source
                    .revisions()
                    .iter()
                    .map(|revision| revision.scope().clone())
                    .collect::<Vec<_>>();
                project == *project_revision
                    && draft == *draft_revision
                    && previous
                        .implementation_source()
                        .subset(&scopes)
                        .is_ok_and(|expected| expected == *authority.implementation_source())
            });
        if !exact || !seen_checkpoints.insert((key.clone(), *project_revision, *draft_revision)) {
            return Err(corrupt(
                "lifecycle purge checkpoint does not match one retained planning checkpoint",
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_project_planning_reconciliations<'a>(
    reconciliations: impl IntoIterator<Item = (u64, CandidateReference, &'a LifecycleBasisAuthority)>,
    confirmed: &BTreeMap<CandidateReference, crate::SourceBasis>,
) -> Result<()> {
    let mut prior_generation = None;
    for (_, candidate, authority) in reconciliations {
        if confirmed.get(&candidate) != Some(authority.implementation_source()) {
            return Err(corrupt(
                "planning-produced lifecycle source authority does not match its exact confirmed candidate",
            ));
        }
        if prior_generation.is_some_and(|prior| prior >= candidate.revision()) {
            return Err(corrupt(
                "planning-produced lifecycle source authority is not generation-ordered",
            ));
        }
        prior_generation = Some(candidate.revision());
    }
    Ok(())
}

/// Cross-validates immutable lifecycle-basis history which is not otherwise
/// retained in the current `LifecycleState` projection. Historical authority
/// may be stale, but every source revision must have been effective in the
/// exact attached repository ledger.
fn validate_basis_history_sources_from_rows(
    rows: &DecodedLifecycleRows,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
) -> Result<()> {
    for ((project, _), (state, _, _, _, _)) in &rows.basis_history {
        let LifecycleBasisState::Current(authority) = state else {
            continue;
        };
        for basis in std::iter::once(authority.implementation_source())
            .chain(authority.finalization_source())
        {
            for source in basis.revisions() {
                let key = RepositoryKey::new(
                    project.workspace().clone(),
                    source.scope().repository().clone(),
                );
                repositories
                    .get(&key)
                    .ok_or_else(|| {
                        corrupt("lifecycle basis history references an unattached repository")
                    })?
                    .validate_historical_source_revision(source)?;
            }
        }
    }
    Ok(())
}

pub(super) fn decode_lifecycle_rows(domain: &DomainState) -> Result<DecodedLifecycleRows> {
    decode_lifecycle_rows_with_epoch_policy(domain, None)
}

fn decode_lifecycle_rows_with_epoch_policy(
    domain: &DomainState,
    proposed_project: Option<&ProjectKey>,
) -> Result<DecodedLifecycleRows> {
    let mut rows = DecodedLifecycleRows::default();
    let mut pending_executions = BTreeMap::<
        ExecutionReference,
        (PersistedExecution, DocumentReference, AuthoritativeFact),
    >::new();
    let mut pending_completions = BTreeMap::<
        CompletionReference,
        (
            PersistedCompletion,
            ProjectEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >::new();
    for fact in domain.facts() {
        let fields = fact.fields();
        match fact.relation() {
            Relation::LifecycleBasis => {
                let key = project_key(&fields[0], &fields[1], "lifecycle basis")?;
                let revision = unsigned(&fields[2], "lifecycle basis revision")?;
                let result_epoch = project_epoch(&fields[3], "lifecycle basis result epoch")?;
                validate_persisted_project_epoch(
                    domain,
                    &key,
                    result_epoch,
                    "lifecycle basis",
                    proposed_project,
                )?;
                if revision == 0 {
                    return Err(corrupt("lifecycle basis revision must be positive"));
                }
                insert_unique(
                    &mut rows.basis_current,
                    key,
                    (revision, result_epoch, fact.clone()),
                    "current lifecycle basis",
                )?;
            }
            Relation::LifecycleBasisRevision => {
                let key = project_key(&fields[0], &fields[1], "lifecycle basis revision")?;
                let revision = unsigned(&fields[2], "lifecycle basis revision")?;
                if revision == 0 {
                    return Err(corrupt("lifecycle basis revision must be positive"));
                }
                let established_epoch = project_epoch(&fields[3], "lifecycle basis epoch")?;
                validate_persisted_project_epoch(
                    domain,
                    &key,
                    established_epoch,
                    "lifecycle basis revision",
                    proposed_project,
                )?;
                let document = document_reference(&fields[4], "lifecycle basis")?;
                let persisted = lifecycle_document::<PersistedLifecycleBasisRevision>(
                    domain,
                    document,
                    LIFECYCLE_BASIS_DOCUMENT,
                    "lifecycle basis",
                )?;
                if persisted.state == LifecycleBasisState::Unestablished {
                    return Err(corrupt(
                        "an immutable lifecycle basis revision cannot be unestablished",
                    ));
                }
                insert_unique(
                    &mut rows.basis_history,
                    (key, revision),
                    (
                        persisted.state,
                        persisted.producer,
                        established_epoch,
                        document,
                        fact.clone(),
                    ),
                    "lifecycle basis revision",
                )?;
            }
            Relation::Execution => {
                let key = project_key(&fields[0], &fields[1], "execution")?;
                let opened_at = project_epoch(&fields[2], "execution epoch")?;
                validate_persisted_project_epoch(
                    domain,
                    &key,
                    opened_at,
                    "execution",
                    proposed_project,
                )?;
                let document = document_reference(&fields[3], "execution")?;
                let persisted = lifecycle_document::<PersistedExecution>(
                    domain,
                    document,
                    EXECUTION_DOCUMENT,
                    "execution",
                )?;
                let reference = ExecutionReference::new(key, opened_at);
                insert_unique(
                    &mut pending_executions,
                    reference,
                    (persisted, document, fact.clone()),
                    "execution",
                )?;
            }
            Relation::Completion => {
                let key = project_key(&fields[0], &fields[1], "completion")?;
                let opened_at = project_epoch(&fields[2], "completion execution epoch")?;
                let completed_at = project_epoch(&fields[3], "completion epoch")?;
                validate_persisted_project_epoch(
                    domain,
                    &key,
                    opened_at,
                    "completion execution",
                    proposed_project,
                )?;
                validate_persisted_project_epoch(
                    domain,
                    &key,
                    completed_at,
                    "completion",
                    proposed_project,
                )?;
                let document = document_reference(&fields[4], "completion")?;
                let reference = CompletionReference::new(ExecutionReference::new(key, opened_at));
                let persisted = lifecycle_document::<PersistedCompletion>(
                    domain,
                    document,
                    COMPLETION_DOCUMENT,
                    "completion",
                )?;
                insert_unique(
                    &mut pending_completions,
                    reference,
                    (persisted, completed_at, document, fact.clone()),
                    "completion",
                )?;
            }
            Relation::FindingResolution => {
                let key = project_key(&fields[0], &fields[1], "finding resolution")?;
                let review = role_attempt(&fields[2], "finding resolution review")?;
                let number = finding_number(&fields[3], "finding resolution number")?;
                let finding = crate::FindingReference::new(review, number)
                    .map_err(|error| corrupt(format!("invalid finding resolution key: {error}")))?;
                let bound_in =
                    project_revision(&fields[4], "finding resolution planning revision")?;
                let result_epoch = project_epoch(&fields[5], "finding resolution result epoch")?;
                validate_persisted_project_epoch(
                    domain,
                    &key,
                    result_epoch,
                    "finding resolution",
                    proposed_project,
                )?;
                let document = document_reference(&fields[6], "finding resolution")?;
                let persisted = lifecycle_document::<PersistedFindingResolution>(
                    domain,
                    document,
                    FINDING_RESOLUTION_DOCUMENT,
                    "finding resolution",
                )?;
                if persisted.resolution.finding() != finding || persisted.bound_in != bound_in {
                    return Err(corrupt("finding-resolution row and document disagree"));
                }
                insert_unique(
                    &mut rows.resolutions,
                    (key, finding),
                    (
                        persisted.resolution,
                        bound_in,
                        result_epoch,
                        document,
                        fact.clone(),
                    ),
                    "finding resolution",
                )?;
            }
            Relation::StorageContract
            | Relation::WorkspaceEpoch
            | Relation::RepositoryAttachment
            | Relation::ProjectEpoch
            | Relation::ProjectState
            | Relation::Draft
            | Relation::Candidate
            | Relation::Selection
            | Relation::PlanningDocument
            | Relation::NamedReference
            | Relation::Dependency
            | Relation::Lineage
            | Relation::PurgeBaseline
            | Relation::GitBasis
            | Relation::GitBasisOwner
            | Relation::GitBasisRetired => {}
        }
    }

    for (reference, (persisted, document, fact)) in pending_executions {
        let record = {
            let resolve = |completion: &CompletionReference| {
                let execution = rows
                    .executions
                    .get(completion.execution())
                    .map(|(record, _, _)| record)
                    .ok_or_else(|| {
                        corrupt("execution evidence references a missing or later execution")
                    })?;
                let completion_record = rows
                    .completions
                    .get(completion)
                    .map(|(record, _, _)| record)
                    .ok_or_else(|| {
                        corrupt("execution evidence references an incomplete execution")
                    })?;
                if completion.execution().project() != reference.project()
                    || completion_record.completed_at() >= reference.opened_at()
                {
                    return Err(corrupt(
                        "execution evidence is not an earlier project-local completion",
                    ));
                }
                Ok((execution, completion_record))
            };
            persisted
                .into_record(reference.clone(), &resolve)
                .map_err(|error| corrupt(format!("execution document is invalid: {error}")))?
        };
        rows.executions
            .insert(reference.clone(), (record, document, fact));
        if let Some((persisted, completed_at, document, fact)) =
            pending_completions.remove(&CompletionReference::new(reference.clone()))
        {
            let execution = rows
                .executions
                .get(&reference)
                .map(|(record, _, _)| record)
                .expect("execution was just inserted");
            let completion_reference = CompletionReference::new(reference);
            let record = persisted
                .into_record(completion_reference.clone(), completed_at, execution)
                .map_err(|error| corrupt(format!("completion document is invalid: {error}")))?;
            let canonical_reference = record.reference().clone();
            rows.completions
                .insert(canonical_reference, (record, document, fact));
        }
    }
    if !pending_completions.is_empty() {
        return Err(corrupt("completion has no frozen execution"));
    }

    let mut role_identities = BTreeSet::new();
    let mut effect_identities = BTreeSet::new();
    for (record, _, _) in rows.executions.values() {
        match record.assignment() {
            ExecutionAssignment::Role(assignment) => {
                if !role_identities
                    .insert((record.reference().project().clone(), assignment.attempt()))
                {
                    return Err(corrupt("multiple executions claim one role attempt"));
                }
            }
            ExecutionAssignment::ManagedEffect(assignment) => {
                if !effect_identities
                    .insert((record.reference().project().clone(), assignment.checkout()))
                {
                    return Err(corrupt("multiple executions claim one effect checkout"));
                }
            }
            ExecutionAssignment::Attestation(_) => {}
        }
    }
    validate_execution_chronology(&rows)?;
    validate_resolution_chronology(&rows)?;
    for (key, (current, pointer_epoch, _)) in &rows.basis_current {
        if !rows.basis_history.contains_key(&(key.clone(), *current)) {
            return Err(corrupt(
                "current lifecycle basis points to a missing immutable revision",
            ));
        }
        let revisions = rows
            .basis_history
            .keys()
            .filter_map(|(candidate, revision)| (candidate == key).then_some(*revision))
            .collect::<Vec<_>>();
        let mut prior = None;
        for revision in &revisions {
            let producer = &rows
                .basis_history
                .get(&(key.clone(), *revision))
                .expect("collected lifecycle basis revision exists")
                .1;
            if prior.is_none_or(|prior| *revision != prior + 1)
                && !(*revision == 1 && matches!(producer, LifecycleBasisProducer::Initial))
                && !matches!(producer, LifecycleBasisProducer::Checkpoint { .. })
            {
                return Err(corrupt(
                    "lifecycle basis revision gap is not closed by a purge checkpoint",
                ));
            }
            prior = Some(*revision);
        }
        if revisions.last().copied() != Some(*current) {
            return Err(corrupt(
                "current lifecycle basis is not the latest immutable revision",
            ));
        }
        let (_, _, revision_epoch, _, _) = rows
            .basis_history
            .get(&(key.clone(), *current))
            .expect("current basis existence checked above");
        if revision_epoch != pointer_epoch {
            return Err(corrupt(
                "current lifecycle basis pointer and immutable revision epochs disagree",
            ));
        }
    }
    if rows
        .basis_history
        .keys()
        .any(|(key, _)| !rows.basis_current.contains_key(key))
    {
        return Err(corrupt(
            "lifecycle basis history exists without a current pointer",
        ));
    }

    rows.planning_reconciliations = validate_basis_history(&rows)?;
    for key in lifecycle_project_keys(&rows) {
        let has_lifecycle_history = rows.executions.values().any(|(record, _, _)| {
            record.reference().project() == &key
                && match record.assignment() {
                    ExecutionAssignment::Role(assignment) => {
                        matches!(assignment.evidence(), AssignmentEvidence::Lifecycle(_))
                    }
                    ExecutionAssignment::ManagedEffect(_) => true,
                    ExecutionAssignment::Attestation(_) => true,
                }
        }) || rows
            .resolutions
            .keys()
            .any(|(candidate, _)| candidate == &key);
        if has_lifecycle_history && !rows.basis_current.contains_key(&key) {
            return Err(corrupt(
                "lifecycle history exists without an authoritative evidence basis",
            ));
        }
    }
    Ok(rows)
}

fn validate_persisted_project_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    epoch: ProjectEpoch,
    label: &str,
    proposed_project: Option<&ProjectKey>,
) -> Result<()> {
    let current = domain.project_epoch(key).map(|anchor| anchor.epoch());
    if current.is_some_and(|current| epoch.get() <= current) {
        return Ok(());
    }
    let proposed_epoch = match current {
        Some(current) => current.checked_add(1),
        None => Some(1),
    };
    if proposed_project == Some(key) && Some(epoch.get()) == proposed_epoch {
        return Ok(());
    }
    if current.is_none() {
        return Err(corrupt(format!(
            "{label} belongs to a project without an epoch"
        )));
    }
    Err(corrupt(format!(
        "{label} epoch is later than its authoritative project epoch",
    )))
}

fn validate_execution_chronology(rows: &DecodedLifecycleRows) -> Result<()> {
    let mut roles = BTreeMap::<
        (ProjectKey, crate::RevisionPath, crate::RoleKind),
        BTreeMap<crate::AttemptNumber, (ProjectEpoch, Option<ProjectEpoch>)>,
    >::new();
    let mut effects = BTreeMap::<
        (ProjectKey, ActionKind, crate::RevisionPath),
        BTreeMap<EffectAttemptNumber, (ProjectEpoch, Option<ProjectEpoch>)>,
    >::new();
    let mut actions = BTreeMap::<
        (ProjectKey, ActionKind, crate::ActionTarget),
        BTreeMap<ProjectEpoch, Option<ProjectEpoch>>,
    >::new();
    for (record, _, _) in rows.executions.values() {
        let reference = record.reference();
        let completed_at = rows
            .completions
            .get(&CompletionReference::new(reference.clone()))
            .map(|(completion, _, _)| completion.completed_at());
        let (action, target) = match record.assignment() {
            ExecutionAssignment::Role(assignment) => {
                roles
                    .entry((
                        reference.project().clone(),
                        assignment.attempt().revision(),
                        assignment.attempt().role(),
                    ))
                    .or_default()
                    .insert(
                        assignment.attempt().attempt(),
                        (reference.opened_at(), completed_at),
                    );
                (assignment.action(), assignment.target())
            }
            ExecutionAssignment::ManagedEffect(assignment) => {
                effects
                    .entry((
                        reference.project().clone(),
                        assignment.action(),
                        assignment.checkout().target(),
                    ))
                    .or_default()
                    .insert(
                        assignment.checkout().attempt(),
                        (reference.opened_at(), completed_at),
                    );
                (
                    assignment.action(),
                    crate::ActionTarget::Revision(assignment.checkout().target()),
                )
            }
            ExecutionAssignment::Attestation(assignment) => {
                (assignment.prompt().action(), assignment.prompt().target())
            }
        };
        actions
            .entry((reference.project().clone(), action, target))
            .or_default()
            .insert(reference.opened_at(), completed_at);
    }
    let invalid_sequence = |attempts: &[(ProjectEpoch, Option<ProjectEpoch>)]| {
        attempts.windows(2).any(|pair| {
            let (prior_opened, prior_completed) = pair[0];
            let (next_opened, _) = pair[1];
            prior_opened >= next_opened
                || prior_completed.is_none_or(|completed| completed >= next_opened)
        })
    };
    let role_invalid = roles.values().any(|attempts| {
        attempts
            .keys()
            .enumerate()
            .any(|(index, attempt)| u32::try_from(index + 1).ok() != Some(attempt.get()))
            || invalid_sequence(&attempts.values().copied().collect::<Vec<_>>())
    });
    let effect_invalid = effects.values().any(|attempts| {
        attempts
            .keys()
            .enumerate()
            .any(|(index, attempt)| u32::try_from(index + 1).ok() != Some(attempt.get()))
            || invalid_sequence(&attempts.values().copied().collect::<Vec<_>>())
    });
    let provider_invalid = actions.values().any(|executions| {
        invalid_sequence(
            &executions
                .iter()
                .map(|(opened_at, completed_at)| (*opened_at, *completed_at))
                .collect::<Vec<_>>(),
        )
    });
    if role_invalid || effect_invalid || provider_invalid {
        return Err(corrupt(
            "lifecycle execution epochs overlap or contradict natural attempt order",
        ));
    }
    Ok(())
}

fn validate_resolution_chronology(rows: &DecodedLifecycleRows) -> Result<()> {
    for ((project, finding), (_, _, resolved_at, _, _)) in &rows.resolutions {
        let (source_reference, _) = role_execution(rows, project, finding.review())
            .ok_or_else(|| corrupt("finding resolution has no source review execution"))?;
        let source_completed_at = rows
            .completions
            .get(&CompletionReference::new(source_reference.clone()))
            .map(|(completion, _, _)| completion.completed_at())
            .ok_or_else(|| corrupt("finding resolution source review is incomplete"))?;
        if source_completed_at >= *resolved_at {
            return Err(corrupt(
                "finding resolution does not follow its source review completion",
            ));
        }
    }
    for (reference, (execution, _, _)) in &rows.executions {
        let rework_findings = match execution.assignment() {
            ExecutionAssignment::Role(assignment) => assignment.evidence().rework_findings(),
            ExecutionAssignment::ManagedEffect(assignment) => {
                assignment.evidence().rework_findings()
            }
            ExecutionAssignment::Attestation(assignment) => assignment.evidence().rework_findings(),
        };
        for finding in rework_findings {
            let resolved_at = rows
                .resolutions
                .get(&(reference.project().clone(), *finding))
                .map(|(_, _, epoch, _, _)| *epoch)
                .ok_or_else(|| corrupt("execution consumes a missing finding resolution"))?;
            if resolved_at >= reference.opened_at() {
                return Err(corrupt("execution does not follow its finding resolution"));
            }
        }
    }
    Ok(())
}

fn validate_resolution_bindings(
    rows: &DecodedLifecycleRows,
    planning_rows: &super::planning::DecodedRows,
    projects: &BTreeMap<ProjectKey, ProjectPlanning>,
) -> Result<()> {
    for ((project, finding), (resolution, bound_in, resolved_at, _, _)) in &rows.resolutions {
        let planning = projects
            .get(project)
            .ok_or_else(|| corrupt("finding resolution has no planning project"))?;
        let (_, execution) = role_execution(rows, project, finding.review())
            .ok_or_else(|| corrupt("finding resolution has no source review execution"))?;
        let ExecutionAssignment::Role(origin) = execution.assignment() else {
            return Err(corrupt("finding resolution source is not a role execution"));
        };
        let completion = rows
            .completions
            .get(&CompletionReference::new(execution.reference().clone()))
            .map(|(completion, _, _)| completion)
            .ok_or_else(|| corrupt("finding resolution source review is incomplete"))?;
        let submission = match completion.payload() {
            crate::lifecycle::CompletionPayload::Role(submission) => {
                crate::workflow::CompletionSubmission::Role(submission)
            }
            crate::lifecycle::CompletionPayload::ManagedEffect(submission) => {
                crate::workflow::CompletionSubmission::ManagedEffect(submission)
            }
            crate::lifecycle::CompletionPayload::Attestation(_) => {
                return Err(corrupt(
                    "finding resolution source is not a review completion",
                ));
            }
        };
        let claims = execution.contract().project(submission)?;
        let source_finding = claims
            .findings()
            .iter()
            .find(|claim| claim.reference() == *finding)
            .map(|claim| claim.finding())
            .ok_or_else(|| corrupt("finding resolution is absent from its source review"))?;
        let pending_binding = resolution.kind() == crate::ResolutionKind::SameVersionRetry
            && matches!(
            origin.target(),
            crate::ActionTarget::Candidate(candidate)
                if planning.candidate().is_some_and(|current| {
                    current.reference() == candidate && candidate.revision() == *bound_in
                })
            );
        let accepted_review = accepted_review_attempt(planning, *bound_in);
        if !pending_binding && accepted_review.is_none() {
            return Err(corrupt(
                "finding resolution planning binding is not an accepted generation",
            ));
        }
        let confirmations = planning_rows.candidate_confirmations(project);
        if !pending_binding {
            let latest_confirmed = confirmations
                .iter()
                .filter_map(|confirmation| {
                    (confirmation.confirmed_at() < *resolved_at)
                        .then_some((confirmation.confirmed_at(), confirmation.revision()))
                })
                .max()
                .map(|(_, revision)| revision);
            if latest_confirmed != Some(*bound_in) {
                return Err(corrupt(
                    "finding resolution is not bound to the latest confirmed planning generation",
                ));
            }
        }
        if let Some(review) = accepted_review {
            if let Some((review_reference, _)) = role_execution(rows, project, review) {
                let reviewed_at = rows
                    .completions
                    .get(&CompletionReference::new(review_reference.clone()))
                    .map(|(completion, _, _)| completion.completed_at())
                    .ok_or_else(|| {
                        corrupt("accepted planning generation lacks its planning-review completion")
                    })?;
                if reviewed_at >= *resolved_at {
                    return Err(corrupt(
                        "finding resolution predates its bound planning review",
                    ));
                }
            } else if !confirmations
                .iter()
                .any(|confirmation| confirmation.revision() == *bound_in)
            {
                return Err(corrupt(
                    "accepted planning generation lacks its planning-review execution",
                ));
            }
        }
        let source_revision = assignment_project_revision(origin.evidence())?;
        if *bound_in < source_revision {
            return Err(corrupt(
                "finding resolution predates its source planning generation",
            ));
        }
        if resolution.kind() == crate::ResolutionKind::SameVersionRetry {
            continue;
        }
        let expected_lineage = match resolution.kind() {
            crate::ResolutionKind::ConfirmedReplacement => [
                crate::LineageKind::Supersedes,
                crate::LineageKind::Reopens,
                crate::LineageKind::SplitFrom,
                crate::LineageKind::MergedFrom,
            ]
            .as_slice(),
            crate::ResolutionKind::Remediation => [crate::LineageKind::Remediates].as_slice(),
            crate::ResolutionKind::SameVersionRetry => unreachable!(),
        };
        for target in resolution.targets() {
            if !planning.lineage().any(|edge| {
                edge.source() == source_finding.subject()
                    && edge.target() == *target
                    && edge.established_in() > source_revision
                    && edge.established_in() <= *bound_in
                    && expected_lineage.contains(&edge.kind())
            }) {
                return Err(corrupt(
                    "finding resolution target lacks lineage at its bound generation",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn validate_resolution_bindings_for_test(
    domain: &DomainState,
    projects: &BTreeMap<ProjectKey, ProjectPlanning>,
) -> Result<()> {
    let rows = decode_lifecycle_rows(domain)?;
    let planning_rows = super::planning::decode_rows_with_epoch_policy(domain, false, None)?;
    validate_resolution_bindings(&rows, &planning_rows, projects)
}

fn assignment_project_revision(evidence: &AssignmentEvidence) -> Result<crate::ProjectRevision> {
    match evidence {
        AssignmentEvidence::Candidate(package) => Ok(package.candidate().revision()),
        AssignmentEvidence::Lifecycle(package) => Ok(package.basis().target_impact_generation()),
        AssignmentEvidence::SourceReview(_) => Err(corrupt(
            "finding resolution cannot originate in adjudication evidence",
        )),
    }
}

fn accepted_review_attempt(
    planning: &ProjectPlanning,
    revision: crate::ProjectRevision,
) -> Option<RoleAttemptPath> {
    planning
        .history()
        .iter()
        .find(|history| {
            history.reference().revision() == revision
                && history.disposition() == CandidateDisposition::Confirmed
        })
        .and_then(|history| history.candidate().latest_review())
        .map(|review| review.decision().attempt())
        .or_else(|| {
            planning
                .purge_baseline()
                .into_iter()
                .flat_map(|baseline| {
                    baseline
                        .replay_roots()
                        .iter()
                        .chain(std::iter::once(baseline))
                })
                .flat_map(|baseline| baseline.planning_reviews())
                .find_map(|(candidate, attempt)| (*candidate == revision).then_some(*attempt))
        })
}

pub(super) fn validate_basis_history(
    rows: &DecodedLifecycleRows,
) -> Result<BTreeMap<(ProjectKey, u64), (CandidateReference, LifecycleBasisAuthority)>> {
    #[derive(Clone)]
    struct TerminalObservation {
        producer: LifecycleBasisProducer,
        state: Option<LifecycleBasisState>,
        must_preserve_basis: bool,
    }

    let mut observations = BTreeMap::<(ProjectKey, ProjectEpoch), TerminalObservation>::new();
    let mut planning_reconciliations = BTreeMap::new();
    for (reference, (completion, _, _)) in &rows.completions {
        let Some(observation) = completion.basis_after() else {
            continue;
        };
        let must_preserve_basis = if matches!(observation, BasisObservation::Unknown) {
            true
        } else {
            match completion.payload() {
                CompletionPayload::Role(submission) => {
                    let execution =
                        rows.executions.get(reference.execution()).ok_or_else(|| {
                            corrupt("completion basis references a missing execution")
                        })?;
                    !crate::lifecycle::role_submission_semantically_accepted(
                        execution.0.contract(),
                        Some(submission),
                    )?
                }
                CompletionPayload::ManagedEffect(submission) => {
                    let execution =
                        rows.executions.get(reference.execution()).ok_or_else(|| {
                            corrupt("completion basis references a missing execution")
                        })?;
                    !crate::lifecycle::effect_submission_semantically_accepted(
                        execution.0.contract(),
                        Some(submission),
                    )?
                }
                CompletionPayload::Attestation(receipt) => {
                    let execution =
                        rows.executions.get(reference.execution()).ok_or_else(|| {
                            corrupt("completion basis references a missing execution")
                        })?;
                    !execution
                        .0
                        .contract()
                        .project(crate::workflow::CompletionSubmission::Attestation(receipt))?
                        .accepted()
                }
            }
        };
        let observation = TerminalObservation {
            producer: LifecycleBasisProducer::Completion(reference.clone()),
            state: basis_state_after(observation),
            must_preserve_basis,
        };
        if observations
            .insert(
                (
                    reference.execution().project().clone(),
                    completion.completed_at(),
                ),
                observation,
            )
            .is_some()
        {
            return Err(corrupt(
                "multiple lifecycle owners claim one terminal-observation epoch",
            ));
        }
    }
    for key in rows.basis_current.keys() {
        let history = rows
            .basis_history
            .iter()
            .filter(|((candidate, _), _)| candidate == key)
            .map(|((_, revision), (state, producer, epoch, _, _))| {
                (*revision, state.clone(), producer.clone(), *epoch)
            })
            .collect::<Vec<_>>();
        let Some((
            1,
            LifecycleBasisState::Current(initial),
            LifecycleBasisProducer::Initial,
            first_epoch,
        )) = history.first()
        else {
            return Err(corrupt(
                "lifecycle basis history must begin with one initial current basis",
            ));
        };
        if initial.finalization_source().is_some() {
            return Err(corrupt(
                "initial lifecycle basis cannot contain finalization source authority",
            ));
        }
        let mut prior_epoch = *first_epoch;
        let mut prior_revision = 1;
        let mut prior_state = LifecycleBasisState::Current(initial.clone());
        for (revision, state, producer, epoch) in history.iter().skip(1) {
            if *revision != prior_revision + 1
                && !matches!(producer, LifecycleBasisProducer::Checkpoint { .. })
            {
                return Err(corrupt(
                    "lifecycle basis revision gap lacks a later purge checkpoint",
                ));
            }
            if *epoch <= prior_epoch {
                return Err(corrupt(
                    "lifecycle basis revision epochs are not strictly increasing",
                ));
            }
            match producer {
                LifecycleBasisProducer::Planning(candidate) => {
                    let (LifecycleBasisState::Current(before), LifecycleBasisState::Current(after)) =
                        (&prior_state, state)
                    else {
                        return Err(corrupt(
                            "planning confirmation cannot produce unknown lifecycle authority",
                        ));
                    };
                    if candidate.project() != key.project()
                        || before.check_policy() != after.check_policy()
                        || before.toolchain() != after.toolchain()
                        || before.configuration() != after.configuration()
                        || before.implementation_source() == after.implementation_source()
                        || after.finalization_source().is_some()
                        || observations.contains_key(&(key.clone(), *epoch))
                    {
                        return Err(corrupt(format!(
                            "lifecycle basis revision {revision} has invalid planning-confirmation provenance"
                        )));
                    }
                    if planning_reconciliations
                        .insert((key.clone(), *revision), (*candidate, after.clone()))
                        .is_some()
                    {
                        return Err(corrupt(
                            "duplicate planning lifecycle reconciliation revision",
                        ));
                    }
                }
                LifecycleBasisProducer::Checkpoint { previous, .. } => {
                    let LifecycleBasisState::Current(after) = state else {
                        return Err(corrupt(
                            "a purge checkpoint cannot produce unknown lifecycle authority",
                        ));
                    };
                    if previous.check_policy() != after.check_policy()
                        || previous.toolchain() != after.toolchain()
                        || previous.configuration() != after.configuration()
                        || !previous
                            .implementation_source()
                            .covers(after.implementation_source())
                        || after.finalization_source().is_some()
                        || (*revision == prior_revision + 1
                            && LifecycleBasisState::Current((**previous).clone()) != prior_state)
                        || observations.contains_key(&(key.clone(), *epoch))
                    {
                        return Err(corrupt(format!(
                            "lifecycle basis revision {revision} has invalid purge-checkpoint provenance"
                        )));
                    }
                }
                LifecycleBasisProducer::Completion(_) => {
                    let Some(observed) = observations.remove(&(key.clone(), *epoch)) else {
                        return Err(corrupt(format!(
                            "lifecycle basis revision {revision} has no matching producer"
                        )));
                    };
                    if &observed.producer != producer {
                        return Err(corrupt(
                            "lifecycle basis revision names the wrong terminal owner",
                        ));
                    }
                    if observed.must_preserve_basis || observed.state.is_none() {
                        return Err(corrupt(
                            "an unaccepted or unknown observation cannot produce a lifecycle basis revision",
                        ));
                    }
                    if observed.state.as_ref() != Some(state) {
                        return Err(corrupt(
                            "lifecycle basis revision contradicts its producing observation",
                        ));
                    }
                }
                LifecycleBasisProducer::Initial => {
                    return Err(corrupt(format!(
                        "lifecycle basis revision {revision} repeats initial provenance"
                    )));
                }
            }
            prior_revision = *revision;
            prior_epoch = *epoch;
            prior_state = state.clone();
        }
        let project_observations = observations
            .iter()
            .filter(|((candidate, _), _)| candidate == key)
            .map(|((_, epoch), observation)| (*epoch, observation.clone()))
            .collect::<Vec<_>>();
        for (epoch, observed) in project_observations {
            let current = history
                .iter()
                .rev()
                .find(|(_, _, _, basis_epoch)| {
                    if observed.must_preserve_basis {
                        *basis_epoch < epoch
                    } else {
                        *basis_epoch <= epoch
                    }
                })
                .map(|(_, state, _, _)| state)
                .ok_or_else(|| {
                    corrupt("terminal lifecycle observation precedes basis establishment")
                })?;
            if observed
                .state
                .as_ref()
                .is_some_and(|observed| observed != current)
            {
                return Err(corrupt(
                    "terminal lifecycle observation changed authority without a basis revision",
                ));
            }
            observations.remove(&(key.clone(), epoch));
        }
    }
    if !observations.is_empty() {
        return Err(corrupt(
            "terminal lifecycle observation has no project basis history",
        ));
    }
    Ok(planning_reconciliations)
}

pub(super) fn basis_state_after(observation: &BasisObservation) -> Option<LifecycleBasisState> {
    match observation {
        BasisObservation::Known(basis) => Some(LifecycleBasisState::Current(basis.clone())),
        BasisObservation::Unknown => None,
    }
}

pub(super) fn lifecycle_projection_for(
    _domain: &DomainState,
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
) -> Result<LifecycleProjection> {
    let mut role_attempts = Vec::new();
    let mut effects = Vec::new();
    for (reference, (execution, _, _)) in &rows.executions {
        if reference.project() != key {
            continue;
        }
        let completion = rows
            .completions
            .get(&CompletionReference::new(reference.clone()))
            .map(|(record, _, _)| record);
        let contract = execution
            .contract()
            .resolve()
            .ok_or_else(|| corrupt("execution completion contract is unsupported"))?;
        match execution.assignment() {
            ExecutionAssignment::Role(assignment) => {
                let submission = completion
                    .map(|record| match record.payload() {
                        CompletionPayload::Role(value) => Ok(value.clone()),
                        CompletionPayload::ManagedEffect(_) => {
                            Err(corrupt("role execution has managed-effect completion"))
                        }
                        CompletionPayload::Attestation(_) => {
                            Err(corrupt("role execution has attestation completion"))
                        }
                    })
                    .transpose()?;
                role_attempts.push(RoleAttemptRecord::from_completion_contract(
                    assignment.clone(),
                    submission,
                    completion.and_then(CompletionRecord::basis_after).cloned(),
                    contract,
                )?);
            }
            ExecutionAssignment::ManagedEffect(assignment) => {
                let submission = completion
                    .map(|record| match record.payload() {
                        CompletionPayload::ManagedEffect(value) => Ok((**value).clone()),
                        CompletionPayload::Role(_) => {
                            Err(corrupt("managed-effect execution has role completion"))
                        }
                        CompletionPayload::Attestation(_) => Err(corrupt(
                            "managed-effect execution has attestation completion",
                        )),
                    })
                    .transpose()?;
                effects.push(EffectRecord::from_completion_contract(
                    assignment.clone(),
                    submission,
                    completion.and_then(CompletionRecord::basis_after).cloned(),
                    contract,
                )?);
            }
            ExecutionAssignment::Attestation(_) => {
                if completion.is_none() {
                    return Err(corrupt("attestation execution has no atomic completion"));
                }
            }
        }
    }
    role_attempts.sort_by_key(|record| record.assignment().attempt());
    effects.sort_by_key(|record| record.assignment().checkout());
    let resolutions = rows
        .resolutions
        .iter()
        .filter(|((resolution_key, _), _)| resolution_key == key)
        .map(|(_, (resolution, _, _, _, _))| resolution.clone())
        .collect::<Vec<_>>();
    LifecycleProjection::from_storage_parts(
        key.project(),
        rows.basis_current
            .get(key)
            .map(|(revision, _, _)| {
                rows.basis_history
                    .get(&(key.clone(), *revision))
                    .map(|(basis, _, _, _, _)| basis.clone())
                    .ok_or_else(|| corrupt("current lifecycle basis revision is missing"))
            })
            .transpose()?
            .unwrap_or(LifecycleBasisState::Unestablished),
        role_attempts,
        effects,
        resolutions,
        _domain.limits(),
    )
}

pub(super) fn lifecycle_project_keys(rows: &DecodedLifecycleRows) -> BTreeSet<ProjectKey> {
    rows.basis_current
        .keys()
        .cloned()
        .chain(
            rows.executions
                .keys()
                .map(|reference| reference.project().clone()),
        )
        .chain(
            rows.completions
                .keys()
                .map(|reference| reference.execution().project().clone()),
        )
        .chain(rows.resolutions.keys().map(|(key, _)| key.clone()))
        .collect()
}

pub(crate) fn initial_lifecycle_basis(
    domain: &DomainState,
    key: &ProjectKey,
) -> Result<Option<(ProjectEpoch, LifecycleBasisState)>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(rows
        .basis_history
        .get(&(key.clone(), 1))
        .map(|(basis, _, epoch, _, _)| (*epoch, basis.clone())))
}

pub(crate) fn execution_inspection(
    domain: &DomainState,
    reference: &ExecutionReference,
) -> Result<Option<crate::ExecutionInspection>> {
    let rows = decode_lifecycle_rows(domain)?;
    let Some((execution, _, _)) = rows.executions.get(reference) else {
        return Ok(None);
    };
    let contract = execution
        .contract()
        .resolve()
        .ok_or_else(|| corrupt("execution completion contract is unsupported"))?;
    Ok(Some(crate::ExecutionInspection::new(
        reference.clone(),
        execution.assignment().action(),
        execution.assignment().target(),
        execution.contract().revision(),
        contract.host_capability(),
        !rows
            .completions
            .contains_key(&CompletionReference::new(reference.clone())),
    )))
}

pub(crate) fn completion_inspection(
    domain: &DomainState,
    reference: &CompletionReference,
) -> Result<Option<crate::CompletionInspection>> {
    let rows = decode_lifecycle_rows(domain)?;
    let Some((completion, _, _)) = rows.completions.get(reference) else {
        return Ok(None);
    };
    let execution = rows
        .executions
        .get(reference.execution())
        .map(|(record, _, _)| record)
        .ok_or_else(|| corrupt("completion has no frozen execution"))?;
    let submission = match completion.payload() {
        CompletionPayload::Role(value) => crate::workflow::CompletionSubmission::Role(value),
        CompletionPayload::ManagedEffect(value) => {
            crate::workflow::CompletionSubmission::ManagedEffect(value)
        }
        CompletionPayload::Attestation(value) => {
            crate::workflow::CompletionSubmission::Attestation(value)
        }
    };
    let accepted = execution.contract().project(submission)?.accepted();
    Ok(Some(crate::CompletionInspection::new(
        reference.clone(),
        completion.completed_at(),
        accepted,
    )))
}

pub(crate) fn role_checkout_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    attempt: RoleAttemptPath,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(role_execution(&rows, key, attempt).map(|(reference, _)| reference.opened_at()))
}

/// Resolves the provider-neutral completion identity reserved for one exact
/// role execution. The completion may not yet exist while its terminal return
/// is being prepared; the admitted execution fixes its natural identity.
pub(crate) fn role_completion_reference(
    domain: &DomainState,
    key: &ProjectKey,
    attempt: RoleAttemptPath,
) -> Result<Option<CompletionReference>> {
    Ok(compatibility_completion_references(domain)?
        .role(key, attempt)
        .cloned())
}

pub(crate) fn role_outcome_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    attempt: RoleAttemptPath,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(
        role_execution(&rows, key, attempt).and_then(|(reference, _)| {
            rows.completions
                .get(&CompletionReference::new(reference.clone()))
                .map(|(record, _, _)| record.completed_at())
        }),
    )
}

#[cfg(test)]
pub(crate) fn effect_checkout_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    checkout: EffectCheckout,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(effect_execution(&rows, key, checkout).map(|(reference, _)| reference.opened_at()))
}

/// Resolves the provider-neutral completion identity reserved for one exact
/// managed-effect execution.
#[cfg(test)]
pub(crate) fn effect_completion_reference(
    domain: &DomainState,
    key: &ProjectKey,
    checkout: EffectCheckout,
) -> Result<Option<CompletionReference>> {
    Ok(compatibility_completion_references(domain)?
        .effect(key, checkout)
        .cloned())
}

#[cfg(test)]
pub(crate) fn effect_outcome_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    checkout: EffectCheckout,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(
        effect_execution(&rows, key, checkout).and_then(|(reference, _)| {
            rows.completions
                .get(&CompletionReference::new(reference.clone()))
                .map(|(record, _, _)| record.completed_at())
        }),
    )
}

pub(crate) fn finding_resolution_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    finding: crate::FindingReference,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(rows
        .resolutions
        .get(&(key.clone(), finding))
        .map(|(_, _, epoch, _, _)| *epoch))
}

pub(super) fn lifecycle_locked_prefixes(
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
) -> BTreeSet<crate::PlanningPath> {
    let mut locked = BTreeSet::new();
    for (reference, (execution, _, _)) in &rows.executions {
        let Some(assignment) = execution.assignment().role() else {
            continue;
        };
        if reference.project() != key {
            continue;
        }
        let mut path = Some(assignment.attempt().revision().path());
        while let Some(current) = path {
            locked.insert(current);
            path = current.parent();
        }
    }
    locked
}

fn role_execution<'a>(
    rows: &'a DecodedLifecycleRows,
    key: &ProjectKey,
    attempt: RoleAttemptPath,
) -> Option<(&'a ExecutionReference, &'a ExecutionRecord)> {
    rows.executions
        .iter()
        .find_map(|(reference, (record, _, _))| {
            (reference.project() == key
                && record.assignment().role().map(RoleAssignment::attempt) == Some(attempt))
            .then_some((reference, record))
        })
}

fn effect_execution<'a>(
    rows: &'a DecodedLifecycleRows,
    key: &ProjectKey,
    checkout: EffectCheckout,
) -> Option<(&'a ExecutionReference, &'a ExecutionRecord)> {
    rows.executions
        .iter()
        .find_map(|(reference, (record, _, _))| {
            (reference.project() == key
                && record.assignment().effect().map(EffectAssignment::checkout) == Some(checkout))
            .then_some((reference, record))
        })
}

fn evidence_completion(
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    evidence: crate::PrerequisiteEvidence,
) -> Result<CompletionReference> {
    if let Some(completion) = evidence.completion_reference() {
        let execution = rows
            .executions
            .get(completion.execution())
            .map(|(record, _, _)| record)
            .ok_or_else(|| corrupt("assignment evidence has no exact frozen execution"))?;
        validate_evidence_execution(execution, &evidence)?;
        if !rows.completions.contains_key(completion) {
            return Err(corrupt(
                "assignment evidence references an incomplete execution",
            ));
        }
        return Ok(completion.clone());
    }
    let (reference, execution) = if let Some(attempt) = evidence.role_attempt() {
        role_execution(rows, key, attempt)
    } else if let Some(checkout) = evidence.effect_checkout() {
        effect_execution(rows, key, checkout)
    } else {
        None
    }
    .ok_or_else(|| corrupt("assignment evidence has no exact frozen execution"))?;
    validate_evidence_execution(execution, &evidence)?;
    let completion = CompletionReference::new(reference.clone());
    if !rows.completions.contains_key(&completion) {
        return Err(corrupt(
            "assignment evidence references an incomplete execution",
        ));
    }
    Ok(completion)
}

fn validate_evidence_execution(
    execution: &ExecutionRecord,
    evidence: &crate::PrerequisiteEvidence,
) -> Result<()> {
    if execution.assignment().target() != evidence.target()
        || execution.contract() != evidence.completion_contract()
        || match execution.assignment() {
            ExecutionAssignment::Role(value) => value.action() != evidence.action(),
            ExecutionAssignment::ManagedEffect(value) => value.action() != evidence.action(),
            ExecutionAssignment::Attestation(value) => value.prompt().action() != evidence.action(),
        }
    {
        return Err(corrupt(
            "assignment evidence contradicts its frozen execution",
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn validate_evidence_execution_for_test(
    execution: &ExecutionRecord,
    evidence: crate::PrerequisiteEvidence,
) -> Result<()> {
    validate_evidence_execution(execution, &evidence)
}

pub(super) fn desired_lifecycle(
    persistence: &impl DocumentEncoder,
    domain: &DomainState,
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    planning: &ProjectPlanning,
    lifecycle: &LifecycleState,
    purge_target: Option<PlanningPath>,
) -> Result<(BTreeSet<AuthoritativeFact>, Vec<PreparedDocument>)> {
    if lifecycle.project() != key.project() {
        return Err(conflict("project key and lifecycle authority disagree"));
    }
    let projection = lifecycle.to_projection(domain.limits())?;
    let mut facts = BTreeSet::new();
    let mut prepared = Vec::new();

    let first_removed_basis_revision = purge_target.and_then(|_| {
        rows.basis_history
            .iter()
            .filter(|((basis_key, _), _)| basis_key == key)
            .find_map(|((_, revision), (state, producer, _, _, _))| {
                let producer_survives = match producer {
                    LifecycleBasisProducer::Initial => true,
                    LifecycleBasisProducer::Checkpoint {
                        project_revision,
                        draft_revision,
                        ..
                    } => match state {
                        LifecycleBasisState::Current(authority) => planning
                            .purge_checkpoints()
                            .any(|(project, draft, source)| {
                                project == *project_revision
                                    && draft == *draft_revision
                                    && source == authority.implementation_source()
                            }),
                        LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => false,
                    },
                    LifecycleBasisProducer::Completion(reference) => rows
                        .executions
                        .get(reference.execution())
                        .is_some_and(|(execution, _, _)| match execution.assignment() {
                            ExecutionAssignment::Role(assignment) => {
                                projection.role_attempts().iter().any(|record| {
                                    record.assignment().attempt() == assignment.attempt()
                                })
                            }
                            ExecutionAssignment::ManagedEffect(assignment) => {
                                projection.effects().iter().any(|record| {
                                    record.assignment().checkout() == assignment.checkout()
                                })
                            }
                            ExecutionAssignment::Attestation(_) => lifecycle
                                .attestations()
                                .any(|(candidate, _)| candidate == reference.execution()),
                        }),
                    LifecycleBasisProducer::Planning(candidate) => planning
                        .history()
                        .iter()
                        .any(|entry| entry.reference() == *candidate),
                };
                (!producer_survives).then_some(*revision)
            })
    });
    for ((basis_key, revision), (_, _, _, _, fact)) in &rows.basis_history {
        if basis_key == key
            && first_removed_basis_revision.is_none_or(|removed| *revision < removed)
        {
            facts.insert(fact.clone());
        }
    }
    match (projection.basis(), rows.basis_current.get(key)) {
        (
            LifecycleBasisState::Current(_) | LifecycleBasisState::Unknown,
            Some((current, _, current_fact)),
        ) => {
            let (stored, _, _, _, _) = rows
                .basis_history
                .get(&(key.clone(), *current))
                .ok_or_else(|| corrupt("current lifecycle basis revision is missing"))?;
            if stored == projection.basis() && first_removed_basis_revision.is_none() {
                facts.insert(current_fact.clone());
            } else {
                let revision = current.checked_add(1).ok_or_else(|| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Persist,
                        "lifecycle basis revision is exhausted",
                    )
                })?;
                let producer = lifecycle_basis_producer(
                    planning,
                    &projection,
                    lifecycle,
                    rows,
                    key,
                    projection.basis(),
                    purge_target,
                )?;
                let document = persistence.prepare_document(crate::codec::canonical_json(
                    LIFECYCLE_BASIS_DOCUMENT,
                    &PersistedLifecycleBasisRevision {
                        state: projection.basis().clone(),
                        producer,
                    },
                )?)?;
                let reference = document.reference();
                prepared.push(document);
                let result_epoch = next_project_epoch(domain, key)?;
                facts.insert(lifecycle_basis_revision_fact(
                    key,
                    revision,
                    result_epoch,
                    reference,
                )?);
                facts.insert(lifecycle_basis_pointer_fact(key, revision, result_epoch)?);
            }
        }
        (LifecycleBasisState::Current(_) | LifecycleBasisState::Unknown, None) => {
            if rows
                .basis_history
                .keys()
                .any(|(basis_key, _)| basis_key == key)
            {
                return Err(corrupt(
                    "lifecycle basis history exists without a current pointer",
                ));
            }
            let revision = 1;
            let document = persistence.prepare_document(crate::codec::canonical_json(
                LIFECYCLE_BASIS_DOCUMENT,
                &PersistedLifecycleBasisRevision {
                    state: projection.basis().clone(),
                    producer: LifecycleBasisProducer::Initial,
                },
            )?)?;
            let reference = document.reference();
            prepared.push(document);
            let result_epoch = next_project_epoch(domain, key)?;
            facts.insert(lifecycle_basis_revision_fact(
                key,
                revision,
                result_epoch,
                reference,
            )?);
            facts.insert(lifecycle_basis_pointer_fact(key, revision, result_epoch)?);
        }
        (LifecycleBasisState::Unestablished, Some(_)) => {
            return Err(conflict(
                "an established lifecycle basis cannot be removed from authority",
            ));
        }
        (LifecycleBasisState::Unestablished, None) => {}
    }

    for record in projection.role_attempts() {
        let assignment = record.assignment();
        let attempt = assignment.attempt();
        let existing_execution = role_execution(rows, key, attempt);
        let execution_reference = existing_execution.map_or_else(
            || {
                next_project_epoch(domain, key)
                    .map(|epoch| ExecutionReference::new(key.clone(), epoch))
            },
            |(reference, _)| Ok(reference.clone()),
        )?;
        let contract = existing_execution.map_or_else(
            || {
                crate::workflow::known_action_spec(assignment.action())
                    .map(|spec| spec.completion_contract())
                    .ok_or_else(|| conflict("role action is not known to this binary"))
            },
            |(_, execution)| Ok(execution.contract()),
        )?;
        let execution = ExecutionRecord::new(
            execution_reference.clone(),
            contract,
            existing_execution.map_or_else(
                || {
                    crate::workflow::known_action_spec(assignment.action())
                        .map(|spec| spec.target())
                        .expect("current role action was resolved above")
                },
                |(_, execution)| execution.target_kind(),
            ),
            ExecutionAssignment::Role(assignment.clone()),
        )?;
        let existing = existing_execution.map(|(_, execution)| {
            rows.executions
                .get(execution.reference())
                .expect("resolved execution remains present")
                .1
        });
        let document = resolve_document(
            persistence,
            domain,
            existing,
            crate::codec::canonical_json(
                EXECUTION_DOCUMENT,
                &PersistedExecution::from_record(&execution, &|evidence| {
                    evidence_completion(rows, key, evidence)
                })?,
            )?,
            "execution",
            &mut prepared,
        )?;
        facts.insert(execution_fact(&execution_reference, document)?);
        if let Some(submission) = record.submission() {
            let completion_reference = CompletionReference::new(execution_reference.clone());
            let existing_completion = rows.completions.get(&completion_reference);
            let completed_at = existing_completion.map_or_else(
                || next_project_epoch(domain, key),
                |(completion, _, _)| Ok(completion.completed_at()),
            )?;
            let persisted = PersistedCompletion::from_role(submission, record.basis_after());
            let outcome_document = resolve_document(
                persistence,
                domain,
                existing_completion.map(|(_, reference, _)| *reference),
                crate::codec::canonical_json(COMPLETION_DOCUMENT, &persisted)?,
                "completion",
                &mut prepared,
            )?;
            facts.insert(completion_fact(
                &completion_reference,
                completed_at,
                outcome_document,
            )?);
        }
    }

    for record in projection.effects() {
        let assignment = record.assignment();
        let checkout = assignment.checkout();
        let existing_execution = effect_execution(rows, key, checkout);
        let execution_reference = existing_execution.map_or_else(
            || {
                next_project_epoch(domain, key)
                    .map(|epoch| ExecutionReference::new(key.clone(), epoch))
            },
            |(reference, _)| Ok(reference.clone()),
        )?;
        let contract = existing_execution.map_or_else(
            || {
                crate::workflow::known_action_spec(assignment.action())
                    .map(|spec| spec.completion_contract())
                    .ok_or_else(|| conflict("effect action is not known to this binary"))
            },
            |(_, execution)| Ok(execution.contract()),
        )?;
        let execution = ExecutionRecord::new(
            execution_reference.clone(),
            contract,
            existing_execution.map_or_else(
                || {
                    crate::workflow::known_action_spec(assignment.action())
                        .map(|spec| spec.target())
                        .expect("current effect action was resolved above")
                },
                |(_, execution)| execution.target_kind(),
            ),
            ExecutionAssignment::ManagedEffect(assignment.clone()),
        )?;
        let existing = existing_execution.map(|(_, execution)| {
            rows.executions
                .get(execution.reference())
                .expect("resolved execution remains present")
                .1
        });
        let document = resolve_document(
            persistence,
            domain,
            existing,
            crate::codec::canonical_json(
                EXECUTION_DOCUMENT,
                &PersistedExecution::from_record(&execution, &|evidence| {
                    evidence_completion(rows, key, evidence)
                })?,
            )?,
            "execution",
            &mut prepared,
        )?;
        facts.insert(execution_fact(&execution_reference, document)?);
        if let Some(submission) = record.submission() {
            let completion_reference = CompletionReference::new(execution_reference.clone());
            let existing_completion = rows.completions.get(&completion_reference);
            let completed_at = existing_completion.map_or_else(
                || next_project_epoch(domain, key),
                |(completion, _, _)| Ok(completion.completed_at()),
            )?;
            let basis_after = record
                .basis_after()
                .ok_or_else(|| corrupt("terminal effect omits its basis observation"))?;
            let persisted = PersistedCompletion::from_effect(submission, basis_after);
            let outcome_document = resolve_document(
                persistence,
                domain,
                existing_completion.map(|(_, reference, _)| *reference),
                crate::codec::canonical_json(COMPLETION_DOCUMENT, &persisted)?,
                "completion",
                &mut prepared,
            )?;
            facts.insert(completion_fact(
                &completion_reference,
                completed_at,
                outcome_document,
            )?);
        }
    }

    for (execution_reference, record) in lifecycle.attestations() {
        let completion_reference = CompletionReference::new(execution_reference.clone());
        let execution = ExecutionRecord::new(
            execution_reference.clone(),
            record.assignment().completion_contract(),
            record.assignment().target_kind(),
            ExecutionAssignment::Attestation(record.assignment().clone()),
        )?;
        let existing_execution = rows
            .executions
            .get(execution_reference)
            .map(|(_, document, _)| *document);
        let execution_document = resolve_document(
            persistence,
            domain,
            existing_execution,
            crate::codec::canonical_json(
                EXECUTION_DOCUMENT,
                &PersistedExecution::from_record(&execution, &|evidence| {
                    evidence_completion(rows, key, evidence)
                })?,
            )?,
            "execution",
            &mut prepared,
        )?;
        facts.insert(execution_fact(execution_reference, execution_document)?);

        let existing_completion = rows
            .completions
            .get(&completion_reference)
            .map(|(_, document, _)| *document);
        let completion_document = resolve_document(
            persistence,
            domain,
            existing_completion,
            crate::codec::canonical_json(
                COMPLETION_DOCUMENT,
                &PersistedCompletion::from_attestation(record.receipt(), record.basis_after()),
            )?,
            "completion",
            &mut prepared,
        )?;
        facts.insert(completion_fact(
            &completion_reference,
            record.receipt().attested_at(),
            completion_document,
        )?);
    }

    for resolution in projection.resolutions() {
        let identity = (key.clone(), resolution.finding());
        let existing = rows
            .resolutions
            .get(&identity)
            .map(|(_, _, _, reference, _)| *reference);
        let result_epoch = rows.resolutions.get(&identity).map_or_else(
            || next_project_epoch(domain, key),
            |(_, _, epoch, _, _)| Ok(*epoch),
        )?;
        let record = lifecycle
            .resolution_record(resolution.finding())
            .ok_or_else(|| corrupt("lifecycle projection lost a resolution binding"))?;
        let bound_in = record
            .bound_in()
            .ok_or_else(|| corrupt("finding resolution lacks its planning-revision binding"))?;
        let document = resolve_document(
            persistence,
            domain,
            existing,
            crate::codec::canonical_json(
                FINDING_RESOLUTION_DOCUMENT,
                &PersistedFindingResolution {
                    resolution: resolution.clone(),
                    bound_in,
                },
            )?,
            "finding resolution",
            &mut prepared,
        )?;
        facts.insert(finding_resolution_fact(
            key,
            resolution,
            bound_in,
            result_epoch,
            document,
        )?);
    }
    Ok((facts, prepared))
}

pub(super) fn lifecycle_basis_producer(
    planning: &ProjectPlanning,
    projection: &LifecycleProjection,
    lifecycle: &LifecycleState,
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    state: &LifecycleBasisState,
    purge_target: Option<PlanningPath>,
) -> Result<LifecycleBasisProducer> {
    let mut producers = Vec::new();
    for record in projection.role_attempts() {
        let attempt = record.assignment().attempt();
        let Some((execution, _)) = role_execution(rows, key, attempt) else {
            continue;
        };
        let completion = CompletionReference::new(execution.clone());
        if rows.completions.contains_key(&completion) {
            continue;
        }
        if record.basis_after().and_then(basis_state_after).as_ref() == Some(state) {
            producers.push(LifecycleBasisProducer::Completion(completion));
        }
    }
    for (execution, record) in lifecycle.attestations() {
        let completion = CompletionReference::new(execution.clone());
        if rows.completions.contains_key(&completion) {
            continue;
        }
        if record.basis_after().and_then(basis_state_after).as_ref() == Some(state) {
            producers.push(LifecycleBasisProducer::Completion(completion));
        }
    }
    for record in projection.effects() {
        let checkout = record.assignment().checkout();
        let Some((execution, _)) = effect_execution(rows, key, checkout) else {
            continue;
        };
        let completion = CompletionReference::new(execution.clone());
        if rows.completions.contains_key(&completion) {
            continue;
        }
        if record.basis_after().and_then(basis_state_after).as_ref() == Some(state) {
            producers.push(LifecycleBasisProducer::Completion(completion));
        }
    }
    match producers.as_slice() {
        [producer] => return Ok(producer.clone()),
        [] => {}
        _ => {
            return Err(conflict(
                "multiple terminal owners claim one lifecycle basis transition",
            ));
        }
    }

    let LifecycleBasisState::Current(authority) = state else {
        return Err(conflict("lifecycle basis transition has no terminal owner"));
    };
    if let Some(target) = purge_target {
        let previous = rows
            .basis_current
            .get(key)
            .and_then(|(revision, _, _)| rows.basis_history.get(&(key.clone(), *revision)))
            .and_then(|(state, _, _, _, _)| match state {
                LifecycleBasisState::Current(authority) => Some(authority.clone()),
                LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => None,
            })
            .ok_or_else(|| conflict("purge lifecycle checkpoint lacks prior current authority"))?;
        let accepted_source = planning
            .accepted_source_basis()
            .ok_or_else(|| conflict("purge planning checkpoint lacks source authority"))?;
        let surviving_scopes = accepted_source
            .revisions()
            .iter()
            .map(|revision| revision.scope().clone())
            .collect::<Vec<_>>();
        let expected = previous.implementation_source().subset(&surviving_scopes)?;
        if target.project() != key.project()
            || target == PlanningPath::from(key.project())
            || expected != *authority.implementation_source()
            || authority.finalization_source().is_some()
        {
            return Err(conflict(
                "purge lifecycle reconciliation does not match surviving planning authority",
            ));
        }
        let (project_revision, draft_revision, _) = planning
            .purge_checkpoints()
            .last()
            .ok_or_else(|| conflict("purge lifecycle checkpoint lacks a planning checkpoint"))?;
        return Ok(LifecycleBasisProducer::Checkpoint {
            project_revision,
            draft_revision,
            previous: Box::new(previous),
        });
    }
    let revision = planning.accepted_revision().ok_or_else(|| {
        conflict("planning reconciliation requires an accepted candidate generation")
    })?;
    if planning.accepted_source_basis() != Some(authority.implementation_source())
        || authority.finalization_source().is_some()
    {
        return Err(conflict(
            "planning reconciliation does not match accepted source authority",
        ));
    }
    Ok(LifecycleBasisProducer::Planning(CandidateReference::new(
        key.project(),
        revision,
    )))
}

pub(crate) fn execution_fact(
    reference: &ExecutionReference,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Execution,
        [
            workspace_value(reference.project().workspace()),
            Value::Text(reference.project().project().to_string()),
            Value::U64(reference.opened_at().get()),
            document.to_value(),
        ],
    )
}

pub(crate) fn lifecycle_basis_pointer_fact(
    key: &ProjectKey,
    revision: u64,
    result_epoch: ProjectEpoch,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::LifecycleBasis,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::U64(revision),
            Value::U64(result_epoch.get()),
        ],
    )
}

pub(crate) fn lifecycle_basis_revision_fact(
    key: &ProjectKey,
    revision: u64,
    established_epoch: ProjectEpoch,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::LifecycleBasisRevision,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::U64(revision),
            Value::U64(established_epoch.get()),
            document.to_value(),
        ],
    )
}

pub(crate) fn completion_fact(
    reference: &CompletionReference,
    completed_at: ProjectEpoch,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Completion,
        [
            workspace_value(reference.execution().project().workspace()),
            Value::Text(reference.execution().project().project().to_string()),
            Value::U64(reference.execution().opened_at().get()),
            Value::U64(completed_at.get()),
            document.to_value(),
        ],
    )
}

pub(crate) fn finding_resolution_fact(
    key: &ProjectKey,
    resolution: &FindingResolution,
    bound_in: crate::ProjectRevision,
    result_epoch: ProjectEpoch,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::FindingResolution,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(resolution.finding().review().to_string()),
            Value::U64(u64::from(resolution.finding().number().get())),
            Value::U64(u64::from(bound_in.get())),
            Value::U64(result_epoch.get()),
            document.to_value(),
        ],
    )
}

pub(super) fn lifecycle_facts(
    domain: &DomainState,
    key: &ProjectKey,
) -> Result<BTreeSet<AuthoritativeFact>> {
    domain
        .facts()
        .filter_map(|fact| match lifecycle_fact_belongs_to_project(fact, key) {
            Ok(true) => Some(Ok(fact.clone())),
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        })
        .collect()
}

pub(super) fn lifecycle_fact_belongs_to_project(
    fact: &AuthoritativeFact,
    key: &ProjectKey,
) -> Result<bool> {
    match fact.relation() {
        Relation::LifecycleBasis
        | Relation::LifecycleBasisRevision
        | Relation::Execution
        | Relation::Completion
        | Relation::FindingResolution => {
            let fields = fact.fields();
            Ok(project_key(&fields[0], &fields[1], "lifecycle fact")? == *key)
        }
        Relation::StorageContract
        | Relation::WorkspaceEpoch
        | Relation::RepositoryAttachment
        | Relation::ProjectEpoch
        | Relation::ProjectState
        | Relation::Draft
        | Relation::Candidate
        | Relation::Selection
        | Relation::PlanningDocument
        | Relation::NamedReference
        | Relation::Dependency
        | Relation::Lineage
        | Relation::PurgeBaseline
        | Relation::GitBasis
        | Relation::GitBasisOwner
        | Relation::GitBasisRetired => Ok(false),
    }
}

pub(super) fn lifecycle_document<T>(
    domain: &DomainState,
    reference: DocumentReference,
    type_name: &'static str,
    label: &str,
) -> Result<T>
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let value = domain
        .document(reference)
        .ok_or_else(|| corrupt(format!("{label} document is missing")))?;
    crate::codec::decode_canonical_json(value, type_name, label)
}
