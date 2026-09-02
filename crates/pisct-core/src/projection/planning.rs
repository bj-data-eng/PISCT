use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
};

use pisct_state_machine::Value;

use crate::{
    CandidateDisposition, CandidateHistory, CandidateReference, Dependency, DraftRevision, Lineage,
    LineageKind, NamedReference, NamedReferenceSet, PlanningReviewEvidence, ProjectDraft,
    ProjectKey, ProjectPath, ProjectPlanning, ProjectRevision, ReferenceName, Result,
    RevisionLocator, RevisionPath, RoleSubmission, WorkspaceName,
    codec::Relation,
    persistence::{Persistence, PreparedDocument},
    planning::{
        DraftDisposition, DraftHistory, PlanningProjection, PlanningProjectionParts,
        PlanningPurgeBaseline, decode_document, decode_draft_plan, decode_frozen_candidate,
        encode_document, encode_draft_plan, encode_frozen_candidate,
    },
    state::{AuthoritativeFact, DocumentReference, DomainState},
};

use super::{
    common::{
        boolean, conflict, corrupt, document_reference, draft_revision, enum_variant,
        insert_unique, optional_project_revision, project_key, project_revision, record_fields,
        resolve_document, revision_path, text, workspace, workspace_value,
    },
    lifecycle::{DecodedLifecycleRows, decode_lifecycle_rows, lifecycle_locked_prefixes},
};

const DRAFT_STATE_TYPE: &str = "pisct.core.v2.draft_state";
const CANDIDATE_STATE_TYPE: &str = "pisct.core.v2.candidate_state";
const LINEAGE_KIND_TYPE: &str = "pisct.core.v2.lineage_kind";
const PURGE_BASELINE_TYPE: &str = "pisct.core.v2.purge_baseline";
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
    pub(crate) purge_baselines:
        BTreeMap<ProjectKey, (PlanningPurgeBaseline, DocumentReference, AuthoritativeFact)>,
}

pub(crate) fn decode_rows(domain: &DomainState) -> Result<DecodedRows> {
    decode_rows_with_epoch_policy(domain, true)
}

pub(super) fn decode_rows_with_epoch_policy(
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
            Relation::PurgeBaseline => decode_purge_baseline(domain, fact, &mut rows)?,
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
            Relation::RepositoryAttachment
            | Relation::GitBasis
            | Relation::GitBasisOwner
            | Relation::GitBasisRetired => {}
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

pub(super) fn rebuild_with_epoch_policy(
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

pub(super) fn rebuild_project(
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
        purge_baseline: rows
            .purge_baselines
            .get(key)
            .map(|(baseline, _, _)| Box::new(baseline.clone())),
    });
    ProjectPlanning::from_projection(projection, domain.limits().clone())?
        .with_derived_locked_prefixes(locked_prefixes)
}

