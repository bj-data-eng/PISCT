use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as JsonValue;
use turso::Value;

#[cfg(test)]
use super::test_support::{SnapshotCheckpoint, SnapshotTestControl, record_projection_query};
use super::{
    DashboardSnapshotError, ProjectionBudget, dashboard_u64, dashboard_workspace_key,
    model::{
        DashboardAssignment, DashboardCycleDeclaration, DashboardEntity, DashboardFinding,
        DashboardGeneration, DashboardGit, DashboardGitBasis, DashboardGitSpan, DashboardIssue,
        DashboardOpenedReconciliation, DashboardProject, DashboardReconciliation,
        DashboardReconciliationAction, DashboardSnapshot, DashboardWorkspace,
    },
};
use crate::coordination::{
    issues::{
        IssueCommentCount, IssueCurrent, IssueCurrentStorage, IssueId, IssuePriority,
        IssueRevision, IssueSequence, IssueState, IssueTitle,
    },
    lifecycle,
    path::{EntityKind, HierarchyPath},
    role::direct_reopen_contract::{
        CoordinatorReopenResult, CurrentReconciliationView, MAX_REOPEN_CLOSURE_ROWS,
        MAX_REOPEN_PAYLOAD_BYTES, ReconciliationState, ReseededActionState,
    },
    sequence::StoredSequenceDeclaration,
    sha256,
    store::CoordinationStoreError,
    transaction_boundary::StoreSql as _,
    workflow::{WorkflowDefinition, active_workflow},
};

pub(super) struct FieldByteBudget {
    remaining: usize,
}

impl FieldByteBudget {
    pub(super) const fn new(limit: usize) -> Self {
        Self { remaining: limit }
    }

    fn charge(&mut self, value: &str) -> Result<(), DashboardSnapshotError> {
        self.remaining = self
            .remaining
            .checked_sub(value.len())
            .ok_or(DashboardSnapshotError::SnapshotByteBudgetExceeded)?;
        Ok(())
    }

    fn charge_optional(&mut self, value: Option<&str>) -> Result<(), DashboardSnapshotError> {
        if let Some(value) = value {
            self.charge(value)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) struct SnapshotLimit {
    pub(super) collection: &'static str,
    pub(super) maximum: usize,
}

impl SnapshotLimit {
    const fn new(collection: &'static str, maximum: usize) -> Self {
        Self {
            collection,
            maximum,
        }
    }

    pub(super) const fn exceeded(self) -> DashboardSnapshotError {
        DashboardSnapshotError::SnapshotLimitExceeded {
            collection: self.collection,
            limit: self.maximum,
        }
    }
}

pub(super) const WORKSPACES: SnapshotLimit = SnapshotLimit::new("workspaces", 32);
pub(super) const PROJECTS_PER_WORKSPACE: SnapshotLimit =
    SnapshotLimit::new("projects per workspace", 128);
pub(super) const PROJECTS_TOTAL: SnapshotLimit = SnapshotLimit::new("projects total", 512);
pub(super) const ENTITIES_TOTAL: SnapshotLimit = SnapshotLimit::new("entities total", 4_096);
pub(super) const REVISIONS_PER_ENTITY: SnapshotLimit =
    SnapshotLimit::new("revisions per entity", 64);
pub(super) const REVISIONS_TOTAL: SnapshotLimit = SnapshotLimit::new("revisions total", 8_192);
pub(super) const ASSIGNMENTS_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("assignments per project", 2_048);
pub(super) const ASSIGNMENTS_TOTAL: SnapshotLimit = SnapshotLimit::new("assignments total", 4_096);
pub(super) const CYCLE_DECLARATIONS_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("reviewed cycle declarations per project", 256);
pub(super) const CYCLE_DECLARATIONS_TOTAL: SnapshotLimit =
    SnapshotLimit::new("reviewed cycle declarations total", 1_024);
pub(super) const RECONCILIATION_ACTIONS_TOTAL: SnapshotLimit =
    SnapshotLimit::new("direct-reopen reconciliation actions total", 4_096);
pub(super) const DEPENDENCIES_PER_ASSIGNMENT: SnapshotLimit =
    SnapshotLimit::new("dependencies per assignment", 64);
pub(super) const DEPENDENCIES_TOTAL: SnapshotLimit =
    SnapshotLimit::new("dependencies total", 16_384);
pub(super) const FINDINGS_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("findings per project", 100);
pub(super) const FINDINGS_TOTAL: SnapshotLimit = SnapshotLimit::new("findings total", 1_024);
pub(super) const ISSUES_PER_PROJECT: SnapshotLimit = SnapshotLimit::new("issues per project", 100);
pub(super) const ISSUES_TOTAL: SnapshotLimit = SnapshotLimit::new("issues total", 1_024);
pub(super) const VERIFICATION_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("verification records per project", 20);
pub(super) const VERIFICATION_TOTAL: SnapshotLimit =
    SnapshotLimit::new("verification records total", 1_024);
pub(super) const GIT_BASES_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("Git bases per project", 20);
pub(super) const GIT_SPANS_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("Git spans per project", 20);
pub(super) const GIT_TOTAL: SnapshotLimit = SnapshotLimit::new("Git records total", 2_048);
pub(super) const GENERATION_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("generation records per project", 20);
pub(super) const GENERATION_TOTAL: SnapshotLimit =
    SnapshotLimit::new("generation records total", 1_024);
pub(super) const UNIFIED_STATE_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("unified closure records per project", 256);
pub(super) const UNIFIED_STATE_TOTAL: SnapshotLimit =
    SnapshotLimit::new("unified closure records total", 4_096);

#[derive(Clone, Copy)]
pub(super) enum ProjectionQueryKind {
    Selection,
    Entities,
    Revisions,
    Assignments,
    AssignmentDependencies,
    ReviewReceipts,
    Findings,
    IssueValidation,
    IssueTotals,
    Issues,
    Verification,
    GitBases,
    GitSpans,
    Generation,
    LifecycleStage,
    ReconciliationReceipts,
    ReconciliationActions,
    CycleDeclarations,
    UnifiedState,
}

pub(super) struct ProjectionQueries<'connection> {
    connection: &'connection turso::Connection,
}

impl<'connection> ProjectionQueries<'connection> {
    pub(super) const fn new(connection: &'connection turso::Connection) -> Self {
        Self { connection }
    }

