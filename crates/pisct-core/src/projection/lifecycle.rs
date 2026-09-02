use std::collections::{BTreeMap, BTreeSet};

use pisct_state_machine::Value;
use serde::{Deserialize, Serialize};

use crate::{
    ActionKind, AdjudicationDecision, AssignmentEvidence, CandidateReference, CoreError,
    EffectAssignment, EffectAttemptNumber, EffectCheckout, EffectRecord, EffectResult,
    EffectSubmission, ErrorKind, FindingNumber, FindingResolution, LifecycleProjection, Phase,
    PlanningPath, ProjectEpoch, ProjectKey, ProjectPlanning, RepositoryKey, Result, RoleAssignment,
    RoleAttemptPath, RoleAttemptRecord, RoleSubmission, VersionDecision,
    codec::Relation,
    lifecycle::{BasisObservation, LifecycleBasisAuthority, LifecycleBasisState, LifecycleState},
    persistence::{Persistence, PreparedDocument},
    repository::{RepositoryLedger, RepositorySpanBasis, RepositorySpanEvidence},
    state::{AuthoritativeFact, DocumentReference, DomainState},
};

use super::common::{
    conflict, corrupt, document_reference, finding_number, insert_unique, next_project_epoch,
    project_epoch, project_key, resolve_document, revision_path, role_attempt, unsigned,
    workspace_value,
};

