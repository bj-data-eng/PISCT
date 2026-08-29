use super::transaction_boundary::StoreSql as _;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::Serialize;
use turso::{Connection, Error as TursoError, Value};

use super::sha256;

use super::{
    check_policy::{AcceptedCheckPolicy, CheckDisposition, CheckPolicyError},
    domain::{Body, ContextDigest, CoordinationRole, SectionKind, WorkspaceId},
    git_span::AssignmentGitBasis,
    lifecycle::{ActionRecord, StoredActionKind, dependency_edges_from_body},
    path::{EntityKind, HierarchyPath, RevisionPath},
    role::{
        CheckDispositionInput, CycleCleanupPublicationView, GitEvidenceSetView, PromptCheck,
        PromptEnvelope, PromptSection, RepositoryBasisView, ReturnContract, SectionKindInput,
        SequenceReviewCandidateView,
    },
    store::CoordinationStore,
    workflow::{EnginePrimitive, ReviewKind, TargetSelector, active_workflow},
};

#[derive(Debug)]
pub(super) enum PromptError {
    Backend(TursoError),
    Serialize(serde_json::Error),
    Model(super::domain::ModelError),
    MissingSnapshot,
    MissingCleanupPublication,
    MissingDependencyRevision(String),
    InvalidPlanningLineage,
    InvalidSectionGraph,
    SequenceCandidate(String),
    Git(super::git_store::GitStoreError),
    Policy(CheckPolicyError),
}

impl fmt::Display for PromptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(formatter, "prompt state read failed: {error}"),
            Self::Serialize(error) => write!(formatter, "prompt serialization failed: {error}"),
            Self::Model(error) => error.fmt(formatter),
            Self::MissingSnapshot => {
                formatter.write_str("assignment has no frozen planning snapshot")
            }
            Self::MissingCleanupPublication => {
                formatter.write_str("cycle cleanup has no exact current publication readback")
            }
            Self::MissingDependencyRevision(path) => {
                write!(
                    formatter,
                    "assignment dependency '{path}' has no frozen planning revision"
                )
            }
            Self::InvalidPlanningLineage => {
                formatter.write_str("assignment planning snapshot has invalid immutable lineage")
            }
            Self::InvalidSectionGraph => {
                formatter.write_str("selected prompt section graph is invalid")
            }
            Self::SequenceCandidate(reason) => write!(formatter, "{reason}"),
            Self::Git(error) => error.fmt(formatter),
            Self::Policy(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PromptError {}

impl From<TursoError> for PromptError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<serde_json::Error> for PromptError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

impl From<super::domain::ModelError> for PromptError {
    fn from(error: super::domain::ModelError) -> Self {
        Self::Model(error)
    }
}

impl From<super::git_store::GitStoreError> for PromptError {
    fn from(error: super::git_store::GitStoreError) -> Self {
        Self::Git(error)
    }
}

impl From<CheckPolicyError> for PromptError {
    fn from(error: CheckPolicyError) -> Self {
        Self::Policy(error)
    }
}

#[derive(Debug, Serialize)]
struct ContextInputs<'a> {
    frame: &'static str,
    action: &'a ActionRecord,
    summary: &'a Option<String>,
    repository_basis: &'a RepositoryBasisView,
    policy_blob: &'a str,
    policy_digest: &'a str,
    sections: &'a [PromptSection],
    sequence_candidates: &'a [SequenceReviewCandidateView],
    dependencies: &'a [String],
    cycle_cleanup_publication: &'a Option<CycleCleanupPublicationView>,
    git_evidence: &'a Option<GitEvidenceSetView>,
    checks: &'a [PromptCheck],
}

#[derive(Debug, Serialize)]
struct SelectedPlanningRevision {
    entity_path: String,
    revision_id: String,
    revision_path: String,
}

#[derive(Debug, Serialize)]
struct PlanningContextInputs<'a> {
    frame: &'static str,
    revisions: &'a [SelectedPlanningRevision],
    sections: &'a [PromptSection],
    sequence_candidates: &'a [SequenceReviewCandidateView],
    dependencies: &'a [String],
}