    pub(super) async fn query(
        &self,
        kind: ProjectionQueryKind,
        sql: &str,
        parameters: Vec<Value>,
    ) -> Result<turso::Rows, turso::Error> {
        #[cfg(test)]
        record_projection_query(kind);
        #[cfg(not(test))]
        let _ = kind;
        self.connection.sql_query(sql, parameters).await
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct WorkspaceIdentity(String);

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ProjectKey {
    workspace: WorkspaceIdentity,
    path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProjectIdentity {
    key: ProjectKey,
    ordinal: usize,
}

struct SelectedWorkspace {
    identity: WorkspaceIdentity,
    workspace_key: String,
    title: String,
    cursor: u64,
    project_indices: Vec<usize>,
}

struct SelectedProject {
    identity: ProjectIdentity,
    title: String,
    repository_root: String,
}

#[derive(Default)]
struct ProjectPayload {
    lifecycle_stage: Option<String>,
    planning: Option<JsonValue>,
    closure: Option<JsonValue>,
    reconciliation: Option<DashboardReconciliation>,
    accepted_reviews: BTreeMap<String, u64>,
    cycle_declarations: Vec<DashboardCycleDeclaration>,
    entities: Vec<DashboardEntity>,
    assignments: Vec<DashboardAssignment>,
    findings: Vec<DashboardFinding>,
    issues: Vec<DashboardIssue>,
    issue_total: u64,
    verification: Vec<JsonValue>,
    git: DashboardGit,
    generation: Vec<DashboardGeneration>,
}

struct Selection {
    workspaces: Vec<SelectedWorkspace>,
    projects: Vec<SelectedProject>,
    project_indices: BTreeMap<ProjectKey, usize>,
}

impl Selection {
    fn project_index(
        &self,
        workspace_id: String,
        project_path: String,
        project_ordinal: i64,
    ) -> Result<usize, DashboardSnapshotError> {
        let ordinal = positive_ordinal(project_ordinal, "project ordinal")?;
        let key = ProjectKey {
            workspace: WorkspaceIdentity(workspace_id),
            path: project_path,
        };
        let index = self.project_indices.get(&key).copied().ok_or_else(|| {
            corrupt("dashboard payload row references an unselected workspace or project")
        })?;
        if self.projects[index].identity.ordinal != ordinal {
            return Err(corrupt(
                "dashboard payload row carries an unmatched project ordinal",
            ));
        }
        Ok(index)
    }

    fn into_snapshot(self, payloads: Vec<ProjectPayload>) -> DashboardSnapshot {
        let mut payloads = payloads.into_iter().map(Some).collect::<Vec<_>>();
        let mut projects = self
            .projects
            .into_iter()
            .enumerate()
            .map(|(index, selected)| {
                let payload = payloads[index]
                    .take()
                    .expect("each selected project has one payload");
                DashboardProject {
                    path: selected.identity.key.path,
                    title: selected.title,
                    repository_root: selected.repository_root,
                    lifecycle_stage: payload.lifecycle_stage,
                    planning: payload.planning.unwrap_or_else(|| {
                        serde_json::json!({
                            "accepted": null,
                            "candidate": null,
                            "interrupted_stage": null,
                            "session": null,
                        })
                    }),
                    closure: payload.closure.unwrap_or_else(|| {
                        serde_json::json!({
                            "sprawl": [],
                            "resolutions": [],
                            "cleanup": [],
                            "finalization": null,
                        })
                    }),
                    reconciliation: payload.reconciliation,
                    cycle_declarations: payload.cycle_declarations,
                    entities: payload.entities,
                    assignments: payload.assignments,
                    findings: payload.findings,
                    issues_truncated: payload.issue_total
                        > u64::try_from(payload.issues.len())
                            .expect("dashboard issue limit fits u64"),
                    issue_total: payload.issue_total,
                    issues: payload.issues,
                    verification: payload.verification,
                    git: payload.git,
                    generation: payload.generation,
                }
            })
            .map(Some)
            .collect::<Vec<_>>();
        let workspaces = self
            .workspaces
            .into_iter()
            .map(|workspace| DashboardWorkspace {
                workspace_id: workspace.identity.0,
                workspace_key: workspace.workspace_key,
                title: workspace.title,
                cursor: workspace.cursor,
                projects: workspace
                    .project_indices
                    .into_iter()
                    .map(|index| {
                        projects[index]
                            .take()
                            .expect("selected project belongs to one workspace")
                    })
                    .collect(),
            })
            .collect();
        DashboardSnapshot {
            schema: "pisct:coordination:dashboard:v1",
            workspaces,
        }
    }
}

fn corrupt(reason: impl Into<String>) -> DashboardSnapshotError {
    CoordinationStoreError::CorruptPlanningData(reason.into()).into()
}

fn parse_dashboard_path(
    value: &str,
    collection: &str,
    role: &str,
) -> Result<HierarchyPath, DashboardSnapshotError> {
    HierarchyPath::parse(value).map_err(|error| {
        corrupt(format!(
            "dashboard {collection} {role} '{value}' is not canonical: {error}"
        ))
    })
}

fn positive_ordinal(value: i64, name: &str) -> Result<usize, DashboardSnapshotError> {
    let ordinal =
        usize::try_from(value).map_err(|_| corrupt(format!("dashboard {name} is negative")))?;
    if ordinal == 0 {
        return Err(corrupt(format!("dashboard {name} is zero")));
    }
    Ok(ordinal)
}

fn selected_projects_cte(per_workspace: usize, total: usize) -> String {
    format!(
        r#"
        WITH selected_workspaces AS MATERIALIZED (
            SELECT workspace_id, workspace_order
            FROM (
                SELECT workspace.workspace_id,
                       ROW_NUMBER() OVER (
                           ORDER BY COALESCE(runtime.provenance_key, workspace.workspace_id)
                       ) AS workspace_order
                FROM coordination_workspace_projection workspace
                LEFT JOIN coordination_workspace_runtime runtime USING (workspace_id)
                LEFT JOIN coordination_workspace_cursor cursor USING (workspace_id)
                GROUP BY workspace.workspace_id, runtime.provenance_key,
                         runtime.canonical_repository, workspace.title, cursor.cursor
            ) ranked_workspaces
            WHERE workspace_order <= {workspace_limit}
        ),
        project_candidates AS (
            SELECT workspace.workspace_id,
                   workspace.workspace_order,
                   entity.numeric_code AS project_code,
                   entity.canonical_path AS project_path,
                   entity.title AS project_title,
                   repository.canonical_root AS repository_root,
                   ROW_NUMBER() OVER (
                       PARTITION BY workspace.workspace_id ORDER BY entity.numeric_code
                   ) AS collection_row
            FROM selected_workspaces workspace
            JOIN coordination_entity_projection entity
              ON entity.workspace_id = workspace.workspace_id
             AND entity.kind = 'project'
            JOIN coordination_project_repository_projection link
              ON link.project_entity_id = entity.entity_id
            JOIN coordination_repository_projection repository
              ON repository.repository_id = link.repository_id
        ),
        selected_projects AS MATERIALIZED (
            SELECT *, ROW_NUMBER() OVER (
                       ORDER BY workspace_order, project_code
                   ) AS project_ordinal
            FROM project_candidates
            WHERE collection_row <= {per_workspace}
            ORDER BY workspace_order, project_code
            LIMIT {total}
        )
        "#,
        workspace_limit = WORKSPACES.maximum,
    )
}

fn payload_cte() -> String {
    selected_projects_cte(PROJECTS_PER_WORKSPACE.maximum, PROJECTS_TOTAL.maximum)
}

async fn load_selection(
    queries: &ProjectionQueries<'_>,
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
    #[cfg(test)] control: &mut Option<SnapshotTestControl>,
) -> Result<Selection, DashboardSnapshotError> {
    let mut rows = queries
        .query(
            ProjectionQueryKind::Selection,
            "SELECT workspace.workspace_id,
                    runtime.provenance_key,
                    runtime.canonical_repository,
                    workspace.title,
                    cursor.cursor
             FROM coordination_workspace_projection workspace
             LEFT JOIN coordination_workspace_runtime runtime USING (workspace_id)
             LEFT JOIN coordination_workspace_cursor cursor USING (workspace_id)
             GROUP BY workspace.workspace_id, runtime.provenance_key,
                      runtime.canonical_repository, workspace.title, cursor.cursor
             ORDER BY COALESCE(runtime.provenance_key, workspace.workspace_id)
             LIMIT ?",
            vec![Value::Integer(
                i64::try_from(WORKSPACES.maximum + 1).expect("workspace limit fits SQLite"),
            )],
        )
        .await?;
    let mut workspaces = Vec::new();
    let mut workspace_indices = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        budget.check()?;
        if workspaces.len() == WORKSPACES.maximum {
            return Err(WORKSPACES.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let workspace_key = dashboard_workspace_key(
            row.get::<Option<String>>(1)?,
            row.get::<Option<String>>(2)?.as_deref(),
            &workspace_id,
        )?;
        let identity = WorkspaceIdentity(workspace_id);
        if workspace_indices
            .insert(identity.clone(), workspaces.len())
            .is_some()
        {
            return Err(corrupt("dashboard selected a duplicate workspace identity"));
        }
        workspaces.push(SelectedWorkspace {
            identity,
            workspace_key,
            title: row.get::<String>(3)?,
            cursor: dashboard_u64(row.get::<i64>(4)?, "workspace cursor")?,
            project_indices: Vec::new(),
        });
    }
    #[cfg(test)]
    if let Some(control) = control.as_mut() {
        control
            .checkpoint(SnapshotCheckpoint::WorkspacesSelected)
            .await;
    }

    let sql = format!(
        "{} SELECT workspace_id, project_path, project_title, repository_root,
                   project_ordinal, collection_row
             FROM selected_projects
             ORDER BY project_ordinal",
        selected_projects_cte(
            PROJECTS_PER_WORKSPACE.maximum + 1,
            PROJECTS_TOTAL.maximum + 1
        )
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Selection, &sql, Vec::new())
        .await?;
    let mut projects = Vec::new();
    let mut project_indices = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let collection_row = positive_ordinal(row.get::<i64>(5)?, "project collection row")?;
        if collection_row > PROJECTS_PER_WORKSPACE.maximum {
            return Err(PROJECTS_PER_WORKSPACE.exceeded());
        }
        if projects.len() == PROJECTS_TOTAL.maximum {
            return Err(PROJECTS_TOTAL.exceeded());
        }
        let workspace = WorkspaceIdentity(row.get::<String>(0)?);
        let workspace_index = workspace_indices.get(&workspace).copied().ok_or_else(|| {
            corrupt("dashboard selected project references an unselected workspace")
        })?;
        let project_path = row.get::<String>(1)?;
        parse_dashboard_path(&project_path, "entities", "project entity path")?;
        let key = ProjectKey {
            workspace,
            path: project_path,
        };
        let ordinal = positive_ordinal(row.get::<i64>(4)?, "project ordinal")?;
        if ordinal != projects.len() + 1 {
            return Err(corrupt(
                "dashboard selected project ordinal is not contiguous",
            ));
        }
        if project_indices
            .insert(key.clone(), projects.len())
            .is_some()
        {
            return Err(corrupt("dashboard selected a duplicate project identity"));
        }
        workspaces[workspace_index]
            .project_indices
            .push(projects.len());
        projects.push(SelectedProject {
            identity: ProjectIdentity { key, ordinal },
            title: row.get::<String>(2)?,
            repository_root: row.get::<String>(3)?,
        });
    }
    let selection = Selection {
        workspaces,
        projects,
        project_indices,
    };
    for workspace in &selection.workspaces {
        field_budget.charge(&workspace.identity.0)?;
        field_budget.charge(&workspace.workspace_key)?;
        field_budget.charge(&workspace.title)?;
    }
    for project in &selection.projects {
        field_budget.charge(&project.identity.key.path)?;
        field_budget.charge(&project.title)?;
        field_budget.charge(&project.repository_root)?;
    }
    Ok(selection)
}

pub(super) async fn load_snapshot(
    connection: &turso::Connection,
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
    #[cfg(test)] mut control: Option<SnapshotTestControl>,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    let queries = ProjectionQueries::new(connection);
    let selection = load_selection(
        &queries,
        budget,
        field_budget,
        #[cfg(test)]
        &mut control,
    )
    .await?;
    let mut payloads = (0..selection.projects.len())
        .map(|_| ProjectPayload::default())
        .collect::<Vec<_>>();
    let entity_locations =
        load_entities(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_revisions(
        &queries,
        &selection,
        &entity_locations,
        &mut payloads,
        budget,
        field_budget,
    )
    .await?;
    let assignment_locations =
        load_assignments(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_dependencies(
        &queries,
        &selection,
        &assignment_locations,
        &mut payloads,
        budget,
        field_budget,
    )
    .await?;
    load_current_review_receipts(&queries, &selection, &mut payloads, budget).await?;
    load_findings(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_issues(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_verification(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_git(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_generation(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_lifecycle_stages(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_unified_state(&queries, &selection, &mut payloads, budget, field_budget).await?;
    derive_central_loop_facts(&mut payloads, field_budget)?;
    load_cycle_declarations(&queries, &selection, &mut payloads, budget, field_budget).await?;
    load_reconciliation_states(&queries, &selection, &mut payloads, budget, field_budget).await?;
    #[cfg(test)]
    if let Some(control) = control.as_mut() {
        control
            .checkpoint(SnapshotCheckpoint::RevisionsLoaded)
            .await;
    }
    budget.check()?;
    Ok(selection.into_snapshot(payloads))
}

fn snapshot_basis_json(
    id: Option<String>,
    digest: Option<String>,
) -> Result<JsonValue, DashboardSnapshotError> {
    match (id, digest) {
        (Some(id), Some(digest)) => Ok(serde_json::json!({
            "snapshot_id": id,
            "snapshot_digest": digest,
        })),
        (None, None) => Ok(JsonValue::Null),
        _ => Err(corrupt(
            "dashboard planning snapshot identity and digest disagree",
        )),
    }
}

fn charge_json(
    field_budget: &mut FieldByteBudget,
    value: &JsonValue,
) -> Result<(), DashboardSnapshotError> {
    match value {
        JsonValue::String(value) => field_budget.charge(value),
        JsonValue::Array(values) => {
            for value in values {
                charge_json(field_budget, value)?;
            }
            Ok(())
        }
        JsonValue::Object(values) => {
            for value in values.values() {
                charge_json(field_budget, value)?;
            }
            Ok(())
        }
        JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) => Ok(()),
    }
}

fn closure_collection_mut<'a>(
    payload: &'a mut ProjectPayload,
    name: &str,
) -> Result<&'a mut Vec<JsonValue>, DashboardSnapshotError> {
    payload
        .closure
        .as_mut()
        .and_then(JsonValue::as_object_mut)
        .and_then(|closure| closure.get_mut(name))
        .and_then(JsonValue::as_array_mut)
        .ok_or_else(|| corrupt("dashboard unified closure accumulator is malformed"))
}

async fn load_unified_state(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    for payload in payloads.iter_mut() {
        payload.closure = Some(serde_json::json!({
            "sprawl": [],
            "resolutions": [],
            "cleanup": [],
            "finalization": null,
        }));
    }

    let sql = format!(
        "{} SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   planning.accepted_snapshot_id, planning.accepted_snapshot_digest,
                   planning.candidate_snapshot_id, planning.candidate_snapshot_digest,
                   planning.interrupted_stage,
                   session.session_id, session.generation, session.context_digest,
                   session.state, session.opened_stage,
                   session.accepted_snapshot_id, session.accepted_snapshot_digest,
                   session.candidate_snapshot_id, session.candidate_snapshot_digest,
                   session.repository_basis_digest, session.allocation_cursor,
                   session.reopen_authority_json
             FROM selected_projects project
             LEFT JOIN coordination_project_planning_projection planning
               ON planning.workspace_id = project.workspace_id
              AND planning.project_path = project.project_path
             LEFT JOIN coordination_planning_session_projection session
               ON session.workspace_id = project.workspace_id
              AND session.project_path = project.project_path
             ORDER BY project.project_ordinal",
        payload_cte(),
    );
    let mut rows = queries
        .query(ProjectionQueryKind::UnifiedState, &sql, Vec::new())
        .await?;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let project_index = selection.project_index(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let accepted =
            snapshot_basis_json(row.get::<Option<String>>(3)?, row.get::<Option<String>>(4)?)?;
        let candidate =
            snapshot_basis_json(row.get::<Option<String>>(5)?, row.get::<Option<String>>(6)?)?;
        let interrupted_stage = row.get::<Option<String>>(7)?;
        if let Some(stage) = interrupted_stage.as_deref()
            && active_workflow()
                .map_err(|error| corrupt(error.to_string()))?
                .lifecycle_stage_named(stage)
                .is_none()
        {
            return Err(corrupt(
                "dashboard planning state has an unknown interrupted stage",
            ));
        }
        let session = match row.get::<Option<String>>(8)? {
            None => JsonValue::Null,
            Some(session_id) => {
                let state = row.get::<String>(11)?;
                if !matches!(state.as_str(), "drafting" | "candidate_review") {
                    return Err(corrupt("dashboard planning session has an unknown state"));
                }
                let opened_stage = row.get::<String>(12)?;
                if active_workflow()
                    .map_err(|error| corrupt(error.to_string()))?
                    .lifecycle_stage_named(&opened_stage)
                    .is_none()
                {
                    return Err(corrupt(
                        "dashboard planning session has an unknown opened stage",
                    ));
                }
                let reopen_authority = row
                    .get::<Option<String>>(19)?
                    .map(|value| serde_json::from_str::<JsonValue>(&value))
                    .transpose()
                    .map_err(|error| {
                        corrupt(format!("dashboard reopen authority is invalid: {error}"))
                    })?
                    .unwrap_or(JsonValue::Null);
                serde_json::json!({
                    "session_id": session_id,
                    "project_path": row.get::<String>(1)?,
                    "generation": dashboard_u64(row.get::<i64>(9)?, "planning session generation")?,
                    "context_digest": row.get::<String>(10)?,
                    "state": state,
                    "opened_stage": opened_stage,
                    "accepted_snapshot": snapshot_basis_json(row.get::<Option<String>>(13)?, row.get::<Option<String>>(14)?)?,
                    "candidate_snapshot": snapshot_basis_json(row.get::<Option<String>>(15)?, row.get::<Option<String>>(16)?)?,
                    "repository_basis_digest": row.get::<String>(17)?,
                    "allocation_cursor": dashboard_u64(row.get::<i64>(18)?, "planning allocation cursor")?,
                    "reopen_authority": reopen_authority,
                })
            }
        };
        let planning = serde_json::json!({
            "accepted": accepted,
            "candidate": candidate,
            "interrupted_stage": interrupted_stage,
            "session": session,
        });
        charge_json(field_budget, &planning)?;
        payloads[project_index].planning = Some(planning);
    }

    let ranked_limit = UNIFIED_STATE_PER_PROJECT.maximum + 1;
    let total_limit = UNIFIED_STATE_TOTAL.maximum + 1;
    let sql = format!(
        r#"{}
        , candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   result.result_id, result.initiative_path, result.initiative_generation,
                   result.action_generation, result.verdict, result.result_digest,
                   result.correctness_receipt_id, result.correctness_receipt_digest,
                   result.repository_basis_digest, result.planning_basis_digest,
                   result.workflow_basis_digest, result.checks_basis_digest,
                   result.constraints_basis_digest, result.context_digest,
                   result.recorded_sequence,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY result.initiative_path, result.initiative_generation,
                                result.action_generation
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_sprawl_results result
              ON result.workspace_id = project.workspace_id
             AND result.current = 1
             AND (result.initiative_path = project.project_path
                  OR result.initiative_path LIKE project.project_path || '/%')
        )
        SELECT * FROM candidates WHERE collection_row <= {ranked_limit}
        ORDER BY project_ordinal, collection_row LIMIT {total_limit}"#,
        payload_cte(),
    );
    let mut rows = queries
        .query(ProjectionQueryKind::UnifiedState, &sql, Vec::new())
        .await?;
    let mut total = 0_usize;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(18)?, "sprawl collection row")?;
        if rank > UNIFIED_STATE_PER_PROJECT.maximum {
            return Err(UNIFIED_STATE_PER_PROJECT.exceeded());
        }
        if total == UNIFIED_STATE_TOTAL.maximum {
            return Err(UNIFIED_STATE_TOTAL.exceeded());
        }
        let project_index = selection.project_index(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let value = serde_json::json!({
            "result_id": row.get::<String>(3)?,
            "initiative_path": row.get::<String>(4)?,
            "initiative_generation": dashboard_u64(row.get::<i64>(5)?, "sprawl generation")?,
            "action_generation": dashboard_u64(row.get::<i64>(6)?, "sprawl action generation")?,
            "verdict": row.get::<String>(7)?,
            "result_digest": row.get::<String>(8)?,
            "correctness_receipt_id": row.get::<String>(9)?,
            "correctness_receipt_digest": row.get::<String>(10)?,
            "basis": {
                "repository_digest": row.get::<String>(11)?,
                "planning_digest": row.get::<String>(12)?,
                "workflow_digest": row.get::<String>(13)?,
                "checks_digest": row.get::<String>(14)?,
                "constraints_digest": row.get::<String>(15)?,
            },
            "context_digest": row.get::<String>(16)?,
            "recorded_sequence": dashboard_u64(row.get::<i64>(17)?, "sprawl sequence")?,
        });
        charge_json(field_budget, &value)?;
        closure_collection_mut(&mut payloads[project_index], "sprawl")?.push(value);
        total += 1;
    }

    let sql = format!(
        r#"{}
        , candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   link.link_id, link.source_evidence_id, link.source_evidence_digest,
                   link.source_initiative_path, link.source_initiative_generation,
                   link.planning_snapshot_id, link.planning_snapshot_digest,
                   link.planning_review_receipt_id, link.planning_review_receipt_digest,
                   link.link_digest, link.recorded_sequence,
                   CASE WHEN EXISTS (
                       SELECT 1 FROM coordination_planning_resolution_targets unresolved
                       WHERE unresolved.link_id = link.link_id
                         AND NOT EXISTS (
                             SELECT 1 FROM coordination_sprawl_results resolved
                             WHERE resolved.workspace_id = link.workspace_id
                               AND resolved.initiative_path = unresolved.target_path
                               AND resolved.initiative_generation = unresolved.target_generation
                               AND resolved.current = 1
                               AND resolved.verdict IN ('clean', 'report')
                         )
                   ) THEN 'open' ELSE 'resolved' END AS resolution_state,
                   (SELECT json_group_array(json_object(
                        'path', ordered.target_path,
                        'generation', ordered.target_generation,
                        'target_kind', ordered.target_kind
                    )) FROM (
                        SELECT target_path, target_generation, target_kind
                        FROM coordination_planning_resolution_targets target
                        WHERE target.link_id = link.link_id ORDER BY ordinal
                    ) ordered) AS targets_json,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY link.source_initiative_path,
                                link.source_initiative_generation, link.link_id
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_planning_resolution_links link
              ON link.workspace_id = project.workspace_id
             AND link.project_path = project.project_path
             AND link.current = 1
        )
        SELECT * FROM candidates WHERE collection_row <= {ranked_limit}
        ORDER BY project_ordinal, collection_row LIMIT {total_limit}"#,
        payload_cte(),
    );
    let mut rows = queries
        .query(ProjectionQueryKind::UnifiedState, &sql, Vec::new())
        .await?;
    total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(16)?, "resolution collection row")?;
        if rank > UNIFIED_STATE_PER_PROJECT.maximum {
            return Err(UNIFIED_STATE_PER_PROJECT.exceeded());
        }
        if total == UNIFIED_STATE_TOTAL.maximum {
            return Err(UNIFIED_STATE_TOTAL.exceeded());
        }
        let project_index = selection.project_index(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let targets =
            serde_json::from_str::<JsonValue>(&row.get::<String>(15)?).map_err(|error| {
                corrupt(format!("dashboard resolution targets are invalid: {error}"))
            })?;
        let target_count = targets.as_array().map_or(0, Vec::len);
        if target_count == 0 || target_count > 64 {
            return Err(corrupt(
                "dashboard resolution target count is outside 1..=64",
            ));
        }
        let value = serde_json::json!({
            "link_id": row.get::<String>(3)?,
            "source_evidence_id": row.get::<String>(4)?,
            "source_evidence_digest": row.get::<String>(5)?,
            "source_initiative_path": row.get::<String>(6)?,
            "source_initiative_generation": dashboard_u64(row.get::<i64>(7)?, "resolution source generation")?,
            "planning_snapshot_id": row.get::<String>(8)?,
            "planning_snapshot_digest": row.get::<String>(9)?,
            "planning_review_receipt_id": row.get::<String>(10)?,
            "planning_review_receipt_digest": row.get::<String>(11)?,
            "link_digest": row.get::<String>(12)?,
            "recorded_sequence": dashboard_u64(row.get::<i64>(13)?, "resolution sequence")?,
            "state": row.get::<String>(14)?,
            "targets": targets,
        });
        charge_json(field_budget, &value)?;
        closure_collection_mut(&mut payloads[project_index], "resolutions")?.push(value);
        total += 1;
    }

    let sql = format!(
        r#"{}
        , latest AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   attempt.attempt_id, attempt.cycle_path, attempt.cycle_generation,
                   attempt.action_generation, attempt.publication_id, attempt.outcome,
                   attempt.attempt_digest, attempt.recorded_sequence,
                   publication.publication_digest, publication.remote_readback_sha,
                   ROW_NUMBER() OVER (
                       PARTITION BY attempt.workspace_id, attempt.cycle_path
                       ORDER BY attempt.recorded_sequence DESC, attempt.attempt_id
                   ) AS cycle_row
            FROM selected_projects project
            JOIN coordination_cycle_cleanup_attempts attempt
              ON attempt.workspace_id = project.workspace_id
             AND (attempt.cycle_path = project.project_path
                  OR attempt.cycle_path LIKE project.project_path || '/%')
            JOIN coordination_cycle_publication_receipts publication
              ON publication.workspace_id = attempt.workspace_id
             AND publication.publication_id = attempt.publication_id
             AND publication.current = 1
        ), candidates AS (
            SELECT *, ROW_NUMBER() OVER (
                PARTITION BY workspace_id, project_path ORDER BY cycle_path
            ) AS collection_row
            FROM latest WHERE cycle_row = 1
        )
        SELECT * FROM candidates WHERE collection_row <= {ranked_limit}
        ORDER BY project_ordinal, collection_row LIMIT {total_limit}"#,
        payload_cte(),
    );
    let mut rows = queries
        .query(ProjectionQueryKind::UnifiedState, &sql, Vec::new())
        .await?;
    total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(14)?, "cleanup collection row")?;
        if rank > UNIFIED_STATE_PER_PROJECT.maximum {
            return Err(UNIFIED_STATE_PER_PROJECT.exceeded());
        }
        if total == UNIFIED_STATE_TOTAL.maximum {
            return Err(UNIFIED_STATE_TOTAL.exceeded());
        }
        let project_index = selection.project_index(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let value = serde_json::json!({
            "attempt_id": row.get::<String>(3)?,
            "cycle_path": row.get::<String>(4)?,
            "cycle_generation": dashboard_u64(row.get::<i64>(5)?, "cleanup cycle generation")?,
            "action_generation": dashboard_u64(row.get::<i64>(6)?, "cleanup action generation")?,
            "publication_id": row.get::<String>(7)?,
            "state": row.get::<String>(8)?,
            "result_digest": row.get::<String>(9)?,
            "recorded_sequence": dashboard_u64(row.get::<i64>(10)?, "cleanup sequence")?,
            "publication_digest": row.get::<String>(11)?,
            "remote_readback_sha": row.get::<String>(12)?,
        });
        charge_json(field_budget, &value)?;
        closure_collection_mut(&mut payloads[project_index], "cleanup")?.push(value);
        total += 1;
    }

    let sql = format!(
        "{} SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   finalization.finalization_id, finalization.project_generation,
                   finalization.git_span_id, finalization.version_path,
                   finalization.changed_paths_json, finalization.closure_evidence_json,
                   decision.decision_id, decision.classification, decision.prior_version,
                   decision.result_version, decision.decision_digest,
                   decision.repository_basis_digest, decision.planning_basis_digest,
                   decision.workflow_basis_digest, decision.checks_basis_digest,
                   decision.constraints_basis_digest, finalization.version_files_digest,
                   finalization.lockfile_digest, finalization.plugin_manifest_digest,
                   finalization.generated_plan_digest, finalization.git_integrity_digest,
                   finalization.finalization_digest, finalization.recorded_sequence
             FROM selected_projects project
             JOIN coordination_project_finalization_receipts finalization
               ON finalization.workspace_id = project.workspace_id
              AND finalization.project_path = project.project_path
              AND finalization.current = 1
             JOIN coordination_version_decisions decision
               ON decision.workspace_id = finalization.workspace_id
              AND decision.decision_id = finalization.decision_id
              AND decision.current = 1
             ORDER BY project.project_ordinal",
        payload_cte(),
    );
    let mut rows = queries
        .query(ProjectionQueryKind::UnifiedState, &sql, Vec::new())
        .await?;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let project_index = selection.project_index(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let changed_paths =
            serde_json::from_str::<JsonValue>(&row.get::<String>(7)?).map_err(|error| {
                corrupt(format!("dashboard finalization paths are invalid: {error}"))
            })?;
        let closure_evidence =
            serde_json::from_str::<JsonValue>(&row.get::<String>(8)?).map_err(|error| {
                corrupt(format!(
                    "dashboard finalization evidence is invalid: {error}"
                ))
            })?;
        let value = serde_json::json!({
            "finalization_id": row.get::<String>(3)?,
            "project_path": row.get::<String>(1)?,
            "project_generation": dashboard_u64(row.get::<i64>(4)?, "finalization generation")?,
            "git_span_id": row.get::<String>(5)?,
            "version_path": row.get::<String>(6)?,
            "changed_paths": changed_paths,
            "closure_evidence": closure_evidence,
            "version_decision": {
                "decision_id": row.get::<String>(9)?,
                "classification": row.get::<String>(10)?,
                "prior_version": row.get::<String>(11)?,
                "result_version": row.get::<String>(12)?,
                "decision_digest": row.get::<String>(13)?,
                "basis": {
                    "repository_digest": row.get::<String>(14)?,
                    "planning_digest": row.get::<String>(15)?,
                    "workflow_digest": row.get::<String>(16)?,
                    "checks_digest": row.get::<String>(17)?,
                    "constraints_digest": row.get::<String>(18)?,
                },
            },
            "version_files_digest": row.get::<String>(19)?,
            "lockfile_digest": row.get::<String>(20)?,
            "plugin_manifest_digest": row.get::<String>(21)?,
            "generated_plan_digest": row.get::<String>(22)?,
            "git_integrity_digest": row.get::<String>(23)?,
            "finalization_digest": row.get::<String>(24)?,
            "recorded_sequence": dashboard_u64(row.get::<i64>(25)?, "finalization sequence")?,
        });
        charge_json(field_budget, &value)?;
        let closure = payloads[project_index]
            .closure
            .as_mut()
            .and_then(JsonValue::as_object_mut)
            .ok_or_else(|| corrupt("dashboard unified closure accumulator is malformed"))?;
        closure.insert("finalization".into(), value);
    }
    Ok(())
}

type EntityLocations = BTreeMap<(ProjectKey, String), (usize, usize, String)>;

struct EntityCandidate {
    project_key: ProjectKey,
    project_index: usize,
    document_id: String,
    order: HierarchyPath,
    entity: DashboardEntity,
}

async fn load_entities(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<EntityLocations, DashboardSnapshotError> {
    let sql = format!(
        "{} SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   entity.canonical_path, parent.canonical_path, entity.kind, entity.title,
                   entity.archived, document.generation, document.document_id
             FROM selected_projects project
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = project.workspace_id
              AND (entity.canonical_path = project.project_path
                   OR entity.canonical_path LIKE project.project_path || '/%')
             LEFT JOIN coordination_entity_projection parent
               ON parent.entity_id = entity.parent_entity_id
             JOIN coordination_document_projection document
               ON document.entity_id = entity.entity_id
             ORDER BY project.project_ordinal, entity.canonical_path
             LIMIT {}",
        payload_cte(),
        ENTITIES_TOTAL.maximum + 1
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Entities, &sql, Vec::new())
        .await?;
    let mut candidates = Vec::new();
    while let Some(row) = rows.next().await? {
        budget.check()?;
        if candidates.len() == ENTITIES_TOTAL.maximum {
            return Err(ENTITIES_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let entity_path = row.get::<String>(3)?;
        let document_id = row.get::<String>(9)?;
        let parent_path = row.get::<Option<String>>(4)?;
        let order = parse_dashboard_path(&entity_path, "entities", "entity path")?;
        if let Some(parent_path) = parent_path.as_deref() {
            parse_dashboard_path(parent_path, "entities", "parent path")?;
        }
        candidates.push(EntityCandidate {
            project_key: ProjectKey {
                workspace: WorkspaceIdentity(workspace_id),
                path: project_path,
            },
            document_id,
            project_index,
            order,
            entity: DashboardEntity {
                path: entity_path,
                parent_path,
                kind: row.get::<String>(5)?,
                title: row.get::<String>(6)?,
                archived: row.get::<i64>(7)? != 0,
                generation: dashboard_u64(row.get::<i64>(8)?, "document generation")?,
                revisions: Vec::new(),
            },
        });
    }
    candidates.sort_by(|left, right| {
        left.project_index
            .cmp(&right.project_index)
            .then_with(|| left.order.cmp(&right.order))
    });
    let mut seen = BTreeSet::new();
    for candidate in &candidates {
        if !seen.insert((candidate.project_key.clone(), candidate.document_id.clone())) {
            return Err(corrupt("dashboard selected a duplicate document identity"));
        }
    }
    let mut locations = BTreeMap::new();
    for candidate in candidates {
        field_budget.charge(&candidate.entity.path)?;
        field_budget.charge_optional(candidate.entity.parent_path.as_deref())?;
        field_budget.charge(&candidate.entity.kind)?;
        field_budget.charge(&candidate.entity.title)?;
        let entity_index = payloads[candidate.project_index].entities.len();
        locations.insert(
            (candidate.project_key, candidate.document_id),
            (
                candidate.project_index,
                entity_index,
                candidate.entity.path.clone(),
            ),
        );
        payloads[candidate.project_index]
            .entities
            .push(candidate.entity);
    }
    Ok(locations)
}

async fn load_revisions(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    entity_locations: &EntityLocations,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , selected_entities AS MATERIALIZED (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   entity.canonical_path AS entity_path, document.document_id
            FROM selected_projects project
            JOIN coordination_entity_projection entity
              ON entity.workspace_id = project.workspace_id
             AND (entity.canonical_path = project.project_path
                  OR entity.canonical_path LIKE project.project_path || '/%')
            JOIN coordination_document_projection document
              ON document.entity_id = entity.entity_id
            ORDER BY project.project_ordinal, entity.canonical_path
            LIMIT {entities_total}
        ), revision_candidates AS (
            SELECT entity.workspace_id, entity.project_path, entity.project_ordinal,
                   entity.document_id, entity.entity_path, revision.revision_id,
                   revision.revision_path,
                   ROW_NUMBER() OVER (
                       PARTITION BY entity.workspace_id, entity.document_id
                       ORDER BY revision.revision_number DESC
                   ) AS collection_row
            FROM selected_entities entity
            JOIN coordination_document_revisions revision
              ON revision.workspace_id = entity.workspace_id
             AND revision.document_id = entity.document_id
        )
        SELECT workspace_id, project_path, project_ordinal, document_id, entity_path,
               revision_id, revision_path, collection_row
        FROM revision_candidates
        WHERE collection_row <= {per_entity_plus_one}
        ORDER BY project_ordinal, entity_path, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        entities_total = ENTITIES_TOTAL.maximum,
        per_entity_plus_one = REVISIONS_PER_ENTITY.maximum + 1,
        total_plus_one = REVISIONS_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Revisions, &sql, Vec::new())
        .await?;
    let mut seen = BTreeSet::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(7)?, "revision collection row")?;
        if rank > REVISIONS_PER_ENTITY.maximum {
            return Err(REVISIONS_PER_ENTITY.exceeded());
        }
        if total == REVISIONS_TOTAL.maximum {
            return Err(REVISIONS_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let document_id = row.get::<String>(3)?;
        let entity_path = row.get::<String>(4)?;
        let location = entity_locations
            .get(&(
                ProjectKey {
                    workspace: WorkspaceIdentity(workspace_id),
                    path: project_path,
                },
                document_id,
            ))
            .ok_or_else(|| corrupt("dashboard revision references an unselected entity"))?;
        if location.0 != project_index || location.2 != entity_path {
            return Err(corrupt("dashboard revision escaped its entity or project"));
        }
        let revision_id = row.get::<String>(5)?;
        if !seen.insert(revision_id) {
            return Err(corrupt("dashboard selected a duplicate revision identity"));
        }
        payloads[project_index].entities[location.1]
            .revisions
            .push(row.get::<String>(6)?);
        total += 1;
    }
    for payload in payloads.iter() {
        for entity in &payload.entities {
            for revision in &entity.revisions {
                field_budget.charge(revision)?;
            }
        }
    }
    Ok(())
}

type AssignmentLocations = BTreeMap<(ProjectKey, String), (usize, usize)>;

struct AssignmentCandidate {
    project_key: ProjectKey,
    project_index: usize,
    action_id: String,
    order: HierarchyPath,
    assignment: DashboardAssignment,
}

async fn load_assignments(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<AssignmentLocations, DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , assignment_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   action.action_id, action.target_path, action.generation, action.role,
                   action.action_kind, action.lifecycle_stage, action.state, action.precedence,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY action.target_path, action.generation DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
             ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
             AND action.invalidated_sequence IS NULL
        )
        SELECT * FROM assignment_candidates
        WHERE collection_row <= {per_project_plus_one}
        ORDER BY project_ordinal, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        per_project_plus_one = ASSIGNMENTS_PER_PROJECT.maximum + 1,
        total_plus_one = ASSIGNMENTS_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Assignments, &sql, Vec::new())
        .await?;
    let mut candidates = Vec::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(11)?, "assignment collection row")?;
        if rank > ASSIGNMENTS_PER_PROJECT.maximum {
            return Err(ASSIGNMENTS_PER_PROJECT.exceeded());
        }
        if total == ASSIGNMENTS_TOTAL.maximum {
            return Err(ASSIGNMENTS_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let action_id = row.get::<String>(3)?;
        let target_path = row.get::<String>(4)?;
        let order = parse_dashboard_path(&target_path, "assignments", "target path")?;
        candidates.push(AssignmentCandidate {
            project_key: ProjectKey {
                workspace: WorkspaceIdentity(workspace_id),
                path: project_path,
            },
            action_id,
            project_index,
            order,
            assignment: DashboardAssignment {
                path: target_path,
                generation: dashboard_u64(row.get::<i64>(5)?, "assignment generation")?,
                role: row.get::<String>(6)?,
                action: row.get::<String>(7)?,
                stage: row.get::<String>(8)?,
                state: row.get::<String>(9)?,
                dependencies: Vec::new(),
                eligible: false,
                review_level: None,
                precedence: u32::try_from(row.get::<i64>(10)?).map_err(|_| {
                    corrupt("dashboard assignment precedence is outside the positive u32 range")
                })?,
            },
        });
        total += 1;
    }
    candidates.sort_by(|left, right| {
        left.project_index
            .cmp(&right.project_index)
            .then_with(|| left.order.cmp(&right.order))
            .then_with(|| right.assignment.generation.cmp(&left.assignment.generation))
    });
    let mut seen = BTreeSet::new();
    for candidate in &candidates {
        if !seen.insert((candidate.project_key.clone(), candidate.action_id.clone())) {
            return Err(corrupt(
                "dashboard selected a duplicate assignment identity",
            ));
        }
    }
    let mut locations = BTreeMap::new();
    for candidate in candidates {
        let assignment_index = payloads[candidate.project_index].assignments.len();
        let key = (candidate.project_key, candidate.action_id);
        locations.insert(key, (candidate.project_index, assignment_index));
        field_budget.charge(&candidate.assignment.path)?;
        field_budget.charge(&candidate.assignment.role)?;
        field_budget.charge(&candidate.assignment.action)?;
        field_budget.charge(&candidate.assignment.stage)?;
        field_budget.charge(&candidate.assignment.state)?;
        payloads[candidate.project_index]
            .assignments
            .push(candidate.assignment);
    }
    Ok(locations)
}

async fn load_dependencies(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    assignment_locations: &AssignmentLocations,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , assignment_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   action.action_id, action.target_path, action.generation,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY action.target_path, action.generation DESC
                   ) AS assignment_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
             AND action.invalidated_sequence IS NULL
        ), selected_assignments AS MATERIALIZED (
            SELECT * FROM assignment_candidates
            WHERE assignment_row <= {assignments_per_project}
            ORDER BY project_ordinal, assignment_row
            LIMIT {assignments_total}
        ), dependency_candidates AS (
            SELECT assignment.workspace_id, assignment.project_path,
                   assignment.project_ordinal, assignment.action_id,
                   dependency.dependency_path, assignment.assignment_row,
                   ROW_NUMBER() OVER (
                       PARTITION BY dependency.action_id ORDER BY dependency.dependency_path
                   ) AS collection_row
            FROM selected_assignments assignment
            JOIN coordination_action_dependencies dependency
              ON dependency.action_id = assignment.action_id
        )
        SELECT workspace_id, project_path, project_ordinal, action_id, dependency_path,
               collection_row
        FROM dependency_candidates
        WHERE collection_row <= {per_assignment_plus_one}
        ORDER BY project_ordinal, assignment_row, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        assignments_per_project = ASSIGNMENTS_PER_PROJECT.maximum,
        assignments_total = ASSIGNMENTS_TOTAL.maximum,
        per_assignment_plus_one = DEPENDENCIES_PER_ASSIGNMENT.maximum + 1,
        total_plus_one = DEPENDENCIES_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(
            ProjectionQueryKind::AssignmentDependencies,
            &sql,
            Vec::new(),
        )
        .await?;
    struct DependencyCandidate {
        key: ProjectKey,
        project_index: usize,
        assignment_index: usize,
        action_id: String,
        order: HierarchyPath,
        path: String,
    }

