//! Normalized persistence projection for reviewed planning authority.
//!
//! Database rows preserve immutable draft, candidate, document, review, and
//! finding history under natural identities. `ProjectPlanning` remains the
//! owner of planning invariants; this module only maps that owned model to and
//! from the closed storage relations.

use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
};

use pisct_state_machine::Value;
use serde::{Deserialize, Serialize};

use crate::{
    ActionKind, AdjudicationDecision, AssignmentEvidence, CandidateDisposition, CandidateHistory,
    CandidateReference, CoreError, Dependency, DraftRevision, EffectAssignment,
    EffectAttemptNumber, EffectCheckout, EffectRecord, EffectResult, EffectSubmission, ErrorKind,
    FindingNumber, FindingResolution, LifecycleProjection, Lineage, LineageKind, NamedReference,
    NamedReferenceSet, Phase, PlanningReviewEvidence, ProjectDraft, ProjectEpoch, ProjectKey,
    ProjectPath, ProjectPlanning, ProjectRevision, ReferenceName, RepositoryKey, Result,
    RevisionLocator, RevisionPath, RoleAssignment, RoleAttemptPath, RoleAttemptRecord,
    RoleSubmission, VersionDecision, WorkspaceName,
    codec::Relation,
    lifecycle::{BasisObservation, LifecycleBasisAuthority, LifecycleBasisState, LifecycleState},
    persistence::{Persistence, PreparedDocument, StateMutation},
    planning::{
        DraftDisposition, DraftHistory, PlanningProjection, PlanningProjectionParts,
        decode_document, decode_draft_plan, decode_frozen_candidate, encode_document,
        encode_draft_plan, encode_frozen_candidate,
    },
    repository::{RepositoryLedger, RepositorySpanBasis, RepositorySpanEvidence},
    state::{AuthoritativeFact, DocumentReference, DomainState, referenced_documents_in_facts},
};