struct PlanningContextSelection {
    sections: Vec<PromptSection>,
    sequence_candidates: Vec<SequenceReviewCandidateView>,
    dependencies: Vec<String>,
    digest: ContextDigest,
}

pub(super) struct CompiledPrompt {
    pub(super) envelope: PromptEnvelope,
    pub(super) planning_context_digest: ContextDigest,
}

#[expect(
    clippy::too_many_lines,
    reason = "one compiler boundary assembles and digests the complete typed prompt envelope"
)]
pub(super) async fn compile_prompt(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    basis: &AssignmentGitBasis,
    policy: &AcceptedCheckPolicy,
    summary: Option<String>,
) -> Result<CompiledPrompt, PromptError> {
    let snapshot_id = action
        .planning_snapshot_id
        .as_ref()
        .ok_or(PromptError::MissingSnapshot)?;
    let connection = store.database.connect()?;
    let planning =
        planning_context_selection(&connection, workspace_id, action, snapshot_id.as_str()).await?;
    let sequence_candidates = planning.sequence_candidates;
    let sections = planning.sections;
    let dependencies = planning.dependencies;
    let cycle_cleanup_publication = if action.stage == super::workflow::LifecycleStage::CycleCleanup
    {
        let mut rows = connection
            .sql_query(
                "SELECT publication_id, publication_digest, remote_readback_sha
                 FROM coordination_cycle_publication_receipts
                 WHERE workspace_id = ? AND cycle_path = ? AND current = 1
                 ORDER BY recorded_sequence DESC LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(action.target_path.to_string()),
                ],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or(PromptError::MissingCleanupPublication)?;
        let view = CycleCleanupPublicationView {
            publication_id: row.get::<String>(0)?,
            publication_digest: row.get::<String>(1)?,
            remote_readback_sha: row.get::<String>(2)?,
        };
        if rows.next().await?.is_some() {
            return Err(PromptError::MissingCleanupPublication);
        }
        Some(view)
    } else {
        None
    };
    let objective = sections
        .iter()
        .find(|section| {
            section_belongs_to(section, &action.target_path)
                && matches!(
                    section.kind,
                    SectionKindInput::Objective | SectionKindInput::Purpose
                )
        })
        .or_else(|| {
            sections.iter().find(|section| {
                matches!(
                    section.kind,
                    SectionKindInput::Objective | SectionKindInput::Purpose
                )
            })
        })
        .map(|section| section.body.clone())
        .or(summary.clone())
        .unwrap_or_else(|| {
            format!(
                "Perform the {:?} action for {} at the {:?} stage.",
                action.action, action.target_path, action.stage
            )
        });
    let constraints = sections
        .iter()
        .filter(|section| section.kind == SectionKindInput::Constraint)
        .map(|section| section.body.clone())
        .collect::<Vec<_>>();
    let acceptance = sections
        .iter()
        .filter(|section| {
            section_belongs_to(section, &action.target_path)
                && section.kind == SectionKindInput::Acceptance
        })
        .map(|section| section.body.clone())
        .collect::<Vec<_>>();
    let checks = policy
        .policy()
        .applicable(action.role, action.stage, action.target_path.kind())?
        .into_iter()
        .map(|definition| PromptCheck {
            id: definition.id().to_owned(),
            disposition: match definition.disposition() {
                CheckDisposition::Required => CheckDispositionInput::Required,
                CheckDisposition::Advisory => CheckDispositionInput::Advisory,
            },
            provider: definition.provider().name().to_owned(),
        })
        .collect::<Vec<_>>();
    let repository_basis = repository_basis(basis);
    let git_evidence = if action.role == CoordinationRole::Reviewer {
        let evidence = store
            .git_evidence(workspace_id, &action.target_path)
            .await?;
        Some(
            if active_workflow()
                .ok()
                .and_then(|workflow| workflow.action(action.stage))
                .is_some_and(|definition| {
                    definition.target_selector == TargetSelector::CompletedTask
                })
            {
                evidence.direct
            } else {
                evidence.recursive
            },
        )
    } else {
        None
    };
    let inputs = ContextInputs {
        frame: "pisct:coordination:assignment-context:v2",
        action,
        summary: &summary,
        repository_basis: &repository_basis,
        policy_blob: policy.blob_id().as_str(),
        policy_digest: policy.digest().as_str(),
        sections: &sections,
        sequence_candidates: &sequence_candidates,
        dependencies: &dependencies,
        cycle_cleanup_publication: &cycle_cleanup_publication,
        git_evidence: &git_evidence,
        checks: &checks,
    };
    let context_digest = ContextDigest::parse(sha256::digest_hex(&serde_json::to_vec(&inputs)?))?;
    let (profile, required_skills) = profile(action, &sections);
    let return_contract = ReturnContract {
        required_fields: vec![
            "path".into(),
            "generation".into(),
            "context_digest".into(),
            "outcome".into(),
            "summary".into(),
        ],
        rejects_authored_commit_sha: true,
        exact_generation: action.generation,
        exact_context_digest: context_digest.as_str().to_owned(),
    };
    Ok(CompiledPrompt {
        envelope: PromptEnvelope {
            path: action.target_path.to_string(),
            role: action.role.into(),
            action: action.action.into(),
            stage: action.stage.into(),
            context_digest: context_digest.as_str().to_owned(),
            objective,
            constraints,
            acceptance,
            relevant_sections: sections,
            sequence_candidates,
            dependencies,
            cycle_cleanup_publication,
            repository_basis,
            git_evidence,
            checks,
            required_skills,
            profile,
            return_contract,
        },
        planning_context_digest: planning.digest,
    })
}

