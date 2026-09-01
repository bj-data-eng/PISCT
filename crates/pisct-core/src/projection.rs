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

use crate::{
    CandidateDisposition, CandidateHistory, CandidateReference, CoreError, Dependency,
    DraftRevision, ErrorKind, Finding, FindingKind, FindingNumber, FindingSeverity, FindingText,
    Lineage, LineageKind, NamedReference, NamedReferenceSet, Phase, PlanningReviewEvidence,
    ProjectDraft, ProjectKey, ProjectPath, ProjectPlanning, ProjectRevision, ReferenceName, Result,
    ReviewDecision, ReviewVerdict, RevisionLocator, RevisionPath, RoleAttemptPath, RoleKind,
    WorkspaceName,
    codec::Relation,
    persistence::{Persistence, PreparedDocument, StateMutation},
    planning::{
        DraftDisposition, DraftHistory, PlanningProjection, decode_document, decode_draft_plan,
        decode_frozen_candidate, encode_document, encode_draft_plan, encode_frozen_candidate,
    },
    state::{AuthoritativeFact, DocumentReference, DomainState, referenced_documents_in_facts},
};

const DRAFT_STATE_TYPE: &str = "pisct.core.v1.draft_state";
const CANDIDATE_STATE_TYPE: &str = "pisct.core.v1.candidate_state";
const LINEAGE_KIND_TYPE: &str = "pisct.core.v1.lineage_kind";
const REVIEW_VERDICT_TYPE: &str = "pisct.core.v1.review_verdict";
const FINDING_KIND_TYPE: &str = "pisct.core.v1.finding_kind";
const FINDING_SEVERITY_TYPE: &str = "pisct.core.v1.finding_severity";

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
    pub(crate) reviews: BTreeMap<
        (ProjectKey, ProjectRevision, RoleAttemptPath),
        (ReviewVerdict, AuthoritativeFact),
    >,
    pub(crate) findings: BTreeMap<
        (ProjectKey, ProjectRevision, RoleAttemptPath, FindingNumber),
        (Finding, AuthoritativeFact),
    >,
}

/// Prepared normalized fact/document delta plus the exact planning state it
/// must produce after commit and authoritative reload.
pub(crate) struct PreparedProjection {
    mutation: StateMutation,
    expected: BTreeMap<ProjectKey, ProjectPlanning>,
}

impl PreparedProjection {
    pub(crate) fn into_parts(self) -> (StateMutation, BTreeMap<ProjectKey, ProjectPlanning>) {
        (self.mutation, self.expected)
    }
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
            Relation::Review => decode_review(fact, &mut rows)?,
            Relation::Finding => decode_finding(fact, &mut rows)?,
            Relation::StorageContract | Relation::WorkspaceEpoch | Relation::ProjectEpoch => {}
            Relation::RepositoryAttachment
            | Relation::Attempt
            | Relation::AttemptOutcome
            | Relation::Effect
            | Relation::EffectOutcome
            | Relation::FindingResolution
            | Relation::GitBasis
            | Relation::VersionDecision => {
                return Err(corrupt(format!(
                    "reserved relation `{}` reached the planning projection",
                    fact.relation().name()
                )));
            }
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
    let mut projects = BTreeMap::new();
    for key in rows.projects.keys() {
        let planning = rebuild_project(domain, &rows, key)?;
        if projects.insert(key.clone(), planning).is_some() {
            return Err(corrupt("duplicate rebuilt project identity"));
        }
    }
    Ok(projects)
}

/// Prepares the complete normalized delta for one project transition. The
/// proposed rows are rebuilt before the database write; prepared document IDs
/// are transport detail and never enter planning or machine identity.
pub(crate) fn prepare_project(
    persistence: &Persistence,
    domain: &DomainState,
    key: &ProjectKey,
    planning: Option<&ProjectPlanning>,
) -> Result<PreparedProjection> {
    let current_projects = rebuild(domain)?;
    let rows = decode_rows(domain)?;
    let current_facts = project_facts(domain, key)?;
    let (desired_facts, documents) = match planning {
        Some(planning) => desired_project(persistence, domain, &rows, key, planning)?,
        None => (BTreeSet::new(), Vec::new()),
    };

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
        values.insert(document.reference(), document.value().clone());
    }
    let referenced = referenced_documents_in_facts(&facts)?;
    values.retain(|reference, _| referenced.contains(reference));
    let proposed_domain = DomainState::from_parts(domain.limits().clone(), facts, values)?;
    let rebuilt = rebuild_with_epoch_policy(&proposed_domain, false)?;
    let mut expected = current_projects;
    match planning {
        Some(planning) => {
            expected.insert(key.clone(), planning.clone());
        }
        None => {
            expected.remove(key);
        }
    }
    if rebuilt != expected {
        return Err(corrupt(
            "normalized planning rows do not rebuild the proposed authority exactly",
        ));
    }
    Ok(PreparedProjection { mutation, expected })
}