    let mut candidates = Vec::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(5)?, "dependency collection row")?;
        if rank > DEPENDENCIES_PER_ASSIGNMENT.maximum {
            return Err(DEPENDENCIES_PER_ASSIGNMENT.exceeded());
        }
        if total == DEPENDENCIES_TOTAL.maximum {
            return Err(DEPENDENCIES_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let action_id = row.get::<String>(3)?;
        let dependency_path = row.get::<String>(4)?;
        let key = ProjectKey {
            workspace: WorkspaceIdentity(workspace_id),
            path: project_path,
        };
        let location = assignment_locations
            .get(&(key.clone(), action_id.clone()))
            .ok_or_else(|| corrupt("dashboard dependency references an unselected assignment"))?;
        if location.0 != project_index {
            return Err(corrupt("dashboard dependency escaped its project"));
        }
        let order = parse_dashboard_path(&dependency_path, "dependencies", "dependency path")?;
        candidates.push(DependencyCandidate {
            key,
            project_index,
            assignment_index: location.1,
            action_id,
            order,
            path: dependency_path,
        });
        total += 1;
    }
    candidates.sort_by(|left, right| {
        left.project_index
            .cmp(&right.project_index)
            .then_with(|| left.assignment_index.cmp(&right.assignment_index))
            .then_with(|| left.order.cmp(&right.order))
    });
    let mut seen = BTreeSet::new();
    for candidate in &candidates {
        if !seen.insert((
            candidate.key.clone(),
            candidate.action_id.clone(),
            candidate.path.clone(),
        )) {
            return Err(corrupt(
                "dashboard selected a duplicate dependency identity",
            ));
        }
    }
    for candidate in candidates {
        field_budget.charge(&candidate.path)?;
        payloads[candidate.project_index].assignments[candidate.assignment_index]
            .dependencies
            .push(candidate.path);
    }
    Ok(())
}

async fn load_current_review_receipts(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , review_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   receipt.review_path, receipt.review_generation,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY receipt.review_path, receipt.review_generation
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_review_receipt_projection receipt
              ON receipt.workspace_id = project.workspace_id
             AND receipt.disposition = 'accepted'
             AND receipt.current = 1
             AND (
                    receipt.review_path = project.project_path
                    OR receipt.review_path LIKE project.project_path || '/%'
                 )
            JOIN coordination_action_projection action
              ON action.workspace_id = receipt.workspace_id
             AND action.target_path = receipt.review_path
             AND action.generation = receipt.review_generation
             AND action.action_kind = 'review'
             AND action.state = 'accepted'
             AND action.invalidated_sequence IS NULL
        )
        SELECT * FROM review_candidates
        WHERE collection_row <= {per_project_plus_one}
        ORDER BY project_ordinal, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        per_project_plus_one = ASSIGNMENTS_PER_PROJECT.maximum + 1,
        total_plus_one = ASSIGNMENTS_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::ReviewReceipts, &sql, Vec::new())
        .await?;
    let mut total = 0_usize;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(5)?, "current review receipt row")?;
        if rank > ASSIGNMENTS_PER_PROJECT.maximum {
            return Err(ASSIGNMENTS_PER_PROJECT.exceeded());
        }
        if total == ASSIGNMENTS_TOTAL.maximum {
            return Err(ASSIGNMENTS_TOTAL.exceeded());
        }
        let project_index = selection.project_index(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let path = row.get::<String>(3)?;
        parse_dashboard_path(&path, "current review receipts", "review path")?;
        let generation = dashboard_u64(row.get::<i64>(4)?, "current review generation")?;
        if payloads[project_index]
            .accepted_reviews
            .insert(path, generation)
            .is_some()
        {
            return Err(corrupt(
                "dashboard selected multiple current accepted receipts for one review path",
            ));
        }
        total += 1;
    }
    Ok(())
}