const LIFECYCLE_BASIS_DOCUMENT: &str = "pisct.core.v2.lifecycle_basis";
const ROLE_ASSIGNMENT_DOCUMENT: &str = "pisct.core.v2.role_assignment";
const ROLE_SUBMISSION_DOCUMENT: &str = "pisct.core.v2.role_submission";
const EFFECT_ASSIGNMENT_DOCUMENT: &str = "pisct.core.v2.effect_assignment";
const EFFECT_SUBMISSION_DOCUMENT: &str = "pisct.core.v2.effect_submission";
const FINDING_RESOLUTION_DOCUMENT: &str = "pisct.core.v2.finding_resolution";
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum LifecycleBasisProducer {
    Initial,
    Role(RoleAttemptPath),
    Effect(EffectCheckout),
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
struct PersistedRoleAssignment {
    assignment: RoleAssignment,
    repository_spans: Box<[RepositorySpanBasis]>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedRoleOutcome {
    submission: RoleSubmission,
    basis_after: Option<BasisObservation>,
    repository_spans: Box<[RepositorySpanEvidence]>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedEffectAssignment {
    assignment: EffectAssignment,
    repository_spans: Box<[RepositorySpanBasis]>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedEffectOutcome {
    submission: EffectSubmission,
    basis_after: BasisObservation,
    repository_spans: Box<[RepositorySpanEvidence]>,
}

pub(crate) fn encode_role_outcome_document(
    submission: &RoleSubmission,
    basis_after: Option<&BasisObservation>,
) -> Result<Value> {
    crate::codec::canonical_json(
        ROLE_SUBMISSION_DOCUMENT,
        &PersistedRoleOutcome {
            submission: submission.clone(),
            basis_after: basis_after.cloned(),
            repository_spans: submission.repository_spans().into(),
        },
    )
}

type AttemptOutcomeRow = (
    RoleSubmission,
    Option<BasisObservation>,
    ProjectEpoch,
    DocumentReference,
    AuthoritativeFact,
);

type EffectOutcomeRow = (
    EffectSubmission,
    BasisObservation,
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

type LifecycleCrosslinkFacts = (
    BTreeSet<AuthoritativeFact>,
    BTreeSet<AuthoritativeFact>,
    BTreeSet<AuthoritativeFact>,
    BTreeSet<AuthoritativeFact>,
);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct DecodedLifecycleRows {
    pub(super) basis_current: BTreeMap<ProjectKey, (u64, ProjectEpoch, AuthoritativeFact)>,
    pub(super) basis_history: BTreeMap<(ProjectKey, u64), LifecycleBasisHistoryRow>,
    pub(super) attempts: BTreeMap<
        (ProjectKey, RoleAttemptPath),
        (
            RoleAssignment,
            ProjectEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    pub(super) attempt_outcomes: BTreeMap<(ProjectKey, RoleAttemptPath), AttemptOutcomeRow>,
    pub(super) effects: BTreeMap<
        (ProjectKey, EffectCheckout),
        (
            EffectAssignment,
            ProjectEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    pub(super) effect_outcomes: BTreeMap<(ProjectKey, EffectCheckout), EffectOutcomeRow>,
    pub(super) resolutions: BTreeMap<
        (ProjectKey, crate::FindingReference),
        (
            FindingResolution,
            ProjectEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    pub(super) reviews: BTreeSet<AuthoritativeFact>,
    pub(super) findings: BTreeSet<AuthoritativeFact>,
    pub(super) adjudications: BTreeSet<AuthoritativeFact>,
    pub(super) version_decisions: BTreeSet<AuthoritativeFact>,
    /// Source-plane transitions produced by confirmed planning rather than a
    /// terminal lifecycle owner. Rebuild binds these to immutable confirmed
    /// candidate source selections.
    pub(super) planning_reconciliations:
        BTreeMap<(ProjectKey, u64), (CandidateReference, LifecycleBasisAuthority)>,
}

/// Exact normalized lifecycle authority reconstructed beside planning.
pub(crate) fn rebuild_lifecycle(
    domain: &DomainState,
    projects: &BTreeMap<ProjectKey, ProjectPlanning>,
) -> Result<BTreeMap<ProjectKey, LifecycleState>> {
    let rows = decode_lifecycle_rows(domain)?;
    validate_planning_reconciliations(&rows, projects)?;
    let mut rebuilt = BTreeMap::new();
    for key in projects.keys() {
        let projection = lifecycle_projection_for(domain, &rows, key)?;
        let state = LifecycleState::from_projection(&projection, domain.limits())?;
        rebuilt.insert(key.clone(), state);
    }
    for key in lifecycle_project_keys(&rows) {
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
            ..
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
                project == *project_revision
                    && draft == *draft_revision
                    && source == authority.implementation_source()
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
pub(crate) fn validate_lifecycle_basis_history_sources(
    domain: &DomainState,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
) -> Result<()> {
    let rows = decode_lifecycle_rows(domain)?;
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
    let mut rows = DecodedLifecycleRows::default();
    for fact in domain.facts() {
        let fields = fact.fields();
        match fact.relation() {
            Relation::LifecycleBasis => {
                let key = project_key(&fields[0], &fields[1], "lifecycle basis")?;
                let revision = unsigned(&fields[2], "lifecycle basis revision")?;
                let result_epoch = project_epoch(&fields[3], "lifecycle basis result epoch")?;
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
            Relation::Attempt => {
                let key = project_key(&fields[0], &fields[1], "role attempt")?;
                let attempt = role_attempt(&fields[2], "role attempt")?;
                let result_epoch = project_epoch(&fields[3], "role checkout result epoch")?;
                let document = document_reference(&fields[4], "role assignment")?;
                let persisted = lifecycle_document::<PersistedRoleAssignment>(
                    domain,
                    document,
                    ROLE_ASSIGNMENT_DOCUMENT,
                    "role assignment",
                )?;
                let assignment = persisted
                    .assignment
                    .with_repository_spans(persisted.repository_spans.into_vec())?;
                if assignment.attempt() != attempt || assignment.target().project() != key.project()
                {
                    return Err(corrupt("role-attempt row and assignment disagree"));
                }
                insert_unique(
                    &mut rows.attempts,
                    (key, attempt),
                    (assignment, result_epoch, document, fact.clone()),
                    "role attempt",
                )?;
            }
            Relation::AttemptOutcome => {
                let key = project_key(&fields[0], &fields[1], "role outcome")?;
                let attempt = role_attempt(&fields[2], "role outcome attempt")?;
                let result_epoch = project_epoch(&fields[3], "role outcome result epoch")?;
                let document = document_reference(&fields[4], "role outcome")?;
                let outcome = lifecycle_document::<PersistedRoleOutcome>(
                    domain,
                    document,
                    ROLE_SUBMISSION_DOCUMENT,
                    "role outcome",
                )?;
                let submission = outcome
                    .submission
                    .with_repository_spans(outcome.repository_spans.into_vec())?;
                if submission.attempt() != attempt {
                    return Err(corrupt("role-outcome row and submission disagree"));
                }
                insert_unique(
                    &mut rows.attempt_outcomes,
                    (key, attempt),
                    (
                        submission,
                        outcome.basis_after,
                        result_epoch,
                        document,
                        fact.clone(),
                    ),
                    "role outcome",
                )?;
            }
            Relation::Effect => {
                let (key, checkout) = effect_identity(fields, "effect checkout")?;
                let result_epoch = project_epoch(&fields[5], "effect checkout result epoch")?;
                let document = document_reference(&fields[6], "effect assignment")?;
                let persisted = lifecycle_document::<PersistedEffectAssignment>(
                    domain,
                    document,
                    EFFECT_ASSIGNMENT_DOCUMENT,
                    "effect assignment",
                )?;
                let assignment = persisted
                    .assignment
                    .with_repository_spans(persisted.repository_spans.into_vec())?;
                if assignment.checkout() != checkout {
                    return Err(corrupt("effect row and assignment disagree"));
                }
                insert_unique(
                    &mut rows.effects,
                    (key, checkout),
                    (assignment, result_epoch, document, fact.clone()),
                    "effect checkout",
                )?;
            }
            Relation::EffectOutcome => {
                let (key, checkout) = effect_identity(fields, "effect outcome")?;
                let result_epoch = project_epoch(&fields[5], "effect outcome result epoch")?;
                let document = document_reference(&fields[6], "effect outcome")?;
                let outcome = lifecycle_document::<PersistedEffectOutcome>(
                    domain,
                    document,
                    EFFECT_SUBMISSION_DOCUMENT,
                    "effect outcome",
                )?;
                let submission = outcome
                    .submission
                    .restore_repository_spans(outcome.repository_spans.into_vec())?;
                if submission.outcome().checkout() != checkout {
                    return Err(corrupt("effect-outcome row and submission disagree"));
                }
                insert_unique(
                    &mut rows.effect_outcomes,
                    (key, checkout),
                    (
                        submission,
                        outcome.basis_after,
                        result_epoch,
                        document,
                        fact.clone(),
                    ),
                    "effect outcome",
                )?;
            }
            Relation::FindingResolution => {
                let key = project_key(&fields[0], &fields[1], "finding resolution")?;
                let review = role_attempt(&fields[2], "finding resolution review")?;
                let number = finding_number(&fields[3], "finding resolution number")?;
                let finding = crate::FindingReference::new(review, number)
                    .map_err(|error| corrupt(format!("invalid finding resolution key: {error}")))?;
                let result_epoch = project_epoch(&fields[4], "finding resolution result epoch")?;
                let document = document_reference(&fields[5], "finding resolution")?;
                let resolution = lifecycle_document::<FindingResolution>(
                    domain,
                    document,
                    FINDING_RESOLUTION_DOCUMENT,
                    "finding resolution",
                )?;
                if resolution.finding() != finding {
                    return Err(corrupt("finding-resolution row and document disagree"));
                }
                insert_unique(
                    &mut rows.resolutions,
                    (key, finding),
                    (resolution, result_epoch, document, fact.clone()),
                    "finding resolution",
                )?;
            }
            Relation::LifecycleReview => {
                rows.reviews.insert(fact.clone());
            }
            Relation::LifecycleFinding => {
                rows.findings.insert(fact.clone());
            }
            Relation::Adjudication => {
                rows.adjudications.insert(fact.clone());
            }
            Relation::VersionDecision => {
                rows.version_decisions.insert(fact.clone());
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

    for identity in rows.attempt_outcomes.keys() {
        let (assignment, checkout_epoch, _, _) = rows
            .attempts
            .get(identity)
            .ok_or_else(|| corrupt("role outcome has no frozen assignment"))?;
        let (submission, observation, outcome_epoch, _, _) = rows
            .attempt_outcomes
            .get(identity)
            .expect("iterated outcome remains present");
        if outcome_epoch <= checkout_epoch {
            return Err(corrupt(
                "role outcome epoch does not follow its frozen assignment",
            ));
        }
        RoleAttemptRecord::new(
            assignment.clone(),
            Some(submission.clone()),
            observation.clone(),
        )?;
    }
    for identity in rows.effect_outcomes.keys() {
        let (assignment, checkout_epoch, _, _) = rows
            .effects
            .get(identity)
            .ok_or_else(|| corrupt("effect outcome has no frozen checkout"))?;
        let (submission, observation, outcome_epoch, _, _) = rows
            .effect_outcomes
            .get(identity)
            .expect("iterated outcome remains present");
        if outcome_epoch <= checkout_epoch {
            return Err(corrupt(
                "effect outcome epoch does not follow its frozen checkout",
            ));
        }
        EffectRecord::new(
            assignment.clone(),
            Some(submission.clone()),
            Some(observation.clone()),
        )?;
    }
    rows.planning_reconciliations = validate_basis_history(&rows)?;
    let (reviews, findings, adjudications, versions) = lifecycle_crosslink_facts(&rows)?;
    if rows.reviews != reviews
        || rows.findings != findings
        || rows.adjudications != adjudications
        || rows.version_decisions != versions
    {
        return Err(corrupt(
            "lifecycle review, finding, adjudication, or version cross-links are incomplete",
        ));
    }
    for key in lifecycle_project_keys(&rows) {
        let has_lifecycle_history =
            rows.attempts
                .iter()
                .any(|((candidate, _), (assignment, _, _, _))| {
                    candidate == &key
                        && matches!(assignment.evidence(), AssignmentEvidence::Lifecycle(_))
                })
                || rows.effects.keys().any(|(candidate, _)| candidate == &key)
                || rows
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
    for ((key, attempt), (submission, observation, epoch, _, _)) in &rows.attempt_outcomes {
        let Some(observation) = observation else {
            continue;
        };
        let observation = TerminalObservation {
            producer: LifecycleBasisProducer::Role(*attempt),
            state: basis_state_after(observation),
            must_preserve_basis: !crate::lifecycle::role_submission_semantically_accepted(Some(
                submission,
            )),
        };
        if observations
            .insert((key.clone(), *epoch), observation)
            .is_some()
        {
            return Err(corrupt(
                "multiple lifecycle owners claim one terminal-observation epoch",
            ));
        }
    }
    for ((key, checkout), (submission, observation, epoch, _, _)) in &rows.effect_outcomes {
        let observation = TerminalObservation {
            producer: LifecycleBasisProducer::Effect(*checkout),
            state: basis_state_after(observation),
            must_preserve_basis: !crate::lifecycle::effect_submission_semantically_accepted(Some(
                submission,
            )),
        };
        if observations
            .insert((key.clone(), *epoch), observation)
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
                LifecycleBasisProducer::Role(_) | LifecycleBasisProducer::Effect(_) => {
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
    for ((attempt_key, attempt), (assignment, _, _, _)) in &rows.attempts {
        if attempt_key != key {
            continue;
        }
        let submission = rows
            .attempt_outcomes
            .get(&(key.clone(), *attempt))
            .map(|(submission, observation, _, _, _)| (submission.clone(), observation.clone()));
        let (submission, observation) = submission
            .map_or((None, None), |(submission, observation)| {
                (Some(submission), observation)
            });
        role_attempts.push(RoleAttemptRecord::new(
            assignment.clone(),
            submission,
            observation,
        )?);
    }
    let mut effects = Vec::new();
    for ((effect_key, checkout), (assignment, _, _, _)) in &rows.effects {
        if effect_key != key {
            continue;
        }
        let submission = rows
            .effect_outcomes
            .get(&(key.clone(), *checkout))
            .map(|(submission, observation, _, _, _)| (submission.clone(), observation.clone()));
        let (submission, observation) = submission
            .map_or((None, None), |(submission, observation)| {
                (Some(submission), Some(observation))
            });
        effects.push(EffectRecord::new(
            assignment.clone(),
            submission,
            observation,
        )?);
    }
    let resolutions = rows
        .resolutions
        .iter()
        .filter(|((resolution_key, _), _)| resolution_key == key)
        .map(|(_, (resolution, _, _, _))| resolution.clone())
        .collect::<Vec<_>>();
    LifecycleProjection::new(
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
        .chain(rows.attempts.keys().map(|(key, _)| key.clone()))
        .chain(rows.attempt_outcomes.keys().map(|(key, _)| key.clone()))
        .chain(rows.effects.keys().map(|(key, _)| key.clone()))
        .chain(rows.effect_outcomes.keys().map(|(key, _)| key.clone()))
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

pub(crate) fn role_checkout_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    attempt: RoleAttemptPath,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(rows
        .attempts
        .get(&(key.clone(), attempt))
        .map(|(_, epoch, _, _)| *epoch))
}

pub(crate) fn role_outcome_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    attempt: RoleAttemptPath,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(rows
        .attempt_outcomes
        .get(&(key.clone(), attempt))
        .map(|(_, _, epoch, _, _)| *epoch))
}

pub(crate) fn effect_checkout_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    checkout: EffectCheckout,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(rows
        .effects
        .get(&(key.clone(), checkout))
        .map(|(_, epoch, _, _)| *epoch))
}

pub(crate) fn effect_outcome_epoch(
    domain: &DomainState,
    key: &ProjectKey,
    checkout: EffectCheckout,
) -> Result<Option<ProjectEpoch>> {
    let rows = decode_lifecycle_rows(domain)?;
    Ok(rows
        .effect_outcomes
        .get(&(key.clone(), checkout))
        .map(|(_, _, epoch, _, _)| *epoch))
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
        .map(|(_, epoch, _, _)| *epoch))
}

pub(super) fn lifecycle_locked_prefixes(
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
) -> BTreeSet<crate::PlanningPath> {
    let mut locked = BTreeSet::new();
    for (attempt_key, attempt) in rows.attempts.keys() {
        if attempt_key != key {
            continue;
        }
        let mut path = Some(attempt.revision().path());
        while let Some(current) = path {
            locked.insert(current);
            path = current.parent();
        }
    }
    locked
}

pub(super) fn desired_lifecycle(
    persistence: &Persistence,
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
                    LifecycleBasisProducer::Role(attempt) => projection
                        .role_attempts()
                        .iter()
                        .any(|record| record.assignment().attempt() == *attempt),
                    LifecycleBasisProducer::Effect(checkout) => projection
                        .effects()
                        .iter()
                        .any(|record| record.assignment().checkout() == *checkout),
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
        let identity = (key.clone(), attempt);
        let existing = rows
            .attempts
            .get(&identity)
            .map(|(_, _, reference, _)| *reference);
        let result_epoch = rows.attempts.get(&identity).map_or_else(
            || next_project_epoch(domain, key),
            |(_, epoch, _, _)| Ok(*epoch),
        )?;
        let document = resolve_document(
            persistence,
            domain,
            existing,
            crate::codec::canonical_json(
                ROLE_ASSIGNMENT_DOCUMENT,
                &PersistedRoleAssignment {
                    assignment: assignment.clone(),
                    repository_spans: assignment.repository_spans().into(),
                },
            )?,
            "role assignment",
            &mut prepared,
        )?;
        facts.insert(role_fact(
            Relation::Attempt,
            key,
            attempt,
            result_epoch,
            document,
        )?);
        if let Some(submission) = record.submission() {
            let existing = rows
                .attempt_outcomes
                .get(&identity)
                .map(|(_, _, _, reference, _)| *reference);
            let result_epoch = rows.attempt_outcomes.get(&identity).map_or_else(
                || next_project_epoch(domain, key),
                |(_, _, epoch, _, _)| Ok(*epoch),
            )?;
            let outcome_document = resolve_document(
                persistence,
                domain,
                existing,
                encode_role_outcome_document(submission, record.basis_after())?,
                "role outcome",
                &mut prepared,
            )?;
            facts.insert(role_fact(
                Relation::AttemptOutcome,
                key,
                attempt,
                result_epoch,
                outcome_document,
            )?);
            match submission {
                RoleSubmission::Review(decision) => {
                    facts.insert(lifecycle_review_fact(
                        key,
                        assignment.action(),
                        decision.attempt(),
                        outcome_document,
                    )?);
                    for finding in decision.findings() {
                        facts.insert(lifecycle_finding_fact(
                            key,
                            decision.attempt(),
                            finding.number(),
                            outcome_document,
                        )?);
                    }
                }
                RoleSubmission::ArchitecturalReview(decision) => {
                    facts.insert(lifecycle_review_fact(
                        key,
                        assignment.action(),
                        decision.attempt(),
                        outcome_document,
                    )?);
                    for finding in decision.findings() {
                        facts.insert(lifecycle_finding_fact(
                            key,
                            decision.attempt(),
                            finding.number(),
                            outcome_document,
                        )?);
                    }
                }
                RoleSubmission::Adjudication(decision) => {
                    facts.insert(adjudication_fact(key, decision, outcome_document)?);
                }
                RoleSubmission::Implementation(_) | RoleSubmission::Returned { .. } => {}
            }
        }
    }

    for record in projection.effects() {
        let assignment = record.assignment();
        let checkout = assignment.checkout();
        let identity = (key.clone(), checkout);
        let existing = rows
            .effects
            .get(&identity)
            .map(|(_, _, reference, _)| *reference);
        let result_epoch = rows.effects.get(&identity).map_or_else(
            || next_project_epoch(domain, key),
            |(_, epoch, _, _)| Ok(*epoch),
        )?;
        let document = resolve_document(
            persistence,
            domain,
            existing,
            crate::codec::canonical_json(
                EFFECT_ASSIGNMENT_DOCUMENT,
                &PersistedEffectAssignment {
                    assignment: assignment.clone(),
                    repository_spans: assignment.repository_spans().into(),
                },
            )?,
            "effect assignment",
            &mut prepared,
        )?;
        facts.insert(effect_fact(
            Relation::Effect,
            key,
            checkout,
            result_epoch,
            document,
        )?);
        if let Some(submission) = record.submission() {
            let existing = rows
                .effect_outcomes
                .get(&identity)
                .map(|(_, _, _, reference, _)| *reference);
            let result_epoch = rows.effect_outcomes.get(&identity).map_or_else(
                || next_project_epoch(domain, key),
                |(_, _, epoch, _, _)| Ok(*epoch),
            )?;
            let persisted = PersistedEffectOutcome {
                submission: submission.clone(),
                basis_after: record
                    .basis_after()
                    .cloned()
                    .ok_or_else(|| corrupt("terminal effect omits its basis observation"))?,
                repository_spans: submission.repository_spans().into(),
            };
            let outcome_document = resolve_document(
                persistence,
                domain,
                existing,
                crate::codec::canonical_json(EFFECT_SUBMISSION_DOCUMENT, &persisted)?,
                "effect outcome",
                &mut prepared,
            )?;
            facts.insert(effect_fact(
                Relation::EffectOutcome,
                key,
                checkout,
                result_epoch,
                outcome_document,
            )?);
            if let Some(EffectResult::Finalization(finalization)) = submission.result() {
                facts.insert(version_decision_fact(
                    key,
                    checkout,
                    finalization.version(),
                    outcome_document,
                )?);
            }
        }
    }

    for resolution in projection.resolutions() {
        let identity = (key.clone(), resolution.finding());
        let existing = rows
            .resolutions
            .get(&identity)
            .map(|(_, _, reference, _)| *reference);
        let result_epoch = rows.resolutions.get(&identity).map_or_else(
            || next_project_epoch(domain, key),
            |(_, epoch, _, _)| Ok(*epoch),
        )?;
        let document = resolve_document(
            persistence,
            domain,
            existing,
            crate::codec::canonical_json(FINDING_RESOLUTION_DOCUMENT, resolution)?,
            "finding resolution",
            &mut prepared,
        )?;
        facts.insert(finding_resolution_fact(
            key,
            resolution,
            result_epoch,
            document,
        )?);
    }
    Ok((facts, prepared))
}

pub(super) fn lifecycle_basis_producer(
    planning: &ProjectPlanning,
    projection: &LifecycleProjection,
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    state: &LifecycleBasisState,
    purge_target: Option<PlanningPath>,
) -> Result<LifecycleBasisProducer> {
    let mut producers = Vec::new();
    for record in projection.role_attempts() {
        let attempt = record.assignment().attempt();
        if rows.attempt_outcomes.contains_key(&(key.clone(), attempt)) {
            continue;
        }
        if record.basis_after().and_then(basis_state_after).as_ref() == Some(state) {
            producers.push(LifecycleBasisProducer::Role(attempt));
        }
    }
    for record in projection.effects() {
        let checkout = record.assignment().checkout();
        if rows.effect_outcomes.contains_key(&(key.clone(), checkout)) {
            continue;
        }
        if record.basis_after().and_then(basis_state_after).as_ref() == Some(state) {
            producers.push(LifecycleBasisProducer::Effect(checkout));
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
        if target.project() != key.project()
            || target == PlanningPath::from(key.project())
            || planning.accepted_source_basis() != Some(authority.implementation_source())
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
        let previous = rows
            .basis_current
            .get(key)
            .and_then(|(revision, _, _)| rows.basis_history.get(&(key.clone(), *revision)))
            .and_then(|(state, _, _, _, _)| match state {
                LifecycleBasisState::Current(authority) => Some(authority.clone()),
                LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => None,
            })
            .ok_or_else(|| conflict("purge lifecycle checkpoint lacks prior current authority"))?;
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

pub(super) fn role_fact(
    relation: Relation,
    key: &ProjectKey,
    attempt: RoleAttemptPath,
    result_epoch: ProjectEpoch,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        relation,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(attempt.to_string()),
            Value::U64(result_epoch.get()),
            document.to_value(),
        ],
    )
}

pub(super) fn lifecycle_basis_pointer_fact(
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

pub(super) fn lifecycle_basis_revision_fact(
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

pub(super) fn effect_fact(
    relation: Relation,
    key: &ProjectKey,
    checkout: EffectCheckout,
    result_epoch: ProjectEpoch,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        relation,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(checkout.target().to_string()),
            encode_action_kind(checkout.action()),
            Value::U64(u64::from(checkout.attempt().get())),
            Value::U64(result_epoch.get()),
            document.to_value(),
        ],
    )
}

pub(super) fn finding_resolution_fact(
    key: &ProjectKey,
    resolution: &FindingResolution,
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
        | Relation::Attempt
        | Relation::AttemptOutcome
        | Relation::Effect
        | Relation::EffectOutcome
        | Relation::LifecycleReview
        | Relation::LifecycleFinding
        | Relation::Adjudication
        | Relation::FindingResolution
        | Relation::VersionDecision => {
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

pub(super) fn effect_identity(
    fields: &[Value],
    label: &str,
) -> Result<(ProjectKey, EffectCheckout)> {
    let key = project_key(&fields[0], &fields[1], label)?;
    let target = revision_path(&fields[2], &format!("{label} target"))?;
    let action = decode_action_kind(&fields[3], &format!("{label} action"))?;
    let number = u32::try_from(unsigned(&fields[4], &format!("{label} attempt"))?)
        .map_err(|_| corrupt(format!("{label} attempt exceeds u32")))?;
    let attempt = EffectAttemptNumber::new(number)
        .map_err(|error| corrupt(format!("invalid {label} attempt: {error}")))?;
    let checkout = EffectCheckout::from_known(target, action, attempt)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))?;
    if checkout.target().path().project() != key.project() {
        return Err(corrupt(format!("{label} crosses project boundaries")));
    }
    Ok((key, checkout))
}

pub(super) fn lifecycle_crosslink_facts(
    rows: &DecodedLifecycleRows,
) -> Result<LifecycleCrosslinkFacts> {
    let mut reviews = BTreeSet::new();
    let mut findings = BTreeSet::new();
    let mut adjudications = BTreeSet::new();
    for ((key, attempt), (submission, _, _, document, _)) in &rows.attempt_outcomes {
        let assignment = &rows
            .attempts
            .get(&(key.clone(), *attempt))
            .ok_or_else(|| corrupt("role outcome has no assignment"))?
            .0;
        match submission {
            RoleSubmission::Review(decision) => {
                reviews.insert(lifecycle_review_fact(
                    key,
                    assignment.action(),
                    decision.attempt(),
                    *document,
                )?);
                for finding in decision.findings() {
                    findings.insert(lifecycle_finding_fact(
                        key,
                        decision.attempt(),
                        finding.number(),
                        *document,
                    )?);
                }
            }
            RoleSubmission::ArchitecturalReview(decision) => {
                reviews.insert(lifecycle_review_fact(
                    key,
                    assignment.action(),
                    decision.attempt(),
                    *document,
                )?);
                for finding in decision.findings() {
                    findings.insert(lifecycle_finding_fact(
                        key,
                        decision.attempt(),
                        finding.number(),
                        *document,
                    )?);
                }
            }
            RoleSubmission::Adjudication(decision) => {
                adjudications.insert(adjudication_fact(key, decision, *document)?);
            }
            RoleSubmission::Implementation(_) | RoleSubmission::Returned { .. } => {}
        }
    }

    let mut versions = BTreeSet::new();
    for ((key, checkout), (submission, _, _, document, _)) in &rows.effect_outcomes {
        if let Some(EffectResult::Finalization(finalization)) = submission.result() {
            versions.insert(version_decision_fact(
                key,
                *checkout,
                finalization.version(),
                *document,
            )?);
        }
    }
    Ok((reviews, findings, adjudications, versions))
}

pub(super) fn lifecycle_review_fact(
    key: &ProjectKey,
    action: ActionKind,
    attempt: RoleAttemptPath,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::LifecycleReview,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(attempt.to_string()),
            Value::Bytes(
                serde_json::to_vec(&action)
                    .map_err(|error| corrupt(format!("cannot encode action identity: {error}")))?,
            ),
            document.to_value(),
        ],
    )
}

pub(super) fn lifecycle_finding_fact(
    key: &ProjectKey,
    attempt: RoleAttemptPath,
    number: FindingNumber,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::LifecycleFinding,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(attempt.to_string()),
            Value::U64(u64::from(number.get())),
            document.to_value(),
        ],
    )
}

pub(super) fn adjudication_fact(
    key: &ProjectKey,
    decision: &AdjudicationDecision,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Adjudication,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(decision.attempt().to_string()),
            Value::Text(decision.finding().review().to_string()),
            Value::U64(u64::from(decision.finding().number().get())),
            document.to_value(),
        ],
    )
}

pub(super) fn version_decision_fact(
    key: &ProjectKey,
    checkout: EffectCheckout,
    _decision: &VersionDecision,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::VersionDecision,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(checkout.target().to_string()),
            Value::U64(u64::from(checkout.attempt().get())),
            document.to_value(),
        ],
    )
}

pub(super) fn encode_action_kind(action: ActionKind) -> Value {
    Value::Bytes(
        serde_json::to_vec(&action).expect("closed action kinds always serialize canonically"),
    )
}

pub(super) fn decode_action_kind(value: &Value, label: &str) -> Result<ActionKind> {
    let Value::Bytes(bytes) = value else {
        return Err(corrupt(format!("{label} is not a typed action kind")));
    };
    let decoded = serde_json::from_slice::<ActionKind>(bytes).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            format!("{label} is invalid"),
            error,
        )
    })?;
    let canonical = serde_json::to_vec(&decoded).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            format!("{label} cannot be re-encoded"),
            error,
        )
    })?;
    if canonical != *bytes {
        return Err(corrupt(format!("{label} is not canonical")));
    }
    Ok(decoded)
}