pub(super) async fn planning_context_digest(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    snapshot_id: &str,
) -> Result<ContextDigest, PromptError> {
    let connection = store.database.connect()?;
    planning_context_digest_with_connection(&connection, workspace_id, action, snapshot_id).await
}

pub(super) async fn planning_context_digest_with_connection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    snapshot_id: &str,
) -> Result<ContextDigest, PromptError> {
    Ok(
        planning_context_selection(connection, workspace_id, action, snapshot_id)
            .await?
            .digest,
    )
}

async fn planning_context_selection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    snapshot_id: &str,
) -> Result<PlanningContextSelection, PromptError> {
    validate_snapshot_lineage(connection, workspace_id, snapshot_id).await?;
    if active_workflow()
        .ok()
        .and_then(|workflow| workflow.stage(action.stage))
        .is_some_and(|stage| stage.engine_primitive == EnginePrimitive::PlanningAuthoring)
        && !snapshot_has_revisions(connection, workspace_id, snapshot_id).await?
    {
        return finish_planning_context(Vec::new(), Vec::new(), Vec::new(), Vec::new());
    }
    let sections = relevant_sections(connection, workspace_id, action, snapshot_id).await?;
    let dependencies =
        direct_dependency_revisions(connection, workspace_id, action, snapshot_id).await?;
    let revisions =
        selected_planning_revisions(connection, workspace_id, action, snapshot_id).await?;
    let snapshot_id = crate::coordination::domain::PlanningSnapshotId::parse(snapshot_id)?;
    let sequence_candidates = crate::coordination::sequence_storage::snapshot_candidate_views(
        connection,
        workspace_id,
        &snapshot_id,
    )
    .await
    .map_err(|error| PromptError::SequenceCandidate(error.to_string()))?;
    finish_planning_context(sections, sequence_candidates, dependencies, revisions)
}

