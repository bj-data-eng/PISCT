use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
use std::cell::Cell;

use serde_json::Value as JsonValue;
use turso::Value;

#[cfg(test)]
use super::SnapshotTestControl;
use super::{
    DashboardSnapshotError, ProjectionBudget, dashboard_u64, dashboard_workspace_key,
    model::{
        DashboardAssignment, DashboardEntity, DashboardFinding, DashboardGeneration, DashboardGit,
        DashboardProject, DashboardSnapshot, DashboardWorkspace,
    },
};
use crate::coordination::{store::CoordinationStoreError, transaction_boundary::StoreSql as _};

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
pub(super) const DEPENDENCIES_PER_ASSIGNMENT: SnapshotLimit =
    SnapshotLimit::new("dependencies per assignment", 64);
pub(super) const DEPENDENCIES_TOTAL: SnapshotLimit =
    SnapshotLimit::new("dependencies total", 16_384);
pub(super) const FINDINGS_PER_PROJECT: SnapshotLimit =
    SnapshotLimit::new("findings per project", 100);
pub(super) const FINDINGS_TOTAL: SnapshotLimit = SnapshotLimit::new("findings total", 1_024);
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

#[derive(Clone, Copy)]
pub(super) enum ProjectionQueryKind {
    FieldLengthPreflight,
    Selection,
    Entities,
    Revisions,
    Assignments,
    AssignmentDependencies,
    Findings,
    Verification,
    GitBases,
    GitSpans,
    Generation,
    LifecycleStage,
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
        PROJECTION_QUERY_RECORDER
            .try_with(|recorder| recorder.record(kind))
            .ok();
        #[cfg(not(test))]
        let _ = kind;
        self.connection.sql_query(sql, parameters).await
    }
}

#[cfg(test)]
#[derive(Default)]
struct ProjectionQueryRecorder {
    entities: Cell<usize>,
    revisions: Cell<usize>,
    assignments: Cell<usize>,
    dependencies: Cell<usize>,
    findings: Cell<usize>,
    verification: Cell<usize>,
    git_bases: Cell<usize>,
    git_spans: Cell<usize>,
    generation: Cell<usize>,
    lifecycle_stage: Cell<usize>,
    payload_queries: Cell<usize>,
}