fn rebuild_project(
    domain: &DomainState,
    rows: &DecodedRows,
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
        candidate = candidate.with_reviews(rebuild_reviews(rows, key, *revision, domain)?)?;
        decoded_candidates.insert(*revision, candidate);
    }

    ensure_review_ownership(rows, key, &decoded_candidates)?;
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
                CandidateDisposition::Superseded { by },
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
            DraftState::Replaced(next) => draft_history.push(DraftHistory::new(
                draft,
                DraftDisposition::Replaced { next },
            )),
            DraftState::Abandoned => {
                draft_history.push(DraftHistory::new(draft, DraftDisposition::Abandoned));
            }
            DraftState::Consumed(candidate) => draft_history.push(DraftHistory::new(
                draft,
                DraftDisposition::Consumed { candidate },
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
    let projection = PlanningProjection::new(
        key.project(),
        state.accepted,
        accepted,
        rows.dependencies.get(key).cloned().unwrap_or_default(),
        references,
        rows.lineage.get(key).cloned().unwrap_or_default(),
        documents,
        current_draft,
        draft_history,
        current_candidate,
        candidate_history,
        BTreeSet::new(),
        state.archived,
    );
    ProjectPlanning::from_projection(projection, domain.limits().clone())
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
    if !projection.locked_prefixes().is_empty() {
        return Err(CoreError::message(
            ErrorKind::Unsupported,
            Phase::Persist,
            "role-bound planning prefixes require the commit-3 attempt projection",
        ));
    }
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
            DraftDisposition::Replaced { next } => DraftState::Replaced(next),
            DraftDisposition::Consumed { candidate } => DraftState::Consumed(candidate),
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
            CandidateDisposition::Superseded { by } => CandidateState::SupersededBy(by),
        };
        facts.insert(candidate_fact(
            key,
            reference.revision(),
            candidate.basis(),
            candidate.source_draft_revision(),
            document,
            state,
        )?);
        insert_reviews(key, candidate, &mut facts)?;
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
        insert_reviews(key, candidate, &mut facts)?;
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

fn insert_reviews(
    key: &ProjectKey,
    candidate: &crate::PlanningCandidate,
    facts: &mut BTreeSet<AuthoritativeFact>,
) -> Result<()> {
    for review in candidate.reviews() {
        let decision = review.decision();
        if review.candidate() != candidate.reference() {
            return Err(conflict("planning review targets a different candidate"));
        }
        facts.insert(review_fact(
            key,
            candidate.reference().revision(),
            decision,
        )?);
        for finding in decision.findings() {
            facts.insert(finding_fact(
                key,
                candidate.reference().revision(),
                decision,
                finding,
            )?);
        }
    }
    Ok(())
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
        | Relation::Lineage
        | Relation::Review
        | Relation::Finding => Ok(workspace(&fields[0], "fact workspace")? == *key.workspace()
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
        | Relation::Attempt
        | Relation::AttemptOutcome
        | Relation::Effect
        | Relation::EffectOutcome
        | Relation::FindingResolution
        | Relation::GitBasis
        | Relation::VersionDecision => Ok(false),
    }
}

fn rebuild_reviews(
    rows: &DecodedRows,
    key: &ProjectKey,
    candidate: ProjectRevision,
    domain: &DomainState,
) -> Result<Vec<PlanningReviewEvidence>> {
    let mut reviews = Vec::new();
    for ((review_key, review_candidate, attempt), (verdict, _)) in &rows.reviews {
        if review_key != key || *review_candidate != candidate {
            continue;
        }
        let findings = rows
            .findings
            .iter()
            .filter_map(
                |((finding_key, finding_candidate, finding_attempt, _), (finding, _))| {
                    (finding_key == key
                        && *finding_candidate == candidate
                        && finding_attempt == attempt)
                        .then_some(finding.clone())
                },
            )
            .collect::<Vec<_>>();
        let decision = ReviewDecision::new(*attempt, *verdict, findings, domain.limits())?;
        reviews.push(PlanningReviewEvidence::new(
            CandidateReference::new(key.project(), candidate),
            decision,
        )?);
    }
    Ok(reviews)
}

fn ensure_review_ownership(
    rows: &DecodedRows,
    key: &ProjectKey,
    candidates: &BTreeMap<ProjectRevision, crate::PlanningCandidate>,
) -> Result<()> {
    if rows
        .reviews
        .keys()
        .any(|(review_key, candidate, _)| review_key == key && !candidates.contains_key(candidate))
        || rows
            .findings
            .keys()
            .any(|(finding_key, candidate, attempt, _)| {
                finding_key == key
                    && (!candidates.contains_key(candidate)
                        || !rows
                            .reviews
                            .contains_key(&(key.clone(), *candidate, *attempt)))
            })
    {
        return Err(corrupt("review or finding targets an unknown candidate"));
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

fn decode_review(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "review")?;
    let candidate = project_revision(&fields[2], "review candidate")?;
    let attempt = role_attempt(&fields[3], "review attempt")?;
    if attempt.role() != RoleKind::Reviewer || attempt.revision().path().project() != key.project()
    {
        return Err(corrupt("planning review has an invalid reviewer attempt"));
    }
    insert_unique(
        &mut rows.reviews,
        (key, candidate, attempt),
        (decode_review_verdict(&fields[4])?, fact.clone()),
        "planning review",
    )
}

fn decode_finding(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "finding")?;
    let candidate = project_revision(&fields[2], "finding candidate")?;
    let attempt = role_attempt(&fields[3], "finding review attempt")?;
    let number = finding_number(&fields[4], "finding number")?;
    let finding = Finding::new(
        number,
        decode_finding_kind(&fields[5])?,
        decode_finding_severity(&fields[6])?,
        revision_path(&fields[7], "finding subject")?,
        FindingText::new(text(&fields[8], "finding text")?.to_owned())
            .map_err(|error| corrupt(format!("invalid finding text: {error}")))?,
    );
    if attempt.role() != RoleKind::Reviewer
        || attempt.revision().path().project() != key.project()
        || finding.subject().path().project() != key.project()
    {
        return Err(corrupt("planning finding crosses its review authority"));
    }
    insert_unique(
        &mut rows.findings,
        (key, candidate, attempt, number),
        (finding, fact.clone()),
        "planning finding",
    )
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
    referenced.extend(rows.reviews.keys().map(|(key, _, _)| key.clone()));
    referenced.extend(rows.findings.keys().map(|(key, _, _, _)| key.clone()));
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

fn review_fact(
    key: &ProjectKey,
    candidate: ProjectRevision,
    decision: &ReviewDecision,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Review,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::U64(u64::from(candidate.get())),
            Value::Text(decision.attempt().to_string()),
            encode_review_verdict(decision.verdict()),
        ],
    )
}