async fn load_findings(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , finding_matches AS (
            SELECT DISTINCT project.workspace_id, project.project_path,
                   project.project_ordinal, finding.finding_id, finding.finding_kind,
                   finding.section_id, finding.severity, finding.summary, finding.detail,
                   finding.disposition, finding.invalidated_sequence,
                   finding.recorded_sequence
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_findings finding
              ON finding.assignment_id = assignment.assignment_id
             AND finding.workspace_id = assignment.workspace_id
             AND finding.finding_kind = 'implementation'
             AND finding.invalidated_sequence IS NULL
            UNION ALL
            SELECT DISTINCT project.workspace_id, project.project_path,
                   project.project_ordinal, finding.finding_id, finding.finding_kind,
                   finding.section_id, finding.severity, finding.summary, finding.detail,
                   finding.disposition, finding.invalidated_sequence,
                   finding.recorded_sequence
            FROM coordination_findings finding
            JOIN coordination_planning_snapshots snapshot
              ON snapshot.snapshot_id = finding.snapshot_id
             AND snapshot.workspace_id = finding.workspace_id
            JOIN coordination_snapshot_revisions selection
              ON selection.snapshot_id = snapshot.snapshot_id
             AND selection.revision_id = finding.revision_id
            JOIN coordination_document_revisions revision
              ON revision.revision_id = selection.revision_id
             AND revision.entity_path = selection.entity_path
             AND revision.workspace_id = finding.workspace_id
            JOIN coordination_entity_projection entity
              ON entity.workspace_id = revision.workspace_id
             AND entity.canonical_path = revision.entity_path
            JOIN selected_projects project
              ON project.workspace_id = finding.workspace_id
             AND (snapshot.scope_path = project.project_path
                  OR snapshot.scope_path LIKE project.project_path || '/%')
             AND (entity.canonical_path = project.project_path
                  OR entity.canonical_path LIKE project.project_path || '/%')
            WHERE finding.finding_kind = 'planning'
              AND finding.invalidated_sequence IS NULL
        ), finding_candidates AS (
            SELECT finding.*,
                   ROW_NUMBER() OVER (
                       PARTITION BY finding.workspace_id, finding.project_path
                       ORDER BY finding.recorded_sequence DESC
                   ) AS collection_row
            FROM finding_matches finding
        )
        SELECT * FROM finding_candidates
        WHERE collection_row <= {per_project_plus_one}
        ORDER BY project_ordinal, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        per_project_plus_one = FINDINGS_PER_PROJECT.maximum + 1,
        total_plus_one = FINDINGS_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Findings, &sql, Vec::new())
        .await?;
    let mut seen = BTreeSet::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(12)?, "finding collection row")?;
        if rank > FINDINGS_PER_PROJECT.maximum {
            return Err(FINDINGS_PER_PROJECT.exceeded());
        }
        if total == FINDINGS_TOTAL.maximum {
            return Err(FINDINGS_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let finding_id = row.get::<String>(3)?;
        if !seen.insert((
            ProjectKey {
                workspace: WorkspaceIdentity(workspace_id),
                path: project_path,
            },
            finding_id.clone(),
        )) {
            return Err(corrupt("dashboard selected a duplicate finding identity"));
        }
        payloads[project_index].findings.push(DashboardFinding {
            finding_id,
            kind: row.get::<String>(4)?,
            section_id: row.get::<Option<String>>(5)?,
            severity: row.get::<String>(6)?,
            summary: row.get::<String>(7)?,
            detail: row.get::<String>(8)?,
            disposition: row.get::<String>(9)?,
            stale: row.get::<Option<i64>>(10)?.is_some(),
        });
        total += 1;
    }
    for payload in payloads.iter() {
        for finding in &payload.findings {
            field_budget.charge(&finding.finding_id)?;
            field_budget.charge(&finding.kind)?;
            field_budget.charge_optional(finding.section_id.as_deref())?;
            field_budget.charge(&finding.severity)?;
            field_budget.charge(&finding.summary)?;
            field_budget.charge(&finding.detail)?;
            field_budget.charge(&finding.disposition)?;
        }
    }
    Ok(())
}