async fn validate_snapshot_lineage(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &str,
) -> Result<(), PromptError> {
    let mut snapshot_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_planning_snapshots
             WHERE workspace_id = ? AND snapshot_id = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_owned()),
            ],
        )
        .await?;
    if snapshot_rows
        .next()
        .await?
        .is_none_or(|row| row.get::<i64>(0).ok() != Some(1))
    {
        return Err(PromptError::InvalidPlanningLineage);
    }
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path, revision.revision_number,
                    revision.revision_path, revision.entity_path,
                    document.document_id, entity.canonical_path
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             LEFT JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
             LEFT JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             LEFT JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
             WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?
             ORDER BY selection.entity_path, selection.revision_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_owned()),
            ],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let selected_path = HierarchyPath::parse(&row.get::<String>(0)?)
            .map_err(super::domain::ModelError::from)?;
        let Some(revision_number) = row.get::<Option<i64>>(1)? else {
            return Err(PromptError::InvalidPlanningLineage);
        };
        let Some(raw_revision_path) = row.get::<Option<String>>(2)? else {
            return Err(PromptError::InvalidPlanningLineage);
        };
        let revision_path =
            RevisionPath::parse(&raw_revision_path).map_err(super::domain::ModelError::from)?;
        let revision_entity_path = row
            .get::<Option<String>>(3)?
            .ok_or(PromptError::InvalidPlanningLineage)?;
        let document_id = row.get::<Option<String>>(4)?;
        let canonical_path = row.get::<Option<String>>(5)?;
        let selected_path_text = selected_path.to_string();
        if revision_number != i64::from(revision_path.revision().get())
            || revision_path.document() != &selected_path
            || revision_entity_path != selected_path_text
            || document_id.is_none()
            || canonical_path.as_deref() != Some(selected_path_text.as_str())
        {
            return Err(PromptError::InvalidPlanningLineage);
        }
    }

    let mut section_rows = connection
        .sql_query(
            "SELECT mutable.section_id
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             LEFT JOIN coordination_document_sections mutable
               ON mutable.workspace_id = revision.workspace_id
              AND mutable.document_id = revision.document_id
              AND mutable.section_id = section.section_id
             WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_owned()),
            ],
        )
        .await?;
    while let Some(row) = section_rows.next().await? {
        if row.get::<Option<String>>(0)?.is_none() {
            return Err(PromptError::InvalidPlanningLineage);
        }
    }
    Ok(())
}

fn finish_planning_context(
    sections: Vec<PromptSection>,
    sequence_candidates: Vec<SequenceReviewCandidateView>,
    dependencies: Vec<String>,
    revisions: Vec<SelectedPlanningRevision>,
) -> Result<PlanningContextSelection, PromptError> {
    let inputs = PlanningContextInputs {
        frame: "pisct:coordination:planning-context:v1",
        revisions: &revisions,
        sections: &sections,
        sequence_candidates: &sequence_candidates,
        dependencies: &dependencies,
    };
    let digest = ContextDigest::parse(sha256::digest_hex(&serde_json::to_vec(&inputs)?))?;
    Ok(PlanningContextSelection {
        sections,
        sequence_candidates,
        dependencies,
        digest,
    })
}