fn finding_fact(
    key: &ProjectKey,
    candidate: ProjectRevision,
    decision: &ReviewDecision,
    finding: &Finding,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Finding,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            Value::U64(u64::from(candidate.get())),
            Value::Text(decision.attempt().to_string()),
            Value::U64(u64::from(finding.number().get())),
            encode_finding_kind(finding.kind()),
            encode_finding_severity(finding.severity()),
            Value::Text(finding.subject().to_string()),
            Value::Text(finding.text().as_str().to_owned()),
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

fn encode_review_verdict(verdict: ReviewVerdict) -> Value {
    let variant = match verdict {
        ReviewVerdict::Accepted => 0,
        ReviewVerdict::ChangesRequested => 1,
        ReviewVerdict::Blocked => 2,
    };
    Value::Enum {
        type_name: REVIEW_VERDICT_TYPE.to_owned(),
        variant,
    }
}

fn encode_finding_kind(kind: FindingKind) -> Value {
    let variant = match kind {
        FindingKind::Correctness => 0,
        FindingKind::Planning => 1,
        FindingKind::Verification => 2,
        FindingKind::Scope => 3,
        FindingKind::Safety => 4,
        FindingKind::Process => 5,
        FindingKind::Sprawl => 6,
    };
    Value::Enum {
        type_name: FINDING_KIND_TYPE.to_owned(),
        variant,
    }
}

fn encode_finding_severity(severity: FindingSeverity) -> Value {
    let variant = match severity {
        FindingSeverity::Advisory => 0,
        FindingSeverity::Blocking => 1,
    };
    Value::Enum {
        type_name: FINDING_SEVERITY_TYPE.to_owned(),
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

fn decode_review_verdict(value: &Value) -> Result<ReviewVerdict> {
    match enum_variant(value, REVIEW_VERDICT_TYPE, "review verdict")? {
        0 => Ok(ReviewVerdict::Accepted),
        1 => Ok(ReviewVerdict::ChangesRequested),
        2 => Ok(ReviewVerdict::Blocked),
        _ => Err(corrupt("review verdict has an unknown variant")),
    }
}

fn decode_finding_kind(value: &Value) -> Result<FindingKind> {
    match enum_variant(value, FINDING_KIND_TYPE, "finding kind")? {
        0 => Ok(FindingKind::Correctness),
        1 => Ok(FindingKind::Planning),
        2 => Ok(FindingKind::Verification),
        3 => Ok(FindingKind::Scope),
        4 => Ok(FindingKind::Safety),
        5 => Ok(FindingKind::Process),
        6 => Ok(FindingKind::Sprawl),
        _ => Err(corrupt("finding kind has an unknown variant")),
    }
}

fn decode_finding_severity(value: &Value) -> Result<FindingSeverity> {
    match enum_variant(value, FINDING_SEVERITY_TYPE, "finding severity")? {
        0 => Ok(FindingSeverity::Advisory),
        1 => Ok(FindingSeverity::Blocking),
        _ => Err(corrupt("finding severity has an unknown variant")),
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