fn issue_model_error(field: &str, error: impl std::fmt::Display) -> DashboardSnapshotError {
    corrupt(format!("dashboard issue {field} is invalid: {error}"))
}

fn parse_issue_priority(value: &str) -> Result<IssuePriority, DashboardSnapshotError> {
    serde_json::from_value(JsonValue::String(value.to_owned()))
        .map_err(|error| issue_model_error("priority", error))
}

fn parse_issue_state(value: &str) -> Result<IssueState, DashboardSnapshotError> {
    serde_json::from_value(JsonValue::String(value.to_owned()))
        .map_err(|error| issue_model_error("state", error))
}

fn entity_kind_text(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "project",
        EntityKind::Initiative => "initiative",
        EntityKind::Sequence => "sequence",
        EntityKind::Cycle => "cycle",
        EntityKind::Task => "task",
    }
}

async fn load_issues(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let validation_sql = format!(
        r#"{}
        SELECT issue.issue_id, issue.canonical_path, issue.title, issue.body,
               issue.priority, issue.state, issue.labels_json, issue.attributes_json,
               issue.references_json, issue.revision, issue.comment_count,
               CASE
                   WHEN entity.canonical_path <> issue.canonical_path
                     OR entity.kind <> issue.entity_kind
                     OR issue.state NOT IN ('blocked', 'in_progress', 'open', 'resolved', 'closed')
                     OR issue.priority NOT IN ('critical', 'high', 'normal', 'low')
                     OR issue.revision < 1
                     OR issue.comment_count < 0
                     OR issue.updated_sequence < issue.created_sequence
                     OR issue.issue_id NOT GLOB '????????-????-7???-[89ab]???-????????????'
                     OR replace(issue.issue_id, '-', '') GLOB '*[^0-9a-f]*'
                   THEN 1 ELSE 0
               END AS inconsistent_current_row
          FROM selected_projects project
          JOIN coordination_entity_projection entity
            ON entity.workspace_id = project.workspace_id
           AND (entity.canonical_path = project.project_path
                OR entity.canonical_path LIKE project.project_path || '/%')
          JOIN coordination_issue_current issue
            ON issue.workspace_id = entity.workspace_id
           AND issue.entity_id = entity.entity_id
         ORDER BY project.project_ordinal, issue.issue_id COLLATE BINARY"#,
        payload_cte(),
    );
    let mut validation_rows = queries
        .query(
            ProjectionQueryKind::IssueValidation,
            &validation_sql,
            Vec::new(),
        )
        .await?;
    while let Some(row) = validation_rows.next().await? {
        budget.check()?;
        IssueCurrent::from_storage(IssueCurrentStorage {
            issue_id: IssueId::parse(row.get::<String>(0)?)
                .map_err(|error| issue_model_error("identity", error))?,
            path: parse_dashboard_path(&row.get::<String>(1)?, "issues", "attachment path")?,
            title: row.get::<String>(2)?,
            body: row.get::<String>(3)?,
            priority: parse_issue_priority(&row.get::<String>(4)?)?,
            state: parse_issue_state(&row.get::<String>(5)?)?,
            labels_json: row.get::<String>(6)?,
            attributes_json: row.get::<String>(7)?,
            references_json: row.get::<String>(8)?,
            revision: IssueRevision::new(dashboard_u64(row.get::<i64>(9)?, "issue revision")?)
                .map_err(|error| issue_model_error("revision", error))?,
            comment_count: IssueCommentCount::new(dashboard_u64(
                row.get::<i64>(10)?,
                "issue comment count",
            )?)
            .map_err(|error| issue_model_error("comment count", error))?,
        })
        .map_err(|error| issue_model_error("current projection", error))?;
        if row.get::<i64>(11)? != 0 {
            return Err(corrupt(
                "dashboard issue projection contains an inconsistent current row",
            ));
        }
    }
    let attachment_validation_sql = format!(
        r#"{}
        SELECT 1
          FROM selected_projects project
          JOIN coordination_issue_current issue
            ON issue.workspace_id = project.workspace_id
           AND (issue.canonical_path = project.project_path
                OR issue.canonical_path LIKE project.project_path || '/%')
          LEFT JOIN coordination_entity_projection entity
            ON entity.workspace_id = issue.workspace_id
           AND entity.entity_id = issue.entity_id
         WHERE entity.entity_id IS NULL
            OR entity.canonical_path <> issue.canonical_path
            OR entity.kind <> issue.entity_kind
         LIMIT 1"#,
        payload_cte(),
    );
    let mut invalid_attachments = queries
        .query(
            ProjectionQueryKind::IssueValidation,
            &attachment_validation_sql,
            Vec::new(),
        )
        .await?;
    if invalid_attachments.next().await?.is_some() {
        return Err(corrupt(
            "dashboard issue projection references a missing or mismatched hierarchy entity",
        ));
    }

    let totals_sql = format!(
        r#"{}
        SELECT project.workspace_id, project.project_path, project.project_ordinal,
               COUNT(issue.issue_id) AS issue_total
          FROM selected_projects project
          LEFT JOIN coordination_issue_current issue
            ON issue.workspace_id = project.workspace_id
           AND (issue.canonical_path = project.project_path
                OR issue.canonical_path LIKE project.project_path || '/%')
         GROUP BY project.workspace_id, project.project_path, project.project_ordinal
         ORDER BY project.project_ordinal"#,
        payload_cte(),
    );
    let mut total_rows = queries
        .query(ProjectionQueryKind::IssueTotals, &totals_sql, Vec::new())
        .await?;
    let mut seen_totals = BTreeSet::new();
    while let Some(row) = total_rows.next().await? {
        budget.check()?;
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let key = ProjectKey {
            workspace: WorkspaceIdentity(workspace_id),
            path: project_path,
        };
        if !seen_totals.insert(key) {
            return Err(corrupt("dashboard selected duplicate issue total identity"));
        }
        payloads[project_index].issue_total = dashboard_u64(row.get::<i64>(3)?, "issue total")?;
    }
    if seen_totals.len() != selection.projects.len() {
        return Err(corrupt(
            "dashboard issue totals do not cover every selected project",
        ));
    }

    let issues_sql = format!(
        r#"{}
        , issue_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   issue.issue_id, issue.canonical_path, issue.entity_kind, issue.entity_id,
                   entity.canonical_path AS entity_path, entity.kind AS projected_entity_kind,
                   issue.title, issue.priority, issue.state, issue.revision,
                   issue.comment_count, issue.updated_sequence, issue.body,
                   issue.labels_json, issue.attributes_json, issue.references_json,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY
                           CASE issue.state
                               WHEN 'blocked' THEN 0 WHEN 'in_progress' THEN 1
                               WHEN 'open' THEN 2 WHEN 'resolved' THEN 3
                               WHEN 'closed' THEN 4 ELSE -1
                           END,
                           CASE issue.priority
                               WHEN 'critical' THEN 0 WHEN 'high' THEN 1
                               WHEN 'normal' THEN 2 WHEN 'low' THEN 3 ELSE -1
                           END,
                           issue.updated_sequence DESC,
                           issue.issue_id COLLATE BINARY
                   ) AS collection_row
              FROM selected_projects project
              JOIN coordination_issue_current issue
                ON issue.workspace_id = project.workspace_id
               AND (issue.canonical_path = project.project_path
                    OR issue.canonical_path LIKE project.project_path || '/%')
              LEFT JOIN coordination_entity_projection entity
                ON entity.workspace_id = issue.workspace_id
               AND entity.entity_id = issue.entity_id
        )
        SELECT workspace_id, project_path, project_ordinal, issue_id, canonical_path,
               entity_kind, entity_id, entity_path, projected_entity_kind, title,
               priority, state, revision, comment_count, updated_sequence, collection_row,
               body, labels_json, attributes_json, references_json
          FROM issue_candidates
         WHERE collection_row <= {per_project}
         ORDER BY
               CASE state
                   WHEN 'blocked' THEN 0 WHEN 'in_progress' THEN 1
                   WHEN 'open' THEN 2 WHEN 'resolved' THEN 3
                   WHEN 'closed' THEN 4 ELSE -1
               END,
               CASE priority
                   WHEN 'critical' THEN 0 WHEN 'high' THEN 1
                   WHEN 'normal' THEN 2 WHEN 'low' THEN 3 ELSE -1
               END,
               updated_sequence DESC,
               issue_id COLLATE BINARY
         LIMIT {global}
        "#,
        payload_cte(),
        per_project = ISSUES_PER_PROJECT.maximum,
        global = ISSUES_TOTAL.maximum,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Issues, &issues_sql, Vec::new())
        .await?;
    let mut seen = BTreeSet::new();
    let mut previous_rank = vec![0_usize; selection.projects.len()];
    let mut retained = 0_usize;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        if retained == ISSUES_TOTAL.maximum {
            return Err(ISSUES_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let rank = positive_ordinal(row.get::<i64>(15)?, "issue collection row")?;
        if rank > ISSUES_PER_PROJECT.maximum || rank <= previous_rank[project_index] {
            return Err(corrupt(
                "dashboard issue collection rank is out of range or unstable",
            ));
        }
        previous_rank[project_index] = rank;

        let issue_id = row.get::<String>(3)?;
        IssueId::parse(issue_id.clone()).map_err(|error| issue_model_error("identity", error))?;
        if !seen.insert(issue_id.clone()) {
            return Err(corrupt("dashboard selected a duplicate issue identity"));
        }
        let attachment = row.get::<String>(4)?;
        let attachment_path = parse_dashboard_path(&attachment, "issues", "attachment path")?;
        let project = lifecycle::project_of(&attachment_path);
        if project.to_string() != project_path
            || entity_kind_text(attachment_path.kind()) != row.get::<String>(5)?
            || row.get::<String>(7)? != attachment
            || row.get::<String>(8)? != entity_kind_text(attachment_path.kind())
        {
            return Err(corrupt(
                "dashboard issue attachment escaped or disagrees with its hierarchy entity",
            ));
        }
        let _entity_id = row.get::<String>(6)?;
        let title = row.get::<String>(9)?;
        let normalized = IssueTitle::normalize(title.clone())
            .map_err(|error| issue_model_error("title", error))?;
        if normalized.as_str() != title {
            return Err(corrupt("dashboard issue title is not normalized"));
        }
        let priority = parse_issue_priority(&row.get::<String>(10)?)?;
        let state = parse_issue_state(&row.get::<String>(11)?)?;
        let revision = IssueRevision::new(dashboard_u64(row.get::<i64>(12)?, "issue revision")?)
            .map_err(|error| issue_model_error("revision", error))?;
        let comment_count =
            IssueCommentCount::new(dashboard_u64(row.get::<i64>(13)?, "issue comment count")?)
                .map_err(|error| issue_model_error("comment count", error))?;
        let updated_sequence = IssueSequence::new(dashboard_u64(
            row.get::<i64>(14)?,
            "issue updated sequence",
        )?)
        .map_err(|error| issue_model_error("updated sequence", error))?;
        let current = IssueCurrent::from_storage(IssueCurrentStorage {
            issue_id: IssueId::parse(issue_id.clone())
                .map_err(|error| issue_model_error("identity", error))?,
            path: attachment_path,
            title,
            body: row.get::<String>(16)?,
            priority,
            state,
            labels_json: row.get::<String>(17)?,
            attributes_json: row.get::<String>(18)?,
            references_json: row.get::<String>(19)?,
            revision,
            comment_count,
        })
        .map_err(|error| issue_model_error("current projection", error))?;
        let issue = DashboardIssue::from_current(&current, updated_sequence);
        field_budget.charge(&issue.issue_id)?;
        field_budget.charge(&issue.title)?;
        field_budget.charge(&issue.state)?;
        field_budget.charge(&issue.priority)?;
        field_budget.charge(&issue.attachment)?;
        payloads[project_index].issues.push(issue);
        retained += 1;
    }
    for (index, payload) in payloads.iter().enumerate() {
        if u64::try_from(payload.issues.len()).expect("issue limit fits u64") > payload.issue_total
            || payload.issues.len() > ISSUES_PER_PROJECT.maximum
            || previous_rank[index] > ISSUES_PER_PROJECT.maximum
        {
            return Err(corrupt(
                "dashboard issue totals and retained collection disagree",
            ));
        }
    }
    Ok(())
}