async fn snapshot_has_revisions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &str,
) -> Result<bool, PromptError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_snapshot_revisions selection
             JOIN coordination_planning_snapshots snapshot
               ON snapshot.snapshot_id = selection.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             WHERE snapshot.snapshot_id = ? AND snapshot.workspace_id = ? LIMIT 1",
            vec![
                Value::Text(snapshot_id.to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

async fn selected_planning_revisions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    snapshot_id: &str,
) -> Result<Vec<SelectedPlanningRevision>, PromptError> {
    let mut required_paths = ancestors_inclusive(&action.target_path)
        .into_iter()
        .map(|path| path.to_string())
        .collect::<BTreeSet<_>>();
    required_paths.extend(action.dependencies.iter().map(ToString::to_string));
    let complete_scope = complete_planning_scope(action);
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path, revision.revision_id, revision.revision_path
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             WHERE snapshot.snapshot_id = ? AND snapshot.workspace_id = ?
             ORDER BY selection.entity_path",
            vec![
                Value::Text(snapshot_id.to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    let mut revisions = Vec::with_capacity(required_paths.len());
    while let Some(row) = rows.next().await? {
        let entity_path = row.get::<String>(0)?;
        let parsed_path =
            HierarchyPath::parse(&entity_path).map_err(super::domain::ModelError::from)?;
        let required = required_paths.remove(&entity_path);
        let scoped_descendant = complete_scope
            && (parsed_path == action.target_path
                || parsed_path.is_descendant_of(&action.target_path));
        if required || scoped_descendant {
            revisions.push(SelectedPlanningRevision {
                entity_path,
                revision_id: row.get::<String>(1)?,
                revision_path: row.get::<String>(2)?,
            });
        }
    }
    if let Some(path) = required_paths.pop_first() {
        return Err(PromptError::MissingDependencyRevision(path));
    }
    Ok(revisions)
}

fn repository_basis(basis: &AssignmentGitBasis) -> RepositoryBasisView {
    RepositoryBasisView {
        repository_root: basis.repository_directory().as_str().to_owned(),
        worktree_root: basis.worktree_root().as_str().to_owned(),
        branch: basis.head_reference().as_str().to_owned(),
        base_commit: basis.base_commit().as_str().to_owned(),
        base_tree: basis.base_tree().as_str().to_owned(),
        status_digest: basis.preexisting_status().digest().as_str().to_owned(),
        authorized_write_paths: basis
            .authorized_write_set()
            .paths()
            .map(|path| path.as_str().to_owned())
            .collect(),
    }
}

fn profile(action: &ActionRecord, sections: &[PromptSection]) -> (String, Vec<String>) {
    match action.role {
        CoordinationRole::Coordinator => ("coordinator".into(), vec!["pisct:coordination".into()]),
        CoordinationRole::Reviewer => ("reviewer".into(), vec!["pisct:review".into()]),
        CoordinationRole::Worker => {
            let mut skills = vec!["pisct:worker".into()];
            if action.action == StoredActionKind::Implement
                && sections.iter().any(|section| {
                    let body = section.body.to_ascii_lowercase();
                    body.contains("rust")
                        || body.contains("state machine")
                        || body.contains("public api")
                })
            {
                skills.push("pisct:rust-modeling".into());
            }
            ("worker".into(), skills)
        }
    }
}

#[derive(Debug)]
struct RawPromptSection {
    document_path: String,
    revision_path: String,
    section_id: String,
    parent_id: Option<String>,
    ordinal: u32,
    kind: SectionKind,
    heading: String,
    body: String,
}

async fn relevant_sections(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    snapshot_id: &str,
) -> Result<Vec<PromptSection>, PromptError> {
    let snapshot_tasks = snapshot_task_paths(connection, workspace_id, snapshot_id).await?;
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path, revision.revision_path, section.section_id,
                    section.parent_section_id, section.ordinal, section.section_kind,
                    section.heading, section.body
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             JOIN coordination_document_sections mutable
               ON mutable.workspace_id = revision.workspace_id
              AND mutable.document_id = revision.document_id
              AND mutable.section_id = section.section_id
             WHERE snapshot.snapshot_id = ? AND snapshot.workspace_id = ?
               AND section.archived = 0
             ORDER BY selection.entity_path, section.parent_section_id, section.ordinal,
                      section.section_id",
            vec![
                Value::Text(snapshot_id.to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    let ancestors = ancestors_inclusive(&action.target_path);
    let complete_scope = complete_planning_scope(action);
    let direct_dependencies = action
        .dependencies
        .iter()
        .map(ToString::to_string)
        .collect::<BTreeSet<_>>();
    let mut raw = Vec::new();
    while let Some(row) = rows.next().await? {
        let document_path = row.get::<String>(0)?;
        let parsed_path =
            HierarchyPath::parse(&document_path).map_err(super::domain::ModelError::from)?;
        let ancestor = ancestors
            .iter()
            .any(|path| path.to_string() == document_path);
        let direct_dependency = direct_dependencies.contains(&document_path);
        let scoped_document = complete_scope
            && (parsed_path == action.target_path
                || parsed_path.is_descendant_of(&action.target_path));
        if !ancestor && !direct_dependency && !scoped_document {
            continue;
        }
        let kind = parse_section_kind(&row.get::<String>(5)?)?;
        let exact = document_path == action.target_path.to_string();
        if !(scoped_document
            || ancestor && selected_kind(exact, kind)
            || direct_dependency && selected_dependency_kind(kind))
        {
            continue;
        }
        let mut body = Body::normalize(row.get::<String>(7)?)?.as_str().to_owned();
        if kind == SectionKind::Dependency && !scoped_document {
            let direct_edges = dependency_edges_from_body(&body, &snapshot_tasks)
                .into_iter()
                .filter(|(target, dependency)| {
                    target == &action.target_path && action.dependencies.contains(dependency)
                })
                .collect::<Vec<_>>();
            if direct_edges.is_empty() {
                continue;
            }
            body = direct_edges
                .into_iter()
                .map(|(target, dependency)| format!("{dependency} -> {target}"))
                .collect::<Vec<_>>()
                .join("\n");
        }
        raw.push(RawPromptSection {
            document_path,
            revision_path: row.get::<String>(1)?,
            section_id: row.get::<String>(2)?,
            parent_id: row.get::<Option<String>>(3)?,
            ordinal: u32::try_from(row.get::<i64>(4)?)
                .map_err(|_| PromptError::InvalidSectionGraph)?,
            kind,
            heading: row.get::<String>(6)?,
            body,
        });
    }
    let order_keys = section_order_keys(&raw)?;
    let mut selected = raw
        .into_iter()
        .map(|section| {
            let order_key = order_keys
                .get(&section.section_id)
                .cloned()
                .ok_or(PromptError::InvalidSectionGraph)?;
            Ok((
                section.document_path,
                order_key,
                PromptSection {
                    revision_path: section.revision_path,
                    section_id: section.section_id,
                    kind: section.kind.into(),
                    heading: section.heading,
                    body: section.body,
                },
            ))
        })
        .collect::<Result<Vec<_>, PromptError>>()?;
    selected.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.2.section_id.cmp(&right.2.section_id))
    });
    Ok(selected
        .into_iter()
        .map(|(_, _, section)| section)
        .collect())
}

fn section_belongs_to(section: &PromptSection, path: &HierarchyPath) -> bool {
    let path = path.to_string();
    section
        .revision_path
        .strip_prefix(&path)
        .is_some_and(|suffix| {
            suffix.strip_prefix("/V").is_some_and(|revision| {
                !revision.is_empty() && revision.bytes().all(|byte| byte.is_ascii_digit())
            })
        })
}

async fn snapshot_task_paths(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &str,
) -> Result<Vec<HierarchyPath>, PromptError> {
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             WHERE snapshot.snapshot_id = ? AND snapshot.workspace_id = ?
             ORDER BY selection.entity_path",
            vec![
                Value::Text(snapshot_id.to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    let mut tasks = Vec::new();
    while let Some(row) = rows.next().await? {
        let path = HierarchyPath::parse(&row.get::<String>(0)?)
            .map_err(super::domain::ModelError::from)?;
        if path.kind() == EntityKind::Task {
            tasks.push(path);
        }
    }
    Ok(tasks)
}

async fn direct_dependency_revisions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    snapshot_id: &str,
) -> Result<Vec<String>, PromptError> {
    if action.dependencies.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path, revision.revision_path
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             WHERE snapshot.snapshot_id = ? AND snapshot.workspace_id = ?
             ORDER BY selection.entity_path, revision.revision_path",
            vec![
                Value::Text(snapshot_id.to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    let mut revisions = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        revisions.insert(row.get::<String>(0)?, row.get::<String>(1)?);
    }
    action
        .dependencies
        .iter()
        .map(|dependency| {
            let path = dependency.to_string();
            revisions
                .get(&path)
                .map(|revision| format!("{path} @ {revision}"))
                .ok_or(PromptError::MissingDependencyRevision(path))
        })
        .collect()
}

fn ancestors_inclusive(path: &HierarchyPath) -> Vec<HierarchyPath> {
    let mut values = vec![path.clone()];
    let mut current = path.clone();
    while let Some(parent) = current.parent() {
        values.push(parent.clone());
        current = parent;
    }
    values
}

fn complete_planning_scope(action: &ActionRecord) -> bool {
    active_workflow()
        .ok()
        .and_then(|workflow| workflow.stage(action.stage))
        .is_some_and(|stage| {
            stage.engine_primitive == EnginePrimitive::PlanningAuthoring
                || stage.review_kind == ReviewKind::Planning
        })
}

const fn selected_kind(exact: bool, kind: SectionKind) -> bool {
    if exact {
        matches!(
            kind,
            SectionKind::Objective
                | SectionKind::Purpose
                | SectionKind::Scope
                | SectionKind::Constraint
                | SectionKind::Acceptance
                | SectionKind::Evidence
                | SectionKind::Dependency
                | SectionKind::ReturnContract
        )
    } else {
        matches!(
            kind,
            SectionKind::Objective
                | SectionKind::Purpose
                | SectionKind::Constraint
                | SectionKind::Dependency
        )
    }
}

const fn selected_dependency_kind(kind: SectionKind) -> bool {
    matches!(
        kind,
        SectionKind::Objective
            | SectionKind::Purpose
            | SectionKind::Constraint
            | SectionKind::Acceptance
            | SectionKind::ReturnContract
    )
}

fn section_order_keys(
    sections: &[RawPromptSection],
) -> Result<BTreeMap<String, Vec<u32>>, PromptError> {
    let mut by_id = BTreeMap::new();
    for section in sections {
        by_id.insert(section.section_id.clone(), section);
    }
    let mut output = BTreeMap::new();
    for section in sections {
        let mut ordinals = vec![section.ordinal];
        let mut parent = section.parent_id.as_ref();
        let mut visited = BTreeSet::new();
        while let Some(parent_id) = parent {
            if !visited.insert(parent_id) {
                return Err(PromptError::InvalidSectionGraph);
            }
            let Some(parent_section) = by_id.get(parent_id) else {
                // A selected child may have an unselected narrative parent. The stable
                // section ID remains sufficient; its own ordinal is still deterministic.
                break;
            };
            ordinals.push(parent_section.ordinal);
            parent = parent_section.parent_id.as_ref();
        }
        ordinals.reverse();
        output.insert(section.section_id.clone(), ordinals);
    }
    Ok(output)
}

fn parse_section_kind(value: &str) -> Result<SectionKind, PromptError> {
    match value {
        "purpose" => Ok(SectionKind::Purpose),
        "objective" => Ok(SectionKind::Objective),
        "scope" => Ok(SectionKind::Scope),
        "constraint" => Ok(SectionKind::Constraint),
        "acceptance" => Ok(SectionKind::Acceptance),
        "evidence" => Ok(SectionKind::Evidence),
        "dependency" => Ok(SectionKind::Dependency),
        "return_contract" => Ok(SectionKind::ReturnContract),
        "narrative" => Ok(SectionKind::Narrative),
        _ => Err(PromptError::InvalidSectionGraph),
    }
}

impl From<SectionKind> for SectionKindInput {
    fn from(value: SectionKind) -> Self {
        match value {
            SectionKind::Purpose => Self::Purpose,
            SectionKind::Objective => Self::Objective,
            SectionKind::Scope => Self::Scope,
            SectionKind::Constraint => Self::Constraint,
            SectionKind::Acceptance => Self::Acceptance,
            SectionKind::Evidence => Self::Evidence,
            SectionKind::Dependency => Self::Dependency,
            SectionKind::ReturnContract => Self::ReturnContract,
            SectionKind::Narrative => Self::Narrative,
        }
    }
}