pub(super) fn desired_project(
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
    if let Some(baseline) = projection.purge_baseline() {
        let expected = crate::codec::canonical_json(PURGE_BASELINE_TYPE, baseline)?;
        let document = match rows.purge_baselines.get(key) {
            Some((_, reference, _)) => {
                let stored = domain
                    .document(*reference)
                    .ok_or_else(|| corrupt("purge baseline document is missing"))?;
                if stored == &expected {
                    *reference
                } else {
                    let replacement = persistence.prepare_document(expected)?;
                    let reference = replacement.reference();
                    prepared.push(replacement);
                    reference
                }
            }
            None => {
                let document = persistence.prepare_document(expected)?;
                let reference = document.reference();
                prepared.push(document);
                reference
            }
        };
        facts.insert(purge_baseline_fact(key, document)?);
    }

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

pub(super) fn document_allocators(
    projection: &PlanningProjection,
) -> Result<BTreeMap<RevisionPath, ProjectRevision>> {
    let mut allocators = projection
        .purge_baseline()
        .into_iter()
        .flat_map(|baseline| baseline.document_allocators().iter().copied())
        .collect::<BTreeMap<_, _>>();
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

pub(super) fn rebuild_planning_reviews(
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

pub(super) fn ensure_lifecycle_review_ownership(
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

pub(super) fn validate_document_allocators(
    rows: &DecodedRows,
    key: &ProjectKey,
    current: Option<&crate::PlanningCandidate>,
    history: &[CandidateHistory],
) -> Result<()> {
    let mut allocators = rows
        .purge_baselines
        .get(key)
        .into_iter()
        .flat_map(|(baseline, _, _)| baseline.document_allocators().iter().copied())
        .collect::<BTreeMap<_, _>>();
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

pub(super) fn decode_project_state(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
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

pub(super) fn decode_draft(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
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

pub(super) fn decode_candidate(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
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

pub(super) fn decode_selection(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
    let fields = fact.fields();
    let workspace = workspace(&fields[0], "selection workspace")?;
    let revision = revision_path(&fields[1], "selected revision")?;
    let key = ProjectKey::new(workspace, revision.path().project());
    if !rows.selections.entry(key).or_default().insert(revision) {
        return Err(corrupt("duplicate selected revision"));
    }
    Ok(())
}

pub(super) fn decode_planning_document(
    fact: &AuthoritativeFact,
    rows: &mut DecodedRows,
) -> Result<()> {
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

pub(super) fn decode_named_reference(
    fact: &AuthoritativeFact,
    rows: &mut DecodedRows,
) -> Result<()> {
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

pub(super) fn decode_dependency(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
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

pub(super) fn decode_lineage(fact: &AuthoritativeFact, rows: &mut DecodedRows) -> Result<()> {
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

fn decode_purge_baseline(
    domain: &DomainState,
    fact: &AuthoritativeFact,
    rows: &mut DecodedRows,
) -> Result<()> {
    let fields = fact.fields();
    let key = project_key(&fields[0], &fields[1], "purge baseline")?;
    let document = document_reference(&fields[2], "purge baseline document")?;
    let body = domain
        .document(document)
        .ok_or_else(|| corrupt("purge baseline document is missing"))?;
    let baseline = crate::codec::decode_canonical_json::<PlanningPurgeBaseline>(
        body,
        PURGE_BASELINE_TYPE,
        "purge baseline",
    )?;
    baseline.validate()?;
    insert_unique(
        &mut rows.purge_baselines,
        key,
        (baseline, document, fact.clone()),
        "purge baseline",
    )
}

pub(super) fn ensure_no_orphan_project_rows(rows: &DecodedRows) -> Result<()> {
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
    referenced.extend(rows.purge_baselines.keys().cloned());
    if referenced
        .into_iter()
        .any(|key| !rows.projects.contains_key(&key))
    {
        return Err(corrupt("planning relation exists without a project state"));
    }
    Ok(())
}

pub(super) fn project_state_fact(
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

pub(super) fn draft_fact(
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

pub(super) fn candidate_fact(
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

pub(super) fn selection_fact(
    workspace: &WorkspaceName,
    revision: RevisionPath,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Selection,
        [
            workspace_value(workspace),
            Value::Text(revision.to_string()),
        ],
    )
}

pub(super) fn planning_document_fact(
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

pub(super) fn named_reference_fact(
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

pub(super) fn dependency_fact(
    workspace: &WorkspaceName,
    dependency: Dependency,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::Dependency,
        [
            workspace_value(workspace),
            Value::Text(dependency.predecessor().to_string()),
            Value::Text(dependency.dependent().to_string()),
        ],
    )
}

pub(super) fn lineage_fact(key: &ProjectKey, lineage: Lineage) -> Result<AuthoritativeFact> {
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

fn purge_baseline_fact(key: &ProjectKey, document: DocumentReference) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::PurgeBaseline,
        [
            workspace_value(key.workspace()),
            Value::Text(key.project().to_string()),
            document.to_value(),
        ],
    )
}

pub(super) fn project_facts(
    domain: &DomainState,
    key: &ProjectKey,
) -> Result<BTreeSet<AuthoritativeFact>> {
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
        | Relation::GitBasisOwner
        | Relation::GitBasisRetired
        | Relation::VersionDecision => Ok(false),
        Relation::PurgeBaseline => Ok(workspace(&fields[0], "fact workspace")? == *key.workspace()
            && ProjectPath::from_str(text(&fields[1], "fact project")?)
                .map_err(|error| corrupt(format!("invalid fact project: {error}")))?
                == key.project()),
    }
}

pub(super) fn decode_draft_state(value: &Value, project: ProjectPath) -> Result<DraftState> {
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

pub(super) fn decode_candidate_state(
    value: &Value,
    project: ProjectPath,
) -> Result<CandidateState> {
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

pub(super) fn encode_optional_project_revision(revision: Option<ProjectRevision>) -> Value {
    Value::Tuple(
        revision
            .map(|revision| Value::U64(u64::from(revision.get())))
            .into_iter()
            .collect(),
    )
}

pub(super) fn encode_draft_state(state: DraftState) -> Value {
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

pub(super) fn encode_candidate_state(state: CandidateState) -> Value {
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

pub(super) fn encode_lineage_kind(kind: LineageKind) -> Value {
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

pub(super) fn decode_lineage_kind(value: &Value) -> Result<LineageKind> {
    match enum_variant(value, LINEAGE_KIND_TYPE, "lineage kind")? {
        0 => Ok(LineageKind::Supersedes),
        1 => Ok(LineageKind::Reopens),
        2 => Ok(LineageKind::Remediates),
        3 => Ok(LineageKind::SplitFrom),
        4 => Ok(LineageKind::MergedFrom),
        _ => Err(corrupt("lineage kind has an unknown variant")),
    }
}