async fn load_verification(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , verification_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   verification.run_id, verification.bundle_json,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY verification.recorded_sequence DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_verification_runs verification
              ON verification.assignment_id = assignment.assignment_id
             AND verification.workspace_id = assignment.workspace_id
        )
        SELECT * FROM verification_candidates
        WHERE collection_row <= {per_project_plus_one}
        ORDER BY project_ordinal, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        per_project_plus_one = VERIFICATION_PER_PROJECT.maximum + 1,
        total_plus_one = VERIFICATION_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Verification, &sql, Vec::new())
        .await?;
    let mut seen = BTreeSet::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(5)?, "verification collection row")?;
        if rank > VERIFICATION_PER_PROJECT.maximum {
            return Err(VERIFICATION_PER_PROJECT.exceeded());
        }
        if total == VERIFICATION_TOTAL.maximum {
            return Err(VERIFICATION_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let run_id = row.get::<String>(3)?;
        if !seen.insert((
            ProjectKey {
                workspace: WorkspaceIdentity(workspace_id),
                path: project_path,
            },
            run_id,
        )) {
            return Err(corrupt(
                "dashboard selected a duplicate verification identity",
            ));
        }
        let bundle_json = row.get::<String>(4)?;
        payloads[project_index]
            .verification
            .push(serde_json::from_str(&bundle_json).map_err(|error| {
                corrupt(format!(
                    "dashboard verification bundle evidence is not valid JSON: {error}"
                ))
            })?);
        total += 1;
    }
    for payload in payloads.iter() {
        for verification in &payload.verification {
            let encoded = serde_json::to_string(verification).map_err(|error| {
                corrupt(format!(
                    "dashboard verification bundle evidence cannot be encoded: {error}"
                ))
            })?;
            field_budget.charge(&encoded)?;
        }
    }
    Ok(())
}

#[derive(Clone)]
enum GitRecord {
    Basis(DashboardGitBasis),
    Span(DashboardGitSpan),
}

fn git_query(kind: usize) -> String {
    format!(
        r#"{}
        , git_basis_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   basis.git_basis_id AS identity, basis.head_reference AS first_field,
                   basis.base_commit AS second_field, basis.base_tree AS third_field,
                   basis.status_digest AS fourth_field,
                   worktree.canonical_root AS fifth_field,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY basis.rowid DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_git_bases basis
              ON basis.assignment_id = assignment.assignment_id
             AND basis.workspace_id = assignment.workspace_id
            LEFT JOIN coordination_git_worktrees worktree
              ON worktree.worktree_id = basis.worktree_id
             AND worktree.workspace_id = basis.workspace_id
        ), git_span_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   span.git_span_id AS identity, span.target_path AS first_field,
                   span.head_commit AS second_field, NULL AS third_field,
                   NULL AS fourth_field, NULL AS fifth_field,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY span.rowid DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
            JOIN coordination_assignments assignment
              ON assignment.assignment_id = action.assignment_id
             AND assignment.workspace_id = action.workspace_id
            JOIN coordination_git_spans span
              ON span.assignment_id = assignment.assignment_id
             AND span.workspace_id = assignment.workspace_id
        ), git_records AS (
            SELECT workspace_id, project_path, project_ordinal, 0 AS kind_order,
                   identity, first_field, second_field, third_field, fourth_field,
                   fifth_field, collection_row
            FROM git_basis_candidates
            WHERE collection_row <= {bases_per_project_plus_one}
            UNION ALL
            SELECT workspace_id, project_path, project_ordinal, 1 AS kind_order,
                   identity, first_field, second_field, third_field, fourth_field,
                   fifth_field, collection_row
            FROM git_span_candidates
            WHERE collection_row <= {spans_per_project_plus_one}
        ), selected_git_records AS MATERIALIZED (
            SELECT * FROM git_records
            ORDER BY project_ordinal, kind_order, collection_row
            LIMIT {git_total_plus_one}
        )
        SELECT workspace_id, project_path, project_ordinal, identity,
               first_field, second_field, third_field, fourth_field, fifth_field,
               collection_row
        FROM selected_git_records
        WHERE kind_order = {kind}
        ORDER BY project_ordinal, collection_row"#,
        payload_cte(),
        bases_per_project_plus_one = GIT_BASES_PER_PROJECT.maximum + 1,
        spans_per_project_plus_one = GIT_SPANS_PER_PROJECT.maximum + 1,
        git_total_plus_one = GIT_TOTAL.maximum + 1,
    )
}

async fn load_git(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let mut records = (0..selection.projects.len())
        .map(|_| (Vec::new(), Vec::new()))
        .collect::<Vec<(Vec<GitRecord>, Vec<GitRecord>)>>();
    let mut seen = BTreeSet::new();
    for (kind, query_kind) in [
        (0, ProjectionQueryKind::GitBases),
        (1, ProjectionQueryKind::GitSpans),
    ] {
        let sql = git_query(kind);
        let mut rows = queries.query(query_kind, &sql, Vec::new()).await?;
        while let Some(row) = rows.next().await? {
            budget.check()?;
            let workspace_id = row.get::<String>(0)?;
            let project_path = row.get::<String>(1)?;
            let project_index = selection.project_index(
                workspace_id.clone(),
                project_path.clone(),
                row.get::<i64>(2)?,
            )?;
            let identity = row.get::<String>(3)?;
            let rank = positive_ordinal(row.get::<i64>(9)?, "Git collection row")?;
            let limit = if kind == 0 {
                GIT_BASES_PER_PROJECT
            } else {
                GIT_SPANS_PER_PROJECT
            };
            if rank > limit.maximum {
                return Err(limit.exceeded());
            }
            if !seen.insert((
                ProjectKey {
                    workspace: WorkspaceIdentity(workspace_id),
                    path: project_path,
                },
                kind,
                identity.clone(),
            )) {
                return Err(corrupt("dashboard selected a duplicate Git identity"));
            }
            let record = if kind == 0 {
                GitRecord::Basis(DashboardGitBasis {
                    branch: row.get::<String>(4)?,
                    base_commit: row.get::<String>(5)?,
                    base_tree: row.get::<String>(6)?,
                    status_digest: row.get::<String>(7)?,
                    worktree_root: row.get::<Option<String>>(8)?.ok_or_else(|| {
                        corrupt("dashboard Git basis references a missing worktree")
                    })?,
                })
            } else {
                GitRecord::Span(DashboardGitSpan {
                    target_path: row.get::<String>(4)?,
                    head_commit: row.get::<String>(5)?,
                })
            };
            if kind == 0 {
                records[project_index].0.push(record);
            } else {
                records[project_index].1.push(record);
            }
        }
    }
    let total = records
        .iter()
        .map(|(bases, spans)| bases.len() + spans.len())
        .sum::<usize>();
    if total > GIT_TOTAL.maximum {
        return Err(GIT_TOTAL.exceeded());
    }
    for (project_index, (bases, spans)) in records.into_iter().enumerate() {
        for record in bases.into_iter().chain(spans) {
            match record {
                GitRecord::Basis(basis) => {
                    let encoded = serde_json::to_string(&basis).map_err(|error| {
                        corrupt(format!(
                            "dashboard Git basis evidence cannot be encoded: {error}"
                        ))
                    })?;
                    field_budget.charge(&encoded)?;
                    payloads[project_index].git.bases.push(basis);
                }
                GitRecord::Span(span) => {
                    let encoded = serde_json::to_string(&span).map_err(|error| {
                        corrupt(format!(
                            "dashboard Git span evidence cannot be encoded: {error}"
                        ))
                    })?;
                    field_budget.charge(&encoded)?;
                    payloads[project_index].git.spans.push(span);
                }
            }
        }
    }
    Ok(())
}