#[cfg(test)]
impl ProjectionQueryRecorder {
    fn record(&self, kind: ProjectionQueryKind) {
        let category = match kind {
            ProjectionQueryKind::FieldLengthPreflight | ProjectionQueryKind::Selection => None,
            ProjectionQueryKind::Entities => Some(&self.entities),
            ProjectionQueryKind::Revisions => Some(&self.revisions),
            ProjectionQueryKind::Assignments => Some(&self.assignments),
            ProjectionQueryKind::AssignmentDependencies => Some(&self.dependencies),
            ProjectionQueryKind::Findings => Some(&self.findings),
            ProjectionQueryKind::Verification => Some(&self.verification),
            ProjectionQueryKind::GitBases => Some(&self.git_bases),
            ProjectionQueryKind::GitSpans => Some(&self.git_spans),
            ProjectionQueryKind::Generation => Some(&self.generation),
            ProjectionQueryKind::LifecycleStage => Some(&self.lifecycle_stage),
        };
        if let Some(category) = category {
            category.set(category.get() + 1);
            self.payload_queries.set(self.payload_queries.get() + 1);
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RecordedProjectionQueries {
    pub(super) entities: usize,
    pub(super) revisions: usize,
    pub(super) assignments: usize,
    pub(super) dependencies: usize,
    pub(super) findings: usize,
    pub(super) verification: usize,
    pub(super) git_bases: usize,
    pub(super) git_spans: usize,
    pub(super) generation: usize,
    pub(super) lifecycle_stage: usize,
    pub(super) payload_queries: usize,
}

#[cfg(test)]
tokio::task_local! {
    static PROJECTION_QUERY_RECORDER: ProjectionQueryRecorder;
}

#[cfg(test)]
pub(super) async fn record_projection_queries<F>(
    future: F,
) -> (F::Output, RecordedProjectionQueries)
where
    F: std::future::Future,
{
    PROJECTION_QUERY_RECORDER
        .scope(ProjectionQueryRecorder::default(), async move {
            let output = future.await;
            let counts = PROJECTION_QUERY_RECORDER.with(|recorder| RecordedProjectionQueries {
                entities: recorder.entities.get(),
                revisions: recorder.revisions.get(),
                assignments: recorder.assignments.get(),
                dependencies: recorder.dependencies.get(),
                findings: recorder.findings.get(),
                verification: recorder.verification.get(),
                git_bases: recorder.git_bases.get(),
                git_spans: recorder.git_spans.get(),
                generation: recorder.generation.get(),
                lifecycle_stage: recorder.lifecycle_stage.get(),
                payload_queries: recorder.payload_queries.get(),
            });
            (output, counts)
        })
        .await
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
    entities: Vec<DashboardEntity>,
    assignments: Vec<DashboardAssignment>,
    findings: Vec<DashboardFinding>,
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
                    entities: payload.entities,
                    assignments: payload.assignments,
                    findings: payload.findings,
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
            schema: "surgeist-agent:coordination:dashboard:v1",
            workspaces,
        }
    }
}

fn corrupt(reason: impl Into<String>) -> DashboardSnapshotError {
    CoordinationStoreError::CorruptPlanningData(reason.into()).into()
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
            .checkpoint(super::SnapshotCheckpoint::WorkspacesSelected)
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
        let key = ProjectKey {
            workspace,
            path: row.get::<String>(1)?,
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
    Ok(Selection {
        workspaces,
        projects,
        project_indices,
    })
}

pub(super) async fn load_snapshot(
    connection: &turso::Connection,
    budget: &ProjectionBudget,
    #[cfg(test)] mut control: Option<SnapshotTestControl>,
) -> Result<DashboardSnapshot, DashboardSnapshotError> {
    let queries = ProjectionQueries::new(connection);
    let selection = load_selection(
        &queries,
        budget,
        #[cfg(test)]
        &mut control,
    )
    .await?;
    let mut payloads = (0..selection.projects.len())
        .map(|_| ProjectPayload::default())
        .collect::<Vec<_>>();
    let entity_locations = load_entities(&queries, &selection, &mut payloads, budget).await?;
    load_revisions(
        &queries,
        &selection,
        &entity_locations,
        &mut payloads,
        budget,
    )
    .await?;
    let assignment_locations =
        load_assignments(&queries, &selection, &mut payloads, budget).await?;
    load_dependencies(
        &queries,
        &selection,
        &assignment_locations,
        &mut payloads,
        budget,
    )
    .await?;
    load_findings(&queries, &selection, &mut payloads, budget).await?;
    load_verification(&queries, &selection, &mut payloads, budget).await?;
    load_git(&queries, &selection, &mut payloads, budget).await?;
    load_generation(&queries, &selection, &mut payloads, budget).await?;
    load_lifecycle_stages(&queries, &selection, &mut payloads, budget).await?;
    #[cfg(test)]
    if let Some(control) = control.as_mut() {
        control
            .checkpoint(super::SnapshotCheckpoint::RevisionsLoaded)
            .await;
    }
    budget.check()?;
    Ok(selection.into_snapshot(payloads))
}

type EntityLocations = BTreeMap<(ProjectKey, String), (usize, usize, String)>;

async fn load_entities(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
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
    let mut locations = BTreeMap::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        if total == ENTITIES_TOTAL.maximum {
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
        let entity_index = payloads[project_index].entities.len();
        let key = (
            ProjectKey {
                workspace: WorkspaceIdentity(workspace_id),
                path: project_path,
            },
            document_id,
        );
        if locations
            .insert(key, (project_index, entity_index, entity_path.clone()))
            .is_some()
        {
            return Err(corrupt("dashboard selected a duplicate document identity"));
        }
        payloads[project_index].entities.push(DashboardEntity {
            path: entity_path,
            parent_path: row.get::<Option<String>>(4)?,
            kind: row.get::<String>(5)?,
            title: row.get::<String>(6)?,
            archived: row.get::<i64>(7)? != 0,
            generation: dashboard_u64(row.get::<i64>(8)?, "document generation")?,
            revisions: Vec::new(),
        });
        total += 1;
    }
    Ok(locations)
}

async fn load_revisions(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    entity_locations: &EntityLocations,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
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
    Ok(())
}

type AssignmentLocations = BTreeMap<(ProjectKey, String), (usize, usize)>;

async fn load_assignments(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
) -> Result<AssignmentLocations, DashboardSnapshotError> {
    let sql = format!(
        r#"{}
        , assignment_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   action.action_id, action.target_path, action.generation, action.role,
                   action.action_kind, action.lifecycle_stage, action.state,
                   ROW_NUMBER() OVER (
                       PARTITION BY project.workspace_id, project.project_path
                       ORDER BY action.target_path, action.generation DESC
                   ) AS collection_row
            FROM selected_projects project
            JOIN coordination_action_projection action
              ON action.workspace_id = project.workspace_id
             AND action.project_path = project.project_path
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
    let mut locations = BTreeMap::new();
    let mut total = 0;
    while let Some(row) = rows.next().await? {
        budget.check()?;
        let rank = positive_ordinal(row.get::<i64>(10)?, "assignment collection row")?;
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
        let assignment_index = payloads[project_index].assignments.len();
        let key = (
            ProjectKey {
                workspace: WorkspaceIdentity(workspace_id),
                path: project_path,
            },
            action_id,
        );
        if locations
            .insert(key, (project_index, assignment_index))
            .is_some()
        {
            return Err(corrupt(
                "dashboard selected a duplicate assignment identity",
            ));
        }
        payloads[project_index]
            .assignments
            .push(DashboardAssignment {
                path: row.get::<String>(4)?,
                generation: dashboard_u64(row.get::<i64>(5)?, "assignment generation")?,
                role: row.get::<String>(6)?,
                action: row.get::<String>(7)?,
                stage: row.get::<String>(8)?,
                state: row.get::<String>(9)?,
                dependencies: Vec::new(),
            });
        total += 1;
    }
    Ok(locations)
}

async fn load_dependencies(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    assignment_locations: &AssignmentLocations,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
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
    let mut seen = BTreeSet::new();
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
        if !seen.insert((key, action_id, dependency_path.clone())) {
            return Err(corrupt(
                "dashboard selected a duplicate dependency identity",
            ));
        }
        payloads[project_index].assignments[location.1]
            .dependencies
            .push(dependency_path);
        total += 1;
    }
    Ok(())
}

async fn load_findings(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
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
    Ok(())
}

async fn load_verification(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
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
    Ok(())
}

#[derive(Clone)]
enum GitRecord {
    Basis {
        identity: String,
        json: String,
        rank: usize,
    },
    Span {
        identity: String,
        target_path: String,
        head_commit: String,
        rank: usize,
    },
}

fn git_query(kind: usize) -> String {
    format!(
        r#"{}
        , git_basis_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   basis.git_basis_id AS identity, basis.basis_json AS first_field,
                   NULL AS second_field,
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
        ), git_span_candidates AS (
            SELECT project.workspace_id, project.project_path, project.project_ordinal,
                   span.git_span_id AS identity, span.target_path AS first_field,
                   span.head_commit AS second_field,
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
                   identity, first_field, second_field, collection_row
            FROM git_basis_candidates
            WHERE collection_row <= {bases_per_project_plus_one}
            UNION ALL
            SELECT workspace_id, project_path, project_ordinal, 1 AS kind_order,
                   identity, first_field, second_field, collection_row
            FROM git_span_candidates
            WHERE collection_row <= {spans_per_project_plus_one}
        ), selected_git_records AS MATERIALIZED (
            SELECT * FROM git_records
            ORDER BY project_ordinal, kind_order, collection_row
            LIMIT {git_total_plus_one}
        )
        SELECT workspace_id, project_path, project_ordinal, identity,
               first_field, second_field, collection_row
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
            let rank = positive_ordinal(row.get::<i64>(6)?, "Git collection row")?;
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
                GitRecord::Basis {
                    identity,
                    json: row.get::<String>(4)?,
                    rank,
                }
            } else {
                GitRecord::Span {
                    identity,
                    target_path: row.get::<String>(4)?,
                    head_commit: row.get::<String>(5)?,
                    rank,
                }
            };
            if kind == 0 {
                records[project_index].0.push(record);
            } else {
                records[project_index].1.push(record);
            }
        }
    }
    let mut total = 0;
    for (project_index, (bases, spans)) in records.into_iter().enumerate() {
        for record in bases.into_iter().chain(spans) {
            if total == GIT_TOTAL.maximum {
                return Err(GIT_TOTAL.exceeded());
            }
            match record {
                GitRecord::Basis {
                    identity,
                    json,
                    rank,
                } => {
                    let _ = (identity, rank);
                    payloads[project_index]
                        .git
                        .bases
                        .push(serde_json::from_str(&json).map_err(|error| {
                            corrupt(format!(
                                "dashboard Git basis evidence is not valid JSON: {error}"
                            ))
                        })?);
                }
                GitRecord::Span {
                    identity,
                    target_path,
                    head_commit,
                    rank,
                } => {
                    let _ = (identity, rank);
                    payloads[project_index].git.spans.push(serde_json::json!({
                        "target_path": target_path,
                        "head_commit": head_commit,
                    }));
                }
            }
            total += 1;
        }
    }
    Ok(())
}

async fn load_generation(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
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
    Ok(())
}

async fn load_lifecycle_stages(
    queries: &ProjectionQueries<'_>,
    selection: &Selection,
    payloads: &mut [ProjectPayload],
    budget: &ProjectionBudget,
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
    Ok(())
}