const DRAFT_STATE_TYPE: &str = "pisct.core.v1.draft_state";
const CANDIDATE_STATE_TYPE: &str = "pisct.core.v1.candidate_state";
const LINEAGE_KIND_TYPE: &str = "pisct.core.v1.lineage_kind";
const LIFECYCLE_BASIS_DOCUMENT: &str = "pisct.core.v1.lifecycle_basis";
const ROLE_ASSIGNMENT_DOCUMENT: &str = "pisct.core.v1.role_assignment";
const ROLE_SUBMISSION_DOCUMENT: &str = "pisct.core.v1.role_submission";
const EFFECT_ASSIGNMENT_DOCUMENT: &str = "pisct.core.v1.effect_assignment";
const EFFECT_SUBMISSION_DOCUMENT: &str = "pisct.core.v1.effect_submission";
const FINDING_RESOLUTION_DOCUMENT: &str = "pisct.core.v1.finding_resolution";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum LifecycleBasisProducer {
    Initial,
    Role(RoleAttemptPath),
    Effect(EffectCheckout),
    Planning(CandidateReference),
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DraftState {
    Open,
    Replaced(DraftRevision),
    Abandoned,
    Consumed(CandidateReference),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CandidateState {
    Pending,
    Confirmed,
    Abandoned,
    SupersededBy(CandidateReference),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProjectStateRow {
    pub(crate) key: ProjectKey,
    pub(crate) accepted: Option<ProjectRevision>,
    pub(crate) archived: bool,
    pub(crate) fact: AuthoritativeFact,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DraftRow {
    pub(crate) key: ProjectKey,
    pub(crate) revision: DraftRevision,
    pub(crate) basis: Option<ProjectRevision>,
    pub(crate) document: DocumentReference,
    pub(crate) state: DraftState,
    pub(crate) fact: AuthoritativeFact,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CandidateRow {
    pub(crate) key: ProjectKey,
    pub(crate) revision: ProjectRevision,
    pub(crate) basis: Option<ProjectRevision>,
    pub(crate) source_draft: DraftRevision,
    pub(crate) document: DocumentReference,
    pub(crate) state: CandidateState,
    pub(crate) fact: AuthoritativeFact,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlanningDocumentRow {
    pub(crate) workspace: WorkspaceName,
    pub(crate) revision: RevisionPath,
    pub(crate) allocated_by: ProjectRevision,
    pub(crate) document: DocumentReference,
    pub(crate) fact: AuthoritativeFact,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct DecodedRows {
    pub(crate) projects: BTreeMap<ProjectKey, ProjectStateRow>,
    pub(crate) drafts: BTreeMap<(ProjectKey, DraftRevision), DraftRow>,
    pub(crate) candidates: BTreeMap<(ProjectKey, ProjectRevision), CandidateRow>,
    pub(crate) selections: BTreeMap<ProjectKey, BTreeSet<RevisionPath>>,
    pub(crate) documents: BTreeMap<(WorkspaceName, RevisionPath), PlanningDocumentRow>,
    pub(crate) references: BTreeMap<ProjectKey, BTreeMap<ReferenceName, RevisionLocator>>,
    pub(crate) dependencies: BTreeMap<ProjectKey, BTreeSet<Dependency>>,
    pub(crate) lineage: BTreeMap<ProjectKey, BTreeSet<Lineage>>,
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
    basis_current: BTreeMap<ProjectKey, (u64, ProjectEpoch, AuthoritativeFact)>,
    basis_history: BTreeMap<(ProjectKey, u64), LifecycleBasisHistoryRow>,
    attempts: BTreeMap<
        (ProjectKey, RoleAttemptPath),
        (
            RoleAssignment,
            ProjectEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    attempt_outcomes: BTreeMap<(ProjectKey, RoleAttemptPath), AttemptOutcomeRow>,
    effects: BTreeMap<
        (ProjectKey, EffectCheckout),
        (
            EffectAssignment,
            ProjectEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    effect_outcomes: BTreeMap<(ProjectKey, EffectCheckout), EffectOutcomeRow>,
    resolutions: BTreeMap<
        (ProjectKey, crate::FindingReference),
        (
            FindingResolution,
            ProjectEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    reviews: BTreeSet<AuthoritativeFact>,
    findings: BTreeSet<AuthoritativeFact>,
    adjudications: BTreeSet<AuthoritativeFact>,
    version_decisions: BTreeSet<AuthoritativeFact>,
    /// Source-plane transitions produced by confirmed planning rather than a
    /// terminal lifecycle owner. Rebuild binds these to immutable confirmed
    /// candidate source selections.
    planning_reconciliations:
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

fn validate_planning_reconciliations(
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
    Ok(())
}

fn validate_project_planning_reconciliations<'a>(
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

fn decode_lifecycle_rows(domain: &DomainState) -> Result<DecodedLifecycleRows> {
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
            | Relation::GitBasis => {}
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
        let expected_len = u64::try_from(revisions.len())
            .map_err(|_| corrupt("lifecycle basis revision count exceeds u64"))?;
        if revisions.iter().copied().ne(1..=expected_len) {
            return Err(corrupt(
                "lifecycle basis revision history is not contiguous",
            ));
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

fn validate_basis_history(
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
            if *revision != prior_revision + 1 {
                return Err(corrupt("lifecycle basis revisions are not contiguous"));
            }
            if *epoch <= prior_epoch {
                return Err(corrupt(
                    "lifecycle basis revision epochs are not strictly increasing",
                ));
            }
            if let LifecycleBasisProducer::Planning(candidate) = producer {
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
            } else if let Some(observed) = observations.remove(&(key.clone(), *epoch)) {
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
            } else {
                return Err(corrupt(format!(
                    "lifecycle basis revision {revision} has no matching producer"
                )));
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

fn basis_state_after(observation: &BasisObservation) -> Option<LifecycleBasisState> {
    match observation {
        BasisObservation::Known(basis) => Some(LifecycleBasisState::Current(basis.clone())),
        BasisObservation::Unknown => None,
    }
}

fn lifecycle_projection_for(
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

fn lifecycle_project_keys(rows: &DecodedLifecycleRows) -> BTreeSet<ProjectKey> {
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

fn lifecycle_locked_prefixes(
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

pub(crate) struct PreparedAuthorityProjection {
    mutation: StateMutation,
    projects: BTreeMap<ProjectKey, ProjectPlanning>,
    lifecycles: BTreeMap<ProjectKey, LifecycleState>,
}

impl PreparedAuthorityProjection {
    pub(crate) fn into_parts(
        self,
    ) -> (
        StateMutation,
        BTreeMap<ProjectKey, ProjectPlanning>,
        BTreeMap<ProjectKey, LifecycleState>,
    ) {
        (self.mutation, self.projects, self.lifecycles)
    }
}

/// Prepares and cross-validates one atomic planning+lifecycle project delta.
pub(crate) fn prepare_authority_project(
    persistence: &Persistence,
    domain: &DomainState,
    key: &ProjectKey,
    planning: Option<&ProjectPlanning>,
    lifecycle: Option<&LifecycleState>,
) -> Result<PreparedAuthorityProjection> {
    if planning.is_some() != lifecycle.is_some() {
        return Err(conflict(
            "planning and lifecycle authority must be created or removed together",
        ));
    }
    let current_projects = rebuild(domain)?;
    let current_lifecycles = rebuild_lifecycle(domain, &current_projects)?;
    let planning_rows = decode_rows(domain)?;
    let lifecycle_rows = decode_lifecycle_rows(domain)?;
    let current_facts = project_facts(domain, key)?
        .into_iter()
        .chain(lifecycle_facts(domain, key)?)
        .collect::<BTreeSet<_>>();
    let (mut desired_facts, mut documents) = match planning {
        Some(planning) => desired_project(persistence, domain, &planning_rows, key, planning)?,
        None => (BTreeSet::new(), Vec::new()),
    };
    if let Some(lifecycle) = lifecycle {
        let (lifecycle_facts, lifecycle_documents) = desired_lifecycle(
            persistence,
            domain,
            &lifecycle_rows,
            key,
            planning.expect("planning and lifecycle presence checked above"),
            lifecycle,
        )?;
        desired_facts.extend(lifecycle_facts);
        documents.extend(lifecycle_documents);
    }

    let mut mutation = StateMutation::new();
    for fact in current_facts.difference(&desired_facts) {
        mutation.retract_fact(fact.clone())?;
    }
    for fact in desired_facts.difference(&current_facts) {
        mutation.assert_fact(fact.clone())?;
    }
    for document in documents.iter().cloned() {
        mutation.create_document(document)?;
    }

    let mut facts = domain.cloned_facts();
    for fact in current_facts.difference(&desired_facts) {
        facts.remove(fact);
    }
    facts.extend(desired_facts);
    let mut values = domain.cloned_documents();
    for document in &documents {
        if values
            .insert(document.reference(), document.value().clone())
            .is_some()
        {
            return Err(conflict(
                "one atomic authority transition prepared a duplicate document identity",
            ));
        }
    }
    let referenced = referenced_documents_in_facts(&facts)?;
    values.retain(|reference, _| referenced.contains(reference));
    let proposed = DomainState::from_parts(domain.limits().clone(), facts, values)?;
    let rebuilt_projects = rebuild_with_epoch_policy(&proposed, false)?;
    let rebuilt_lifecycles = rebuild_lifecycle(&proposed, &rebuilt_projects)?;

    let mut expected_projects = current_projects;
    let mut expected_lifecycles = current_lifecycles;
    match (planning, lifecycle) {
        (Some(planning), Some(lifecycle)) => {
            expected_projects.insert(key.clone(), planning.clone());
            expected_lifecycles.insert(key.clone(), lifecycle.clone());
        }
        (None, None) => {
            expected_projects.remove(key);
            expected_lifecycles.remove(key);
        }
        _ => unreachable!("coupled authority checked above"),
    }
    if rebuilt_projects != expected_projects || rebuilt_lifecycles != expected_lifecycles {
        return Err(corrupt(
            "normalized planning+lifecycle rows do not rebuild proposed authority exactly",
        ));
    }
    Ok(PreparedAuthorityProjection {
        mutation,
        projects: expected_projects,
        lifecycles: expected_lifecycles,
    })
}

pub(crate) fn decode_rows(domain: &DomainState) -> Result<DecodedRows> {
    decode_rows_with_epoch_policy(domain, true)
}

fn decode_rows_with_epoch_policy(
    domain: &DomainState,
    require_epochs: bool,
) -> Result<DecodedRows> {
    let mut rows = DecodedRows::default();
    for fact in domain.facts() {
        match fact.relation() {
            Relation::ProjectState => decode_project_state(fact, &mut rows)?,
            Relation::Draft => decode_draft(fact, &mut rows)?,
            Relation::Candidate => decode_candidate(fact, &mut rows)?,
            Relation::Selection => decode_selection(fact, &mut rows)?,
            Relation::PlanningDocument => decode_planning_document(fact, &mut rows)?,
            Relation::NamedReference => decode_named_reference(fact, &mut rows)?,
            Relation::Dependency => decode_dependency(fact, &mut rows)?,
            Relation::Lineage => decode_lineage(fact, &mut rows)?,
            Relation::StorageContract | Relation::WorkspaceEpoch | Relation::ProjectEpoch => {}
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
            | Relation::VersionDecision => {}
            Relation::RepositoryAttachment | Relation::GitBasis => {}
        }
    }

    if require_epochs {
        for key in rows.projects.keys() {
            if domain.project_epoch(key).is_none() {
                return Err(corrupt(format!(
                    "project `{}/{}` has no project epoch",
                    key.workspace(),
                    key.project()
                )));
            }
            if domain.workspace_epoch(key.workspace()).is_none() {
                return Err(corrupt(format!(
                    "project `{}/{}` has no workspace epoch",
                    key.workspace(),
                    key.project()
                )));
            }
        }
    }
    ensure_no_orphan_project_rows(&rows)?;
    Ok(rows)
}

/// Rebuilds every planning aggregate from normalized natural-key rows and
/// exact immutable documents. No derived readiness or whole aggregate cache is
/// consulted.
pub(crate) fn rebuild(domain: &DomainState) -> Result<BTreeMap<ProjectKey, ProjectPlanning>> {
    rebuild_with_epoch_policy(domain, true)
}

fn rebuild_with_epoch_policy(
    domain: &DomainState,
    require_epochs: bool,
) -> Result<BTreeMap<ProjectKey, ProjectPlanning>> {
    let rows = decode_rows_with_epoch_policy(domain, require_epochs)?;
    let lifecycle_rows = decode_lifecycle_rows(domain)?;
    let mut projects = BTreeMap::new();
    for key in rows.projects.keys() {
        let planning = rebuild_project(domain, &rows, &lifecycle_rows, key)?;
        if projects.insert(key.clone(), planning).is_some() {
            return Err(corrupt("duplicate rebuilt project identity"));
        }
    }
    Ok(projects)
}

fn rebuild_project(
    domain: &DomainState,
    rows: &DecodedRows,
    lifecycle_rows: &DecodedLifecycleRows,
    key: &ProjectKey,
) -> Result<ProjectPlanning> {
    let state = rows
        .projects
        .get(key)
        .ok_or_else(|| corrupt("project state disappeared during rebuild"))?;
    let mut documents = BTreeMap::new();
    for ((workspace, revision), row) in &rows.documents {
        if workspace != key.workspace() || revision.path().project() != key.project() {
            continue;
        }
        let body = domain
            .document(row.document)
            .ok_or_else(|| corrupt("planning-document body is missing"))?;
        let document = decode_document(body, domain.limits())?;
        if documents.insert(*revision, document).is_some() {
            return Err(corrupt("duplicate planning-document revision"));
        }
    }

    let mut decoded_candidates = BTreeMap::new();
    for ((candidate_key, revision), row) in &rows.candidates {
        if candidate_key != key {
            continue;
        }
        let body = domain
            .document(row.document)
            .ok_or_else(|| corrupt("candidate body is missing"))?;
        let mut candidate =
            decode_frozen_candidate(body, key.project(), &documents, domain.limits())?;
        if candidate.reference() != CandidateReference::new(key.project(), *revision)
            || candidate.basis() != row.basis
            || candidate.source_draft_revision() != row.source_draft
        {
            return Err(corrupt("candidate row and frozen body disagree"));
        }
        candidate = candidate.with_reviews(rebuild_planning_reviews(
            lifecycle_rows,
            key,
            CandidateReference::new(key.project(), *revision),
        )?)?;
        decoded_candidates.insert(*revision, candidate);
    }

    ensure_lifecycle_review_ownership(lifecycle_rows, key, &decoded_candidates)?;
    let mut current_candidate = None;
    let mut candidate_history = Vec::new();
    for ((candidate_key, revision), row) in &rows.candidates {
        if candidate_key != key {
            continue;
        }
        let candidate = decoded_candidates
            .remove(revision)
            .ok_or_else(|| corrupt("decoded candidate disappeared"))?;
        match row.state {
            CandidateState::Pending => {
                if current_candidate.replace(candidate).is_some() {
                    return Err(corrupt("project has more than one pending candidate"));
                }
            }
            CandidateState::Confirmed => candidate_history.push(CandidateHistory::new(
                candidate,
                CandidateDisposition::Confirmed,
            )),
            CandidateState::Abandoned => candidate_history.push(CandidateHistory::new(
                candidate,
                CandidateDisposition::Abandoned,
            )),
            CandidateState::SupersededBy(by) => candidate_history.push(CandidateHistory::new(
                candidate,
                CandidateDisposition::superseded(by),
            )),
        }
    }

    validate_document_allocators(rows, key, current_candidate.as_ref(), &candidate_history)?;

    let mut current_draft = None;
    let mut draft_history = Vec::new();
    for ((draft_key, revision), row) in &rows.drafts {
        if draft_key != key {
            continue;
        }
        let body = domain
            .document(row.document)
            .ok_or_else(|| corrupt("draft body is missing"))?;
        let plan = decode_draft_plan(body, key.project(), domain.limits())?;
        let draft = ProjectDraft::from_parts(row.basis, *revision, plan);
        match row.state {
            DraftState::Open => {
                if current_draft.replace(draft).is_some() {
                    return Err(corrupt("project has more than one open draft"));
                }
            }
            DraftState::Replaced(next) => {
                draft_history.push(DraftHistory::new(draft, DraftDisposition::replaced(next)))
            }
            DraftState::Abandoned => {
                draft_history.push(DraftHistory::new(draft, DraftDisposition::Abandoned));
            }
            DraftState::Consumed(candidate) => draft_history.push(DraftHistory::new(
                draft,
                DraftDisposition::consumed(candidate),
            )),
        }
    }

    let accepted = rows
        .selections
        .get(key)
        .into_iter()
        .flatten()
        .map(|revision| (revision.path(), *revision))
        .collect::<BTreeMap<_, _>>();
    if accepted.len() != rows.selections.get(key).map_or(0, BTreeSet::len) {
        return Err(corrupt(
            "selected planning contains two revisions of one path",
        ));
    }
    let references = rows
        .references
        .get(key)
        .into_iter()
        .flat_map(BTreeMap::iter)
        .map(|(name, target)| NamedReference::new(name.clone(), target.clone()))
        .collect::<Vec<_>>();
    let references = NamedReferenceSet::new(references)
        .map_err(|error| corrupt(format!("invalid named-reference set: {error}")))?;
    let locked_prefixes = lifecycle_locked_prefixes(lifecycle_rows, key);
    let projection = PlanningProjection::new(PlanningProjectionParts {
        project: key.project(),
        accepted_revision: state.accepted,
        accepted,
        accepted_dependencies: rows.dependencies.get(key).cloned().unwrap_or_default(),
        accepted_references: references,
        lineage: rows.lineage.get(key).cloned().unwrap_or_default(),
        documents,
        draft: current_draft,
        draft_history,
        candidate: current_candidate,
        candidate_history,
        locked_prefixes: BTreeSet::new(),
        archived: state.archived,
    });
    ProjectPlanning::from_projection(projection, domain.limits().clone())?
        .with_derived_locked_prefixes(locked_prefixes)
}

fn desired_project(
    persistence: &Persistence,
    domain: &DomainState,
    rows: &DecodedRows,
    key: &ProjectKey,
    planning: &ProjectPlanning,
) -> Result<(BTreeSet<AuthoritativeFact>, Vec<PreparedDocument>)> {
    if planning.project() != key.project() {
        return Err(conflict("project key and planning authority disagree"));
    }
    let projection = planning.to_projection();
    let mut facts = BTreeSet::new();
    let mut prepared = Vec::new();
    facts.insert(project_state_fact(
        key,
        projection.accepted_revision(),
        projection.is_archived(),
    )?);

    for history in projection.draft_history() {
        let draft = history.draft();
        let document = resolve_document(
            persistence,
            domain,
            rows.drafts
                .get(&(key.clone(), draft.revision()))
                .map(|row| row.document),
            encode_draft_plan(draft.plan()),
            "draft",
            &mut prepared,
        )?;
        let state = match history.disposition() {
            DraftDisposition::Replaced(value) => DraftState::Replaced(value.next()),
            DraftDisposition::Consumed(value) => DraftState::Consumed(value.candidate()),
            DraftDisposition::Abandoned => DraftState::Abandoned,
        };
        facts.insert(draft_fact(
            key,
            draft.revision(),
            draft.base(),
            document,
            state,
        )?);
    }
    if let Some(draft) = projection.draft() {
        let document = resolve_document(
            persistence,
            domain,
            rows.drafts
                .get(&(key.clone(), draft.revision()))
                .map(|row| row.document),
            encode_draft_plan(draft.plan()),
            "draft",
            &mut prepared,
        )?;
        facts.insert(draft_fact(
            key,
            draft.revision(),
            draft.base(),
            document,
            DraftState::Open,
        )?);
    }

    for history in projection.candidate_history() {
        let candidate = history.candidate();
        let reference = candidate.reference();
        let document = resolve_document(
            persistence,
            domain,
            rows.candidates
                .get(&(key.clone(), reference.revision()))
                .map(|row| row.document),
            encode_frozen_candidate(candidate),
            "candidate",
            &mut prepared,
        )?;
        let state = match history.disposition() {
            CandidateDisposition::Confirmed => CandidateState::Confirmed,
            CandidateDisposition::Abandoned => CandidateState::Abandoned,
            CandidateDisposition::Superseded(value) => CandidateState::SupersededBy(value.by()),
        };
        facts.insert(candidate_fact(
            key,
            reference.revision(),
            candidate.basis(),
            candidate.source_draft_revision(),
            document,
            state,
        )?);
    }
    if let Some(candidate) = projection.candidate() {
        let reference = candidate.reference();
        let document = resolve_document(
            persistence,
            domain,
            rows.candidates
                .get(&(key.clone(), reference.revision()))
                .map(|row| row.document),
            encode_frozen_candidate(candidate),
            "candidate",
            &mut prepared,
        )?;
        facts.insert(candidate_fact(
            key,
            reference.revision(),
            candidate.basis(),
            candidate.source_draft_revision(),
            document,
            CandidateState::Pending,
        )?);
    }

    let allocators = document_allocators(&projection)?;
    if allocators.len() != projection.documents().len() {
        return Err(conflict(
            "planning documents and allocating candidate deltas disagree",
        ));
    }
    for (revision, document) in projection.documents() {
        let allocated_by = allocators
            .get(revision)
            .copied()
            .ok_or_else(|| conflict("planning document has no allocating candidate"))?;
        let reference = resolve_document(
            persistence,
            domain,
            rows.documents
                .get(&(key.workspace().clone(), *revision))
                .map(|row| row.document),
            encode_document(document),
            "planning document",
            &mut prepared,
        )?;
        facts.insert(planning_document_fact(
            key.workspace(),
            *revision,
            allocated_by,
            reference,
        )?);
    }
    for revision in projection.accepted().values() {
        facts.insert(selection_fact(key.workspace(), *revision)?);
    }
    for dependency in projection.accepted_dependencies() {
        facts.insert(dependency_fact(key.workspace(), *dependency)?);
    }
    for reference in projection.accepted_references().as_slice() {
        facts.insert(named_reference_fact(
            key,
            reference.name(),
            reference.target(),
        )?);
    }
    for lineage in projection.lineage() {
        facts.insert(lineage_fact(key, *lineage)?);
    }
    Ok((facts, prepared))
}

fn document_allocators(
    projection: &PlanningProjection,
) -> Result<BTreeMap<RevisionPath, ProjectRevision>> {
    let mut allocators = BTreeMap::new();
    for candidate in projection.candidate().into_iter().chain(
        projection
            .candidate_history()
            .iter()
            .map(CandidateHistory::candidate),
    ) {
        for revision in candidate
            .delta()
            .added()
            .iter()
            .chain(candidate.delta().revised())
        {
            if allocators
                .insert(*revision, candidate.reference().revision())
                .is_some()
            {
                return Err(conflict(
                    "one planning document was allocated by multiple candidates",
                ));
            }
        }
    }
    Ok(allocators)
}

fn resolve_document(
    persistence: &Persistence,
    domain: &DomainState,
    existing: Option<DocumentReference>,
    expected: Value,
    label: &str,
    prepared: &mut Vec<PreparedDocument>,
) -> Result<DocumentReference> {
    if let Some(reference) = existing {
        let stored = domain
            .document(reference)
            .ok_or_else(|| corrupt(format!("{label} body is missing")))?;
        if stored != &expected {
            return Err(conflict(format!(
                "immutable {label} identity already has different meaning"
            )));
        }
        Ok(reference)
    } else {
        let document = persistence.prepare_document(expected)?;
        let reference = document.reference();
        prepared.push(document);
        Ok(reference)
    }
}

fn desired_lifecycle(
    persistence: &Persistence,
    domain: &DomainState,
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    planning: &ProjectPlanning,
    lifecycle: &LifecycleState,
) -> Result<(BTreeSet<AuthoritativeFact>, Vec<PreparedDocument>)> {
    if lifecycle.project() != key.project() {
        return Err(conflict("project key and lifecycle authority disagree"));
    }
    let projection = lifecycle.to_projection(domain.limits())?;
    let mut facts = BTreeSet::new();
    let mut prepared = Vec::new();

    for ((basis_key, _), (_, _, _, _, fact)) in &rows.basis_history {
        if basis_key == key {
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
            if stored == projection.basis() {
                facts.insert(current_fact.clone());
            } else {
                let revision = current.checked_add(1).ok_or_else(|| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Persist,
                        "lifecycle basis revision is exhausted",
                    )
                })?;
                let producer =
                    lifecycle_basis_producer(planning, &projection, rows, key, projection.basis())?;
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

fn lifecycle_basis_producer(
    planning: &ProjectPlanning,
    projection: &LifecycleProjection,
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    state: &LifecycleBasisState,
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

fn role_fact(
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

fn lifecycle_basis_pointer_fact(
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

fn lifecycle_basis_revision_fact(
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

fn effect_fact(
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

fn finding_resolution_fact(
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

fn lifecycle_facts(domain: &DomainState, key: &ProjectKey) -> Result<BTreeSet<AuthoritativeFact>> {
    domain
        .facts()
        .filter_map(|fact| match lifecycle_fact_belongs_to_project(fact, key) {
            Ok(true) => Some(Ok(fact.clone())),
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        })
        .collect()
}

fn lifecycle_fact_belongs_to_project(fact: &AuthoritativeFact, key: &ProjectKey) -> Result<bool> {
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
        | Relation::GitBasis => Ok(false),
    }
}

fn project_facts(domain: &DomainState, key: &ProjectKey) -> Result<BTreeSet<AuthoritativeFact>> {
    domain
        .facts()
        .filter_map(|fact| match fact_belongs_to_project(fact, key) {
            Ok(true) => Some(Ok(fact.clone())),
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        })
        .collect()
}

fn fact_belongs_to_project(fact: &AuthoritativeFact, key: &ProjectKey) -> Result<bool> {
    let fields = fact.fields();
    match fact.relation() {
        Relation::ProjectState
        | Relation::Draft
        | Relation::Candidate
        | Relation::NamedReference
        | Relation::Lineage => Ok(workspace(&fields[0], "fact workspace")? == *key.workspace()
            && ProjectPath::from_str(text(&fields[1], "fact project")?)
                .map_err(|error| corrupt(format!("invalid fact project: {error}")))?
                == key.project()),
        Relation::Selection | Relation::PlanningDocument => {
            Ok(workspace(&fields[0], "fact workspace")? == *key.workspace()
                && revision_path(&fields[1], "fact revision")?.path().project() == key.project())
        }
        Relation::Dependency => Ok(workspace(&fields[0], "fact workspace")? == *key.workspace()
            && revision_path(&fields[2], "dependency dependent")?
                .path()
                .project()
                == key.project()),
        Relation::StorageContract
        | Relation::WorkspaceEpoch
        | Relation::ProjectEpoch
        | Relation::RepositoryAttachment
        | Relation::LifecycleBasis
        | Relation::LifecycleBasisRevision
        | Relation::Attempt
        | Relation::AttemptOutcome
        | Relation::Effect
        | Relation::EffectOutcome
        | Relation::LifecycleReview
        | Relation::LifecycleFinding
        | Relation::Adjudication
        | Relation::FindingResolution
        | Relation::GitBasis
        | Relation::VersionDecision => Ok(false),
    }
}

fn rebuild_planning_reviews(
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    candidate: CandidateReference,
) -> Result<Vec<PlanningReviewEvidence>> {
    let candidate_action = crate::workflow::candidate_package_action();
    let mut reviews = Vec::new();
    for ((review_key, attempt), (assignment, _, _, _)) in &rows.attempts {
        if review_key != key
            || assignment.action() != candidate_action
            || assignment.target() != crate::ActionTarget::Candidate(candidate)
        {
            continue;
        }
        match rows
            .attempt_outcomes
            .get(&(key.clone(), *attempt))
            .map(|(submission, _, _, _, _)| submission)
        {
            Some(RoleSubmission::Review(decision)) => {
                reviews.push(PlanningReviewEvidence::new(candidate, decision.clone())?);
            }
            Some(RoleSubmission::Returned(_)) | None => {}
            Some(_) => {
                return Err(corrupt(
                    "planning-review assignment has an incompatible terminal outcome",
                ));
            }
        }
    }
    Ok(reviews)
}

fn ensure_lifecycle_review_ownership(
    rows: &DecodedLifecycleRows,
    key: &ProjectKey,
    candidates: &BTreeMap<ProjectRevision, crate::PlanningCandidate>,
) -> Result<()> {
    let candidate_action = crate::workflow::candidate_package_action();
    for ((review_key, _), (assignment, _, _, _)) in &rows.attempts {
        if review_key != key || assignment.action() != candidate_action {
            continue;
        }
        let crate::ActionTarget::Candidate(candidate) = assignment.target() else {
            return Err(corrupt(
                "planning-review assignment does not target a candidate",
            ));
        };
        let Some(planning_candidate) = candidates.get(&candidate.revision()) else {
            return Err(corrupt(
                "planning-review assignment targets an unknown candidate",
            ));
        };
        let crate::AssignmentEvidence::Candidate(evidence) = assignment.evidence() else {
            return Err(corrupt(
                "planning-review assignment omits its candidate evidence package",
            ));
        };
        if evidence.package() != planning_candidate.review_package() {
            return Err(corrupt(
                "planning-review assignment package differs from authoritative planning",
            ));
        }
    }
    Ok(())
}

fn validate_document_allocators(
    rows: &DecodedRows,
    key: &ProjectKey,
    current: Option<&crate::PlanningCandidate>,
    history: &[CandidateHistory],
) -> Result<()> {
    let mut allocators = BTreeMap::new();
    for candidate in current
        .into_iter()
        .chain(history.iter().map(CandidateHistory::candidate))
    {
        for revision in candidate
            .delta()
            .added()
            .iter()
            .chain(candidate.delta().revised())
        {
            if allocators
                .insert(*revision, candidate.reference().revision())
                .is_some()
            {
                return Err(corrupt(
                    "planning document has multiple allocating candidates",
                ));
            }
        }
    }
    let persisted = rows
        .documents
        .iter()
        .filter(|((workspace, revision), _)| {
            workspace == key.workspace() && revision.path().project() == key.project()
        })
        .map(|((_, revision), row)| (*revision, row.allocated_by))
        .collect::<BTreeMap<_, _>>();
    if allocators != persisted {
        return Err(corrupt(
            "planning-document allocation does not match candidate deltas",
        ));
    }
    Ok(())
}

fn decode_project_state(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "project state")?;
    let row = ProjectStateRow {
        key: key.clone(),
        accepted: optional_project_revision(&fields[2], "selected project revision")?,
        archived: boolean(&fields[3], "project archive state")?,
        fact: fact.clone(),
    };
    insert_unique(&mut rows.projects, key, row, "project state")
}

fn decode_draft(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "draft")?;
    let revision = draft_revision(&fields[2], "draft revision")?;
    let row = DraftRow {
        key: key.clone(),
        revision,
        basis: optional_project_revision(&fields[3], "draft basis")?,
        document: document_reference(&fields[4], "draft document")?,
        state: decode_draft_state(&fields[5], key.project())?,
        fact: fact.clone(),
    };
    insert_unique(&mut rows.drafts, (key, revision), row, "draft")
}

fn decode_candidate(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "candidate")?;
    let revision = project_revision(&fields[2], "candidate revision")?;
    let row = CandidateRow {
        key: key.clone(),
        revision,
        basis: optional_project_revision(&fields[3], "candidate basis")?,
        source_draft: draft_revision(&fields[4], "candidate source draft")?,
        document: document_reference(&fields[5], "candidate document")?,
        state: decode_candidate_state(&fields[6], key.project())?,
        fact: fact.clone(),
    };
    insert_unique(&mut rows.candidates, (key, revision), row, "candidate")
}

fn decode_selection(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let workspace = workspace(&fields[0], "selection workspace")?;
    let revision = revision_path(&fields[1], "selected revision")?;
    let key = ProjectKey::new(workspace, revision.path().project());
    if !rows.selections.entry(key).or_default().insert(revision) {
        return Err(corrupt("duplicate selected revision"));
    }
    Ok(())
}

fn decode_planning_document(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let workspace = workspace(&fields[0], "planning-document workspace")?;
    let revision = revision_path(&fields[1], "planning-document revision")?;
    let row = PlanningDocumentRow {
        workspace: workspace.clone(),
        revision,
        allocated_by: project_revision(&fields[2], "allocating project revision")?,
        document: document_reference(&fields[3], "planning document")?,
        fact: fact.clone(),
    };
    insert_unique(
        &mut rows.documents,
        (workspace, revision),
        row,
        "planning document",
    )
}

fn decode_named_reference(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "named reference")?;
    let name = ReferenceName::new(text(&fields[2], "reference name")?)
        .map_err(|error| corrupt(format!("invalid reference name: {error}")))?;
    let target = RevisionLocator::from_str(text(&fields[3], "reference target")?)
        .map_err(|error| corrupt(format!("invalid reference target: {error}")))?;
    if target.revision().path().project() != key.project() {
        return Err(corrupt("named reference crosses project boundaries"));
    }
    if rows
        .references
        .entry(key)
        .or_default()
        .insert(name, target)
        .is_some()
    {
        return Err(corrupt("duplicate named reference"));
    }
    Ok(())
}

fn decode_dependency(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let workspace = workspace(&fields[0], "dependency workspace")?;
    let predecessor = revision_path(&fields[1], "dependency predecessor")?;
    let dependent = revision_path(&fields[2], "dependency dependent")?;
    let dependency = Dependency::new(predecessor, dependent)
        .map_err(|error| corrupt(format!("invalid dependency: {error}")))?;
    let key = ProjectKey::new(workspace, dependent.path().project());
    if !rows.dependencies.entry(key).or_default().insert(dependency) {
        return Err(corrupt("duplicate dependency"));
    }
    Ok(())
}

fn decode_lineage(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "lineage")?;
    let lineage = Lineage::new(
        decode_lineage_kind(&fields[2])?,
        revision_path(&fields[3], "lineage source")?,
        revision_path(&fields[4], "lineage target")?,
        project_revision(&fields[5], "lineage project revision")?,
    )
    .map_err(|error| corrupt(format!("invalid lineage: {error}")))?;
    if lineage.source().path().project() != key.project()
        || !rows.lineage.entry(key).or_default().insert(lineage)
    {
        return Err(corrupt("duplicate or cross-project lineage"));
    }
    Ok(())
}

fn ensure_no_orphan_project_rows(rows: &DecodedRows) -> Result<()> {
    let mut referenced = BTreeSet::<ProjectKey>::new();
    referenced.extend(rows.drafts.keys().map(|(key, _)| key.clone()));
    referenced.extend(rows.candidates.keys().map(|(key, _)| key.clone()));
    referenced.extend(rows.selections.keys().cloned());
    referenced.extend(rows.documents.keys().map(|(workspace, revision)| {
        ProjectKey::new(workspace.clone(), revision.path().project())
    }));
    referenced.extend(rows.references.keys().cloned());
    referenced.extend(rows.dependencies.keys().cloned());
    referenced.extend(rows.lineage.keys().cloned());
    if referenced
        .into_iter()
        .any(|key| !rows.projects.contains_key(&key))
    {
        return Err(corrupt("planning relation exists without a project state"));
    }
    Ok(())
}

fn project_state_fact(
    key: &ProjectKey,
    accepted: Option<ProjectRevision>,
    archived: bool,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::ProjectState,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            encode_optional_project_revision(accepted),
            Value::Bool(archived),
        ],
    )
}

fn draft_fact(
    key: &ProjectKey,
    revision: DraftRevision,
    basis: Option<ProjectRevision>,
    document: DocumentReference,
    state: DraftState,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Draft,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::U64(revision.get()),
            encode_optional_project_revision(basis),
            document.to_value(),
            encode_draft_state(state),
        ],
    )
}

fn candidate_fact(
    key: &ProjectKey,
    revision: ProjectRevision,
    basis: Option<ProjectRevision>,
    source_draft: DraftRevision,
    document: DocumentReference,
    state: CandidateState,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Candidate,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::U64(u64::from(revision.get())),
            encode_optional_project_revision(basis),
            Value::U64(source_draft.get()),
            document.to_value(),
            encode_candidate_state(state),
        ],
    )
}

fn selection_fact(workspace: &WorkspaceName, revision: RevisionPath) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Selection,
        [
            workspace_value(workspace),
            Value::Text(revision.to_string()),
        ],
    )
}

fn planning_document_fact(
    workspace: &WorkspaceName,
    revision: RevisionPath,
    allocated_by: ProjectRevision,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::PlanningDocument,
        [
            workspace_value(workspace),
            Value::Text(revision.to_string()),
            Value::U64(u64::from(allocated_by.get())),
            document.to_value(),
        ],
    )
}

fn named_reference_fact(
    key: &ProjectKey,
    name: &ReferenceName,
    target: &RevisionLocator,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::NamedReference,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::Text(name.as_str().to_owned()),
            Value::Text(target.to_string()),
        ],
    )
}

fn dependency_fact(workspace: &WorkspaceName, dependency: Dependency) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Dependency,
        [
            workspace_value(workspace),
            Value::Text(dependency.predecessor().to_string()),
            Value::Text(dependency.dependent().to_string()),
        ],
    )
}

fn lineage_fact(key: &ProjectKey, lineage: Lineage) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Lineage,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            encode_lineage_kind(lineage.kind()),
            Value::Text(lineage.source().to_string()),
            Value::Text(lineage.target().to_string()),
            Value::U64(u64::from(lineage.established_in().get())),
        ],
    )
}

fn insert_unique<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V, label: &str) -> Result<()> {
    if map.insert(key, value).is_some() {
        Err(corrupt(format!("duplicate {label} natural identity")))
    } else {
        Ok(())
    }
}

fn lifecycle_document<T>(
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

fn effect_identity(fields: &[Value], label: &str) -> Result<(ProjectKey, EffectCheckout)> {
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

fn lifecycle_crosslink_facts(rows: &DecodedLifecycleRows) -> Result<LifecycleCrosslinkFacts> {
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

fn lifecycle_review_fact(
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

fn lifecycle_finding_fact(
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

fn adjudication_fact(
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

fn version_decision_fact(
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

fn encode_action_kind(action: ActionKind) -> Value {
    Value::Bytes(
        serde_json::to_vec(&action).expect("closed action kinds always serialize canonically"),
    )
}

fn decode_action_kind(value: &Value, label: &str) -> Result<ActionKind> {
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

fn project_key(workspace_value: &Value, project_value: &Value, label: &str) -> Result<ProjectKey> {
    let workspace = workspace(workspace_value, &format!("{label} workspace"))?;
    let project = ProjectPath::from_str(text(project_value, &format!("{label} project"))?)
        .map_err(|error| corrupt(format!("invalid {label} project: {error}")))?;
    Ok(ProjectKey::new(workspace, project))
}

fn workspace(value: &Value, label: &str) -> Result<WorkspaceName> {
    WorkspaceName::new(text(value, label)?.to_owned())
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn revision_path(value: &Value, label: &str) -> Result<RevisionPath> {
    RevisionPath::from_str(text(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn role_attempt(value: &Value, label: &str) -> Result<RoleAttemptPath> {
    RoleAttemptPath::from_str(text(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn project_revision(value: &Value, label: &str) -> Result<ProjectRevision> {
    let value = unsigned(value, label)?;
    let value = u32::try_from(value).map_err(|_| corrupt(format!("{label} exceeds u32")))?;
    ProjectRevision::new(value).map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn project_epoch(value: &Value, label: &str) -> Result<ProjectEpoch> {
    ProjectEpoch::new(unsigned(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn next_project_epoch(domain: &DomainState, key: &ProjectKey) -> Result<ProjectEpoch> {
    let current = domain
        .project_epoch(key)
        .ok_or_else(|| corrupt("lifecycle mutation requires an existing project epoch"))?
        .epoch();
    let next = current.checked_add(1).ok_or_else(|| {
        CoreError::message(
            ErrorKind::ResourceLimit,
            Phase::Persist,
            "project epoch is exhausted",
        )
    })?;
    ProjectEpoch::new(next).map_err(|error| corrupt(format!("invalid next project epoch: {error}")))
}

fn optional_project_revision(value: &Value, label: &str) -> Result<Option<ProjectRevision>> {
    let Value::Tuple(values) = value else {
        return Err(corrupt(format!("{label} is not a canonical option")));
    };
    match values.as_slice() {
        [] => Ok(None),
        [value] => project_revision(value, label).map(Some),
        _ => Err(corrupt(format!("{label} is not a canonical option"))),
    }
}

fn draft_revision(value: &Value, label: &str) -> Result<DraftRevision> {
    DraftRevision::new(unsigned(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn finding_number(value: &Value, label: &str) -> Result<FindingNumber> {
    let value = unsigned(value, label)?;
    let value = u32::try_from(value).map_err(|_| corrupt(format!("{label} exceeds u32")))?;
    FindingNumber::new(value).map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn document_reference(value: &Value, label: &str) -> Result<DocumentReference> {
    DocumentReference::from_value(value, label)
}

fn text<'value>(value: &'value Value, label: &str) -> Result<&'value str> {
    if let Value::Text(value) = value {
        Ok(value)
    } else {
        Err(corrupt(format!("{label} is not text")))
    }
}

fn unsigned(value: &Value, label: &str) -> Result<u64> {
    if let Value::U64(value) = value {
        Ok(*value)
    } else {
        Err(corrupt(format!("{label} is not an unsigned integer")))
    }
}

fn boolean(value: &Value, label: &str) -> Result<bool> {
    if let Value::Bool(value) = value {
        Ok(*value)
    } else {
        Err(corrupt(format!("{label} is not Boolean")))
    }
}

fn decode_draft_state(value: &Value, project: ProjectPath) -> Result<DraftState> {
    let fields = record_fields(value, DRAFT_STATE_TYPE, "draft state")?;
    match fields {
        [Value::U64(0)] => Ok(DraftState::Open),
        [Value::U64(1), next] => Ok(DraftState::Replaced(draft_revision(next, "next draft")?)),
        [Value::U64(2)] => Ok(DraftState::Abandoned),
        [Value::U64(3), revision] => Ok(DraftState::Consumed(CandidateReference::new(
            project,
            project_revision(revision, "consuming candidate")?,
        ))),
        _ => Err(corrupt("draft state has an unknown shape")),
    }
}

fn decode_candidate_state(value: &Value, project: ProjectPath) -> Result<CandidateState> {
    let fields = record_fields(value, CANDIDATE_STATE_TYPE, "candidate state")?;
    match fields {
        [Value::U64(0)] => Ok(CandidateState::Pending),
        [Value::U64(1)] => Ok(CandidateState::Confirmed),
        [Value::U64(2)] => Ok(CandidateState::Abandoned),
        [Value::U64(3), revision] => Ok(CandidateState::SupersededBy(CandidateReference::new(
            project,
            project_revision(revision, "superseding candidate")?,
        ))),
        _ => Err(corrupt("candidate state has an unknown shape")),
    }
}

fn workspace_value(workspace: &WorkspaceName) -> Value {
    Value::Text(workspace.as_str().to_owned())
}

fn encode_optional_project_revision(revision: Option<ProjectRevision>) -> Value {
    Value::Tuple(
        revision
            .map(|revision| Value::U64(u64::from(revision.get())))
            .into_iter()
            .collect(),
    )
}

fn encode_draft_state(state: DraftState) -> Value {
    let fields = match state {
        DraftState::Open => vec![Value::U64(0)],
        DraftState::Replaced(next) => vec![Value::U64(1), Value::U64(next.get())],
        DraftState::Abandoned => vec![Value::U64(2)],
        DraftState::Consumed(candidate) => vec![
            Value::U64(3),
            Value::U64(u64::from(candidate.revision().get())),
        ],
    };
    Value::Record {
        type_name: DRAFT_STATE_TYPE.to_owned(),
        fields,
    }
}

fn encode_candidate_state(state: CandidateState) -> Value {
    let fields = match state {
        CandidateState::Pending => vec![Value::U64(0)],
        CandidateState::Confirmed => vec![Value::U64(1)],
        CandidateState::Abandoned => vec![Value::U64(2)],
        CandidateState::SupersededBy(candidate) => vec![
            Value::U64(3),
            Value::U64(u64::from(candidate.revision().get())),
        ],
    };
    Value::Record {
        type_name: CANDIDATE_STATE_TYPE.to_owned(),
        fields,
    }
}

fn encode_lineage_kind(kind: LineageKind) -> Value {
    let variant = match kind {
        LineageKind::Supersedes => 0,
        LineageKind::Reopens => 1,
        LineageKind::Remediates => 2,
        LineageKind::SplitFrom => 3,
        LineageKind::MergedFrom => 4,
    };
    Value::Enum {
        type_name: LINEAGE_KIND_TYPE.to_owned(),
        variant,
    }
}

fn decode_lineage_kind(value: &Value) -> Result<LineageKind> {
    match enum_variant(value, LINEAGE_KIND_TYPE, "lineage kind")? {
        0 => Ok(LineageKind::Supersedes),
        1 => Ok(LineageKind::Reopens),
        2 => Ok(LineageKind::Remediates),
        3 => Ok(LineageKind::SplitFrom),
        4 => Ok(LineageKind::MergedFrom),
        _ => Err(corrupt("lineage kind has an unknown variant")),
    }
}

fn enum_variant(value: &Value, expected: &str, label: &str) -> Result<u16> {
    let Value::Enum { type_name, variant } = value else {
        return Err(corrupt(format!("{label} is not a canonical enum")));
    };
    if type_name == expected {
        Ok(*variant)
    } else {
        Err(corrupt(format!("{label} has an unknown type")))
    }
}

fn record_fields<'value>(
    value: &'value Value,
    expected: &str,
    label: &str,
) -> Result<&'value [Value]> {
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt(format!("{label} is not a canonical record")));
    };
    if type_name == expected {
        Ok(fields)
    } else {
        Err(corrupt(format!("{label} has an unknown type")))
    }
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

fn conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Validate, message)
}

#[cfg(test)]
mod tests {
    use pisct_db::{DocumentId, Revision};

    use super::*;
    use crate::{
        CheckPolicyBasis, ConfigurationBasis, EffectOutcome, EffectStatus, GitScope, GitSelector,
        LifecycleBasisAuthority, RepositoryName, RepositoryRevision, ReturnReason, SourceBasis,
        SourceRevision, ToolchainBasis, state::storage_contract_fact,
    };

    fn key() -> ProjectKey {
        ProjectKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            "P01".parse().expect("project"),
        )
    }

    fn epoch(value: u64) -> ProjectEpoch {
        ProjectEpoch::new(value).expect("positive epoch")
    }

    fn document(value: i64) -> DocumentReference {
        DocumentReference::new(
            DocumentId::new(value).expect("positive document id"),
            Revision::new(1).expect("positive revision"),
        )
    }

    fn fact(value: i64) -> AuthoritativeFact {
        storage_contract_fact(document(value))
    }

    fn authority(source: &str) -> LifecycleBasisAuthority {
        LifecycleBasisAuthority::new(
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source_basis(source),
            None,
        )
    }

    fn source_basis(source: &str) -> SourceBasis {
        let scope = GitScope::new(
            RepositoryName::new("source").expect("repository"),
            GitSelector::Exact(
                pisct_git::RepoPath::parse(format!("{source}.txt")).expect("repository path"),
            ),
        );
        SourceBasis::new(vec![SourceRevision::new(
            scope,
            RepositoryRevision::INITIAL,
        )])
        .expect("source")
    }

    fn rows_with_basis(initial: &LifecycleBasisAuthority) -> DecodedLifecycleRows {
        let key = key();
        let mut rows = DecodedLifecycleRows::default();
        rows.basis_current
            .insert(key.clone(), (1, epoch(1), fact(1)));
        rows.basis_history.insert(
            (key, 1),
            (
                LifecycleBasisState::Current(initial.clone()),
                LifecycleBasisProducer::Initial,
                epoch(1),
                document(2),
                fact(2),
            ),
        );
        rows
    }

    fn tamper_basis_transition(
        rows: &mut DecodedLifecycleRows,
        next: &LifecycleBasisAuthority,
        producing_epoch: ProjectEpoch,
    ) {
        let key = key();
        let producer = rows
            .attempt_outcomes
            .iter()
            .find_map(|((candidate, attempt), (_, _, epoch, _, _))| {
                (candidate == &key && *epoch == producing_epoch)
                    .then_some(LifecycleBasisProducer::Role(*attempt))
            })
            .or_else(|| {
                rows.effect_outcomes.iter().find_map(
                    |((candidate, checkout), (_, _, epoch, _, _))| {
                        (candidate == &key && *epoch == producing_epoch)
                            .then_some(LifecycleBasisProducer::Effect(*checkout))
                    },
                )
            })
            .expect("transition test installs one producing outcome");
        rows.basis_current
            .insert(key.clone(), (2, producing_epoch, fact(3)));
        rows.basis_history.insert(
            (key, 2),
            (
                LifecycleBasisState::Current(next.clone()),
                producer,
                producing_epoch,
                document(3),
                fact(4),
            ),
        );
    }

    #[test]
    fn normalized_reload_rejects_initial_finalization_authority() {
        let initial = LifecycleBasisAuthority::new(
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source_basis("implementation"),
            Some(source_basis("finalization")),
        );

        assert_eq!(
            validate_basis_history(&rows_with_basis(&initial))
                .expect_err("persisted initial authority cannot contain a finalization plane")
                .kind(),
            ErrorKind::CorruptState
        );
    }

    #[test]
    fn planning_reconciliation_binds_exact_generation_and_order() {
        let project = key().project();
        let first = CandidateReference::new(project, ProjectRevision::INITIAL);
        let second =
            CandidateReference::new(project, ProjectRevision::new(2).expect("second candidate"));
        let first_authority = authority("source-a");
        let second_authority = authority("source-b");
        let confirmed = BTreeMap::from([
            (first, first_authority.implementation_source().clone()),
            (second, second_authority.implementation_source().clone()),
        ]);

        assert_eq!(
            validate_project_planning_reconciliations([(2, second, &first_authority)], &confirmed,)
                .expect_err("a candidate cannot claim another generation's source authority")
                .kind(),
            ErrorKind::CorruptState
        );
        assert_eq!(
            validate_project_planning_reconciliations(
                [(2, first, &first_authority), (3, first, &first_authority)],
                &confirmed,
            )
            .expect_err("a later basis revision cannot replay an older candidate")
            .kind(),
            ErrorKind::CorruptState
        );
        validate_project_planning_reconciliations(
            [(2, first, &first_authority), (3, second, &second_authority)],
            &confirmed,
        )
        .expect("exact increasing candidate provenance");
    }

    #[test]
    fn normalized_reload_rejects_returned_role_that_advances_basis() {
        let initial = authority("source-a");
        let next = authority("source-b");
        let attempt = "P01/I01/S01/C01/T01/V01/W01"
            .parse::<RoleAttemptPath>()
            .expect("worker attempt");
        let outcome_epoch = epoch(3);
        let mut rows = rows_with_basis(&initial);
        rows.attempt_outcomes.insert(
            (key(), attempt),
            (
                RoleSubmission::returned(attempt, ReturnReason::Returned),
                Some(BasisObservation::Unknown),
                outcome_epoch,
                document(4),
                fact(5),
            ),
        );
        validate_basis_history(&rows).expect("an unknown recovery observation is valid");

        rows.attempt_outcomes
            .get_mut(&(key(), attempt))
            .expect("outcome")
            .1 = Some(BasisObservation::Known(next.clone()));
        tamper_basis_transition(&mut rows, &next, outcome_epoch);

        assert_eq!(
            validate_basis_history(&rows)
                .expect_err("a returned role cannot produce a basis revision")
                .kind(),
            ErrorKind::CorruptState
        );
    }

    #[test]
    fn normalized_reload_rejects_interrupted_effect_that_advances_basis() {
        let initial = authority("source-a");
        let next = authority("source-b");
        let checkout = EffectCheckout::new(
            "P01/I01/S01/C01/V01"
                .parse::<RevisionPath>()
                .expect("cycle revision"),
            ActionKind::CycleVerification,
            EffectAttemptNumber::INITIAL,
        )
        .expect("effect checkout");
        let submission = EffectSubmission::new(
            EffectOutcome::new(checkout, EffectStatus::Interrupted),
            None,
        )
        .expect("interrupted effect");
        let outcome_epoch = epoch(3);
        let mut rows = rows_with_basis(&initial);
        rows.effect_outcomes.insert(
            (key(), checkout),
            (
                submission,
                BasisObservation::Unknown,
                outcome_epoch,
                document(5),
                fact(6),
            ),
        );
        validate_basis_history(&rows).expect("an unknown recovery observation is valid");

        rows.effect_outcomes
            .get_mut(&(key(), checkout))
            .expect("outcome")
            .1 = BasisObservation::Known(next.clone());
        tamper_basis_transition(&mut rows, &next, outcome_epoch);

        assert_eq!(
            validate_basis_history(&rows)
                .expect_err("an interrupted effect cannot produce a basis revision")
                .kind(),
            ErrorKind::CorruptState
        );
    }
}