async fn load_generation(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , generation_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   generation.operation_id, generation.state, generation.snapshot_digest,
                   generation.resulting_commit, generation.project_folder,
                   generation.failure,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY generation.rowid DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_git_operations generation
              ON generation.workspace_id = project.workspace_id
             AND generation.project_path = project.project_path
             AND generation.operation_kind = 'generated_plans'
        )
        SELECT * FROM generation_candidates
        WHERE collection_row <= {per_project_plus_one}
        ORDER BY project_ordinal, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        per_project_plus_one = GENERATION_PER_PROJECT.maximum + 1,
        total_plus_one = GENERATION_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::Generation, &sql, Vec::new())
        .await?;
    let mut seen = BTreeSet::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(9)?, "generation collection row")?;
        if rank > GENERATION_PER_PROJECT.maximum {
            return Err(GENERATION_PER_PROJECT.exceeded());
        }
        if total == GENERATION_TOTAL.maximum {
            return Err(GENERATION_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let operation_id = row.get::<String>(3)?;
        if !seen.insert((
            ProjectKey {
                workspace: WorkspaceIdentity(workspace_id),
                path: project_path,
            },
            operation_id,
        )) {
            return Err(corrupt(
                "dashboard selected a duplicate generation identity",
            ));
        }
        payloads[project_index]
            .generation
            .push(DashboardGeneration {
                state: row.get::<String>(4)?,
                snapshot_digest: row.get::<String>(5)?,
                resulting_commit: row.get::<Option<String>>(6)?,
                project_folder: row.get::<Option<String>>(7)?,
                failure: row.get::<Option<String>>(8)?,
            });
        total += 1;
    }
    for payload in payloads.iter() {
        for generation in &payload.generation {
            field_budget.charge(&generation.state)?;
            field_budget.charge(&generation.snapshot_digest)?;
            field_budget.charge_optional(generation.resulting_commit.as_deref())?;
            field_budget.charge_optional(generation.project_folder.as_deref())?;
            field_budget.charge_optional(generation.failure.as_deref())?;
        }
    }
    Ok(())
}

async fn load_lifecycle_stages(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , stage_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   action.lifecycle_stage,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY action.last_sequence DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
        )
        SELECT workspace_id, project_path, project_ordinal, lifecycle_stage
        FROM stage_candidates
        WHERE collection_row = 1
        ORDER BY project_ordinal"#,
        payload_cte(),
    );
    let mut rows = queries
        .query(ProjectionQueryKind::LifecycleStage, &sql, Vec::new())
        .await?;
    let mut seen = BTreeSet::new();
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let key = ProjectKey {
            workspace: WorkspaceIdentity(workspace_id),
            path: project_path,
        };
        if !seen.insert(key) {
            return Err(corrupt(
                "dashboard selected duplicate lifecycle stage identity",
            ));
        }
        payloads[project_index].lifecycle_stage = Some(row.get::<String>(3)?);
    }
    for payload in payloads.iter() {
        field_budget.charge_optional(payload.lifecycle_stage.as_deref())?;
    }
    Ok(())
}

fn action_stage_is_current(project_stage: &str, action_stage: &str) -> bool {
    if project_stage == action_stage {
        return true;
    }
    active_workflow()
        .is_ok_and(|workflow| action_stage_is_current_in(workflow, project_stage, action_stage))
}

pub(in crate::coordination) fn action_stage_is_current_in(
    workflow: &WorkflowDefinition,
    project_stage: &str,
    action_stage: &str,
) -> bool {
    let Some(project) = workflow.stage_named(project_stage) else {
        return false;
    };
    let Some(action) = workflow.stage_named(action_stage) else {
        return false;
    };
    workflow.action_is_current(project.stage(), action.stage())
}

fn current_review_level(path: &str) -> Result<&'static str, DashboardSnapshotError> {
    match parse_dashboard_path(path, "current reviews", "target path")?.kind() {
        EntityKind::Task => Ok("task"),
        EntityKind::Cycle => Ok("cycle"),
        EntityKind::Initiative => Ok("initiative"),
        EntityKind::Project => Ok("project"),
        EntityKind::Sequence => Err(corrupt(
            "dashboard current review action targets a sequence",
        )),
    }
}

fn derive_central_loop_facts(
    payloads: &mut [ProjectPayload],
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    for payload in payloads {
        let Some(project_stage) = payload.lifecycle_stage.as_deref() else {
            continue;
        };
        let mut derived = Vec::with_capacity(payload.assignments.len());
        for assignment in &payload.assignments {
            let stage_is_current = action_stage_is_current(project_stage, &assignment.stage);
            let review_level = if assignment.action == "review" && stage_is_current {
                let level = current_review_level(&assignment.path)?.to_owned();
                field_budget.charge(&level)?;
                Some(level)
            } else {
                None
            };

            let selectable_state = assignment.state == "pending" || assignment.state == "returned";
            let precedence_satisfied = matches!(assignment.action.as_str(), "implement" | "review")
                || payload.assignments.iter().all(|candidate| {
                    candidate.precedence >= assignment.precedence || candidate.state == "accepted"
                });
            let dependency_receipts_current = if matches!(
                assignment.action.as_str(),
                "implement" | "review" | "generate" | "publish"
            ) {
                assignment.dependencies.iter().all(|dependency| {
                    payload
                        .accepted_reviews
                        .get(dependency.as_str())
                        .is_some_and(|generation| {
                            payload.assignments.iter().any(|candidate| {
                                candidate.path == *dependency
                                    && candidate.action == "review"
                                    && candidate.state == "accepted"
                                    && candidate.generation == *generation
                            })
                        })
                })
            } else {
                true
            };
            derived.push((
                stage_is_current
                    && selectable_state
                    && precedence_satisfied
                    && dependency_receipts_current,
                review_level,
            ));
        }
        for (assignment, (eligible, review_level)) in payload.assignments.iter_mut().zip(derived) {
            assignment.eligible = eligible;
            assignment.review_level = review_level;
        }
    }
    Ok(())
}

struct CycleDeclarationCandidate {
    project_index: usize,
    order: HierarchyPath,
    declaration: DashboardCycleDeclaration,
}

async fn load_cycle_declarations(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , declaration_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   candidate.sequence_path, candidate.generation,
                   declaration.cycle_path, declaration.status,
                   declaration.materialized_cycle_generation,
                   reviewed.value AS reviewed_declaration_json,
                   json_array_length(candidate.candidate_json, '$.declarations')
                       AS reviewed_declaration_count,
                   (
                       SELECT COUNT(*)
                         FROM coordination_sequence_declaration_projection projected
                        WHERE projected.workspace_id = candidate.workspace_id
                          AND projected.sequence_path = candidate.sequence_path
                          AND projected.sequence_generation = candidate.generation
                          AND projected.sequence_digest = candidate.sequence_digest
                   ) AS projected_declaration_count,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY candidate.sequence_path,
                                json_extract(reviewed.value, '$.path')
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_sequence_candidate_projection candidate
              ON candidate.workspace_id = project.workspace_id
             AND candidate.review_status = 'accepted'
             AND candidate.sequence_path LIKE project.project_path || '/%'
            JOIN json_each(candidate.candidate_json, '$.declarations') reviewed
            LEFT JOIN coordination_sequence_declaration_projection declaration
              ON declaration.workspace_id = candidate.workspace_id
             AND declaration.sequence_path = candidate.sequence_path
             AND declaration.sequence_generation = candidate.generation
             AND declaration.sequence_digest = candidate.sequence_digest
             AND declaration.cycle_path = json_extract(reviewed.value, '$.path')
             AND json(declaration.declaration_json) = json(reviewed.value)
        )
        SELECT * FROM declaration_candidates
        WHERE collection_row <= {per_project_plus_one}
        ORDER BY project_ordinal, collection_row
        LIMIT {total_plus_one}"#,
        payload_cte(),
        per_project_plus_one = CYCLE_DECLARATIONS_PER_PROJECT.maximum + 1,
        total_plus_one = CYCLE_DECLARATIONS_TOTAL.maximum + 1,
    );
    let mut rows = queries
        .query(ProjectionQueryKind::CycleDeclarations, &sql, Vec::new())
        .await?;
    let mut candidates = Vec::new();
    let mut total = 0_usize;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(11)?, "cycle declaration collection row")?;
        if rank > CYCLE_DECLARATIONS_PER_PROJECT.maximum {
            return Err(CYCLE_DECLARATIONS_PER_PROJECT.exceeded());
        }
        if total == CYCLE_DECLARATIONS_TOTAL.maximum {
            return Err(CYCLE_DECLARATIONS_TOTAL.exceeded());
        }
        let project_index = selection.project_index(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let reviewed_count = positive_ordinal(row.get::<i64>(9)?, "reviewed declaration count")?;
        let projected_count = positive_ordinal(row.get::<i64>(10)?, "projected declaration count")?;
        if reviewed_count != projected_count {
            return Err(corrupt(
                "dashboard accepted sequence and current declaration projection disagree",
            ));
        }
        let sequence_path = row.get::<String>(3)?;
        let sequence = parse_dashboard_path(
            &sequence_path,
            "reviewed cycle declarations",
            "sequence path",
        )?;
        if sequence.kind() != EntityKind::Sequence {
            return Err(corrupt(
                "dashboard reviewed declaration candidate is not a sequence",
            ));
        }
        let cycle_path = row.get::<Option<String>>(5)?.ok_or_else(|| {
            corrupt("dashboard accepted sequence candidate has no exact declaration projection")
        })?;
        let reviewed_declaration = serde_json::from_str::<StoredSequenceDeclaration>(
            &row.get::<String>(8)?,
        )
        .map_err(|error| {
            corrupt(format!(
                "dashboard reviewed cycle declaration is invalid: {error}"
            ))
        })?;
        if reviewed_declaration.path != cycle_path {
            return Err(corrupt(
                "dashboard reviewed cycle declaration identity disagrees with its projection",
            ));
        }
        let order = parse_dashboard_path(&cycle_path, "reviewed cycle declarations", "cycle path")?;
        if order.kind() != EntityKind::Cycle || order.parent().as_ref() != Some(&sequence) {
            return Err(corrupt(
                "dashboard reviewed cycle declaration has the wrong sequence parent",
            ));
        }
        let status = row.get::<Option<String>>(6)?.ok_or_else(|| {
            corrupt("dashboard accepted sequence declaration has no current status")
        })?;
        let cycle_generation = row
            .get::<Option<i64>>(7)?
            .map(|value| dashboard_u64(value, "materialized cycle generation"))
            .transpose()?;
        let materialized = match (status.as_str(), cycle_generation) {
            ("declared", None) => false,
            ("materialized", Some(_)) => true,
            _ => {
                return Err(corrupt(
                    "dashboard reviewed cycle declaration status is inconsistent",
                ));
            }
        };
        candidates.push(CycleDeclarationCandidate {
            project_index,
            order,
            declaration: DashboardCycleDeclaration {
                path: cycle_path,
                sequence_path,
                sequence_generation: dashboard_u64(
                    row.get::<i64>(4)?,
                    "reviewed sequence generation",
                )?,
                specification_sections: reviewed_declaration.specification_sections,
                materialized,
                cycle_generation,
            },
        });
        total += 1;
    }
    candidates.sort_by(|left, right| {
        left.project_index
            .cmp(&right.project_index)
            .then_with(|| left.order.cmp(&right.order))
    });
    let mut seen = BTreeSet::new();
    for candidate in candidates {
        if !seen.insert((candidate.project_index, candidate.order.clone())) {
            return Err(corrupt(
                "dashboard selected a duplicate reviewed cycle declaration",
            ));
        }
        field_budget.charge(&candidate.declaration.path)?;
        field_budget.charge(&candidate.declaration.sequence_path)?;
        for target in &candidate.declaration.specification_sections {
            field_budget.charge(&target.revision_path)?;
            field_budget.charge(&target.section_id)?;
        }
        payloads[candidate.project_index]
            .cycle_declarations
            .push(candidate.declaration);
    }
    Ok(())
}

fn dashboard_reconciliation(view: CurrentReconciliationView) -> DashboardReconciliation {
    DashboardReconciliation {
        selected_path: view.selected_path,
        selected_generation: view.selected_generation,
        opened_reconciliation: view
            .opened_reconciliation
            .into_iter()
            .map(|row| DashboardOpenedReconciliation {
                path: row.path,
                document_generation: row.document_generation,
                state: match row.state {
                    ReconciliationState::OpenReconciliation => "open_reconciliation".to_owned(),
                },
            })
            .collect(),
        affected_pending_actions: view
            .affected_pending_actions
            .into_iter()
            .map(|row| DashboardReconciliationAction {
                path: row.path,
                action_generation: row.action_generation,
                action_id: row.action_id,
                state: match row.state {
                    ReseededActionState::Pending => "pending".to_owned(),
                },
                waits_for: row.waits_for,
            })
            .collect(),
        retained_sibling_receipt_count: view.retained_sibling_receipt_count,
    }
}

async fn load_reconciliation_states(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
    field_budget: &mut FieldByteBudget,
) -> Result<(), DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , reconciliation_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   currentness.reopen_receipt_id, receipt.result_json,
                   receipt.result_digest, currentness.selected_path,
                   currentness.to_generation, receipt.retained_sibling_receipt_count,
                   currentness.last_event_sequence,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY currentness.last_event_sequence DESC
                   ) AS collection_row
              FROM selected_projects project
              LEFT JOIN coordination_direct_reopen_currentness_projection currentness
                ON currentness.workspace_id = project.workspace_id
               AND currentness.project_path = project.project_path
               AND currentness.selected_document_currentness = 'current'
              LEFT JOIN coordination_direct_reopen_receipt_projection receipt
                ON receipt.workspace_id = currentness.workspace_id
               AND receipt.receipt_id = currentness.reopen_receipt_id
        )
        SELECT * FROM reconciliation_candidates
        ORDER BY project_ordinal, collection_row"#,
        payload_cte()
    );
    let mut rows = queries
        .query(
            ProjectionQueryKind::ReconciliationReceipts,
            &sql,
            Vec::new(),
        )
        .await?;
    struct ReconciliationCandidate {
        project_index: usize,
        result: CoordinatorReopenResult,
        sequence: u64,
        projected_actions: usize,
        current_actions: Vec<crate::coordination::role::direct_reopen_contract::ReseededActionView>,
    }

    let mut candidates = Vec::new();
    let mut candidate_indices = BTreeMap::new();
    let mut covered_projects = BTreeSet::new();
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let workspace_id = row.get::<String>(0)?;
        let project_path = row.get::<String>(1)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            project_path.clone(),
            row.get::<i64>(2)?,
        )?;
        let rank = positive_ordinal(row.get::<i64>(10)?, "reconciliation collection row")?;
        if rank != 1 || !covered_projects.insert(project_index) {
            return Err(corrupt(
                "dashboard selected multiple current direct reconciliations for one project",
            ));
        }
        let Some(receipt_id) = row.get::<Option<String>>(3)? else {
            if row.get::<Option<String>>(4)?.is_some()
                || row.get::<Option<String>>(5)?.is_some()
                || row.get::<Option<String>>(6)?.is_some()
                || row.get::<Option<i64>>(7)?.is_some()
                || row.get::<Option<i64>>(8)?.is_some()
                || row.get::<Option<i64>>(9)?.is_some()
            {
                return Err(corrupt(
                    "dashboard empty reconciliation row contains projected receipt facts",
                ));
            }
            continue;
        };
        let result_json = row.get::<Option<String>>(4)?.ok_or_else(|| {
            corrupt("dashboard current reconciliation has no exact receipt result")
        })?;
        if result_json.len() > MAX_REOPEN_PAYLOAD_BYTES {
            return Err(corrupt(
                "dashboard current reconciliation result exceeds one MiB",
            ));
        }
        let result =
            serde_json::from_str::<CoordinatorReopenResult>(&result_json).map_err(|error| {
                corrupt(format!(
                    "dashboard reconciliation result is malformed: {error}"
                ))
            })?;
        let canonical = serde_json::to_string(&result).map_err(|error| {
            corrupt(format!(
                "dashboard reconciliation result is not serializable: {error}"
            ))
        })?;
        let sequence = dashboard_u64(
            row.get::<Option<i64>>(9)?
                .ok_or_else(|| corrupt("dashboard current reconciliation has no event sequence"))?,
            "reconciliation event sequence",
        )?;
        if canonical != result_json
            || row.get::<Option<String>>(5)?.as_deref()
                != Some(sha256::digest_hex(canonical.as_bytes()).as_str())
            || row.get::<Option<String>>(6)?.as_deref() != Some(result.path.as_str())
            || row
                .get::<Option<i64>>(7)?
                .map(|value| dashboard_u64(value, "reconciliation generation"))
                .transpose()?
                != Some(result.to_generation)
            || row
                .get::<Option<i64>>(8)?
                .map(|value| dashboard_u64(value, "retained sibling receipt count"))
                .transpose()?
                != Some(result.retained_sibling_receipt_count)
            || result.project_path != project_path
            || result.opened_reconciliation.len() > MAX_REOPEN_CLOSURE_ROWS
            || result.reseeded_actions.len() > MAX_REOPEN_CLOSURE_ROWS
        {
            return Err(corrupt(format!(
                "dashboard current reconciliation at sequence {sequence} disagrees with its receipt projection"
            )));
        }
        let key = (workspace_id.clone(), receipt_id.clone());
        if candidate_indices.insert(key, candidates.len()).is_some() {
            return Err(corrupt(
                "dashboard selected a duplicate current reconciliation receipt identity",
            ));
        }
        candidates.push(ReconciliationCandidate {
            project_index,
            result,
            sequence,
            projected_actions: 0,
            current_actions: Vec::new(),
        });
    }
    if covered_projects.len() != selection.projects.len() {
        return Err(corrupt(
            "dashboard reconciliation projection does not cover every selected project",
        ));
    }

    let actions_sql = format!(
        r#"{}
        SELECT project.workspace_id, project.project_path, project.project_ordinal,
               currentness.reopen_receipt_id, direct.ordinal, direct.action_id,
               direct.path, direct.action_generation, direct.state,
               COALESCE((
                   SELECT json_group_array(prerequisite_receipt_id)
                     FROM (
                         SELECT prerequisite_receipt_id
                           FROM coordination_direct_reopen_action_prerequisite_projection prerequisite
                          WHERE prerequisite.workspace_id = direct.workspace_id
                            AND prerequisite.reopen_receipt_id = direct.reopen_receipt_id
                            AND prerequisite.action_ordinal = direct.ordinal
                          ORDER BY prerequisite.prerequisite_ordinal
                     )
               ), '[]') AS prerequisites_json,
               action.action_id, action.target_path, action.generation,
               action.state, action.invalidated_sequence
          FROM selected_projects project
          JOIN coordination_direct_reopen_currentness_projection currentness
            ON currentness.workspace_id = project.workspace_id
           AND currentness.project_path = project.project_path
           AND currentness.selected_document_currentness = 'current'
          JOIN coordination_direct_reopen_action_projection direct
            ON direct.workspace_id = currentness.workspace_id
           AND direct.reopen_receipt_id = currentness.reopen_receipt_id
          LEFT JOIN coordination_action_projection action
            ON action.workspace_id = direct.workspace_id
           AND action.action_id = direct.action_id
         ORDER BY project.project_ordinal, direct.ordinal
         LIMIT {}"#,
        payload_cte(),
        RECONCILIATION_ACTIONS_TOTAL.maximum + 1
    );
    let mut action_rows = queries
        .query(
            ProjectionQueryKind::ReconciliationActions,
            &actions_sql,
            Vec::new(),
        )
        .await?;
    let mut action_total = 0_usize;
    let mut seen_actions = BTreeSet::new();
    while let Some(row) = action_rows.next().await? {
        budget.check()?;
        if action_total == RECONCILIATION_ACTIONS_TOTAL.maximum {
            return Err(RECONCILIATION_ACTIONS_TOTAL.exceeded());
        }
        let workspace_id = row.get::<String>(0)?;
        let project_index = selection.project_index(
            workspace_id.clone(),
            row.get::<String>(1)?,
            row.get::<i64>(2)?,
        )?;
        let receipt_id = row.get::<String>(3)?;
        let candidate_index = candidate_indices
            .get(&(workspace_id, receipt_id))
            .copied()
            .ok_or_else(|| corrupt("dashboard reconciliation action has no current receipt"))?;
        let candidate = &mut candidates[candidate_index];
        if candidate.project_index != project_index {
            return Err(corrupt(
                "dashboard reconciliation action escaped its project",
            ));
        }
        let ordinal = positive_ordinal(row.get::<i64>(4)?, "reconciliation action ordinal")?;
        if ordinal != candidate.projected_actions + 1 || ordinal > MAX_REOPEN_CLOSURE_ROWS {
            return Err(corrupt(
                "dashboard reconciliation action ordinals are not exact and contiguous",
            ));
        }
        let action_id = row.get::<String>(5)?;
        if !seen_actions.insert((candidate_index, action_id.clone())) {
            return Err(corrupt(
                "dashboard selected a duplicate reconciliation action identity",
            ));
        }
        let path = row.get::<String>(6)?;
        let action_generation =
            dashboard_u64(row.get::<i64>(7)?, "reconciliation action generation")?;
        let prerequisites =
            serde_json::from_str::<Vec<String>>(&row.get::<String>(9)?).map_err(|error| {
                corrupt(format!(
                    "dashboard reconciliation prerequisites are malformed: {error}"
                ))
            })?;
        let receipt_action = candidate
            .result
            .reseeded_actions
            .get(ordinal - 1)
            .ok_or_else(|| corrupt("dashboard reconciliation projection has an extra action"))?;
        if row.get::<String>(8)? != "pending"
            || receipt_action.action_id != action_id
            || receipt_action.path != path
            || receipt_action.action_generation != action_generation
            || receipt_action.waits_for != prerequisites
        {
            return Err(corrupt(format!(
                "dashboard reconciliation action at sequence {} disagrees with its receipt",
                candidate.sequence
            )));
        }
        let current_action_id = row.get::<Option<String>>(10)?.ok_or_else(|| {
            corrupt("dashboard reconciliation action has no exact current action identity")
        })?;
        let current_path = row
            .get::<Option<String>>(11)?
            .ok_or_else(|| corrupt("dashboard reconciliation action has no current path"))?;
        let current_generation = row
            .get::<Option<i64>>(12)?
            .map(|value| dashboard_u64(value, "current reconciliation action generation"))
            .transpose()?
            .ok_or_else(|| corrupt("dashboard reconciliation action has no current generation"))?;
        if current_action_id != action_id
            || current_path != path
            || current_generation != action_generation
        {
            return Err(corrupt(
                "dashboard reconciliation action identity diverges from current action authority",
            ));
        }
        if row.get::<Option<String>>(13)?.as_deref() == Some("pending")
            && row.get::<Option<i64>>(14)?.is_none()
        {
            candidate.current_actions.push(receipt_action.clone());
        }
        candidate.projected_actions += 1;
        action_total += 1;
    }
    for candidate in candidates {
        if candidate.projected_actions != candidate.result.reseeded_actions.len() {
            return Err(corrupt(format!(
                "dashboard reconciliation at sequence {} is missing projected actions",
                candidate.sequence
            )));
        }
        let view = CurrentReconciliationView {
            selected_path: candidate.result.path,
            selected_generation: candidate.result.to_generation,
            opened_reconciliation: candidate.result.opened_reconciliation,
            affected_pending_actions: candidate.current_actions,
            retained_sibling_receipt_count: candidate.result.retained_sibling_receipt_count,
        };
        payloads[candidate.project_index].reconciliation = Some(dashboard_reconciliation(view));
    }
    for payload in payloads.iter() {
        if let Some(reconciliation) = &payload.reconciliation {
            field_budget.charge(&reconciliation.selected_path)?;
            for opened in &reconciliation.opened_reconciliation {
                field_budget.charge(&opened.path)?;
                field_budget.charge(&opened.state)?;
            }
            for action in &reconciliation.affected_pending_actions {
                field_budget.charge(&action.path)?;
                field_budget.charge(&action.action_id)?;
                field_budget.charge(&action.state)?;
                for prerequisite in &action.waits_for {
                    field_budget.charge(prerequisite)?;
                }
            }
        }
    }
    Ok(())
}
