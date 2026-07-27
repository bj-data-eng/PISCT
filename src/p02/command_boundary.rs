use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value as JsonValue;
use turso::Value;

use super::{
    document::{DocumentEditBatch, NormalizedEditDocument, NormalizedPublishRevision},
    domain::{CommandId, NormalizedCommand, WorkspaceId},
    lifecycle::project_of,
    mcp::{
        P02ToolError, document_view, invalid, normalize_document_edit, parse_document_address,
        parse_path, tool_error,
    },
    path::HierarchyPath,
    role::{
        CoordinatorEditRequest, DependencyEditInput, DocumentReadRequest, DocumentSearchInput,
        DocumentSearchMatchView, DocumentSearchView, DocumentView, OperationResult, StatusRequest,
        StatusView,
    },
    search::DocumentSearchRequest,
    store::P02Store,
};

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardSnapshot {
    pub schema: &'static str,
    pub workspaces: Vec<DashboardWorkspace>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardWorkspace {
    pub workspace_id: String,
    pub workspace_key: String,
    pub title: String,
    pub cursor: u64,
    pub projects: Vec<DashboardProject>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardProject {
    pub path: String,
    pub title: String,
    pub repository_root: String,
    pub lifecycle_stage: Option<String>,
    pub entities: Vec<DashboardEntity>,
    pub assignments: Vec<DashboardAssignment>,
    pub findings: Vec<DashboardFinding>,
    pub verification: Vec<JsonValue>,
    pub git: DashboardGit,
    pub generation: Vec<DashboardGeneration>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardEntity {
    pub path: String,
    pub parent_path: Option<String>,
    pub kind: String,
    pub title: String,
    pub archived: bool,
    pub generation: u64,
    pub revisions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardAssignment {
    pub path: String,
    pub generation: u64,
    pub role: String,
    pub action: String,
    pub stage: String,
    pub state: String,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardFinding {
    pub finding_id: String,
    pub kind: String,
    pub section_id: Option<String>,
    pub severity: String,
    pub summary: String,
    pub detail: String,
    pub disposition: String,
    pub stale: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(super) struct DashboardGit {
    pub bases: Vec<JsonValue>,
    pub spans: Vec<JsonValue>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DashboardGeneration {
    pub state: String,
    pub snapshot_digest: String,
    pub resulting_commit: Option<String>,
    pub project_folder: Option<String>,
    pub failure: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct P02CommandBoundary {
    store: P02Store,
}

impl P02CommandBoundary {
    pub(super) fn new(store: P02Store) -> Self {
        Self { store }
    }

    pub(super) async fn edit(
        &self,
        workspace_key: &str,
        request: CoordinatorEditRequest,
    ) -> Result<OperationResult, P02ToolError> {
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        if request.document_operations.is_empty() && request.dependency_operations.is_empty() {
            return Err(invalid("edit batch is empty"));
        }
        if !request.document_operations.is_empty() {
            let operations = request
                .document_operations
                .into_iter()
                .map(normalize_document_edit)
                .collect::<Result<Vec<_>, _>>()?;
            let batch = DocumentEditBatch::new(request.expected_generation, operations)
                .map_err(tool_error)?;
            let core_cursor = self
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .map_err(tool_error)?;
            let command = NormalizedCommand::EditDocument(NormalizedEditDocument::new(
                CommandId::generate(),
                workspace_id.clone(),
                core_cursor,
                path.clone(),
                batch,
            ));
            self.store
                .execute(&command)
                .await
                .map_err(super::mcp::command_error)?;
        }
        if !request.dependency_operations.is_empty() {
            self.edit_dependencies(
                &workspace_id,
                &path,
                request.expected_generation,
                &request.dependency_operations,
            )
            .await?;
        }
        let cursor = self
            .store
            .lifecycle_status(&workspace_id, &project_of(&path))
            .await
            .map_err(tool_error)?
            .workspace_cursor;
        Ok(OperationResult {
            path: path.to_string(),
            operation: "coordinator_edit".into(),
            workspace_cursor: cursor,
            context_digest: None,
            detail: "typed edit applied".into(),
        })
    }

    pub(super) async fn read_document(
        &self,
        workspace_key: &str,
        request: DocumentReadRequest,
    ) -> Result<DocumentView, P02ToolError> {
        let (document_path, revision_path) = parse_document_address(&request.path)?;
        let workspace_id = self
            .resolve_workspace(workspace_key, &document_path)
            .await?;
        let offset = usize::try_from(request.offset.unwrap_or(0))
            .map_err(|_| invalid("offset is too large"))?;
        let limit = usize::try_from(request.limit.unwrap_or(32))
            .map_err(|_| invalid("limit is too large"))?;
        let body_limit = usize::try_from(request.body_limit_bytes.unwrap_or(4096))
            .map_err(|_| invalid("body limit is too large"))?;
        let read = match revision_path {
            Some(revision) => {
                self.store
                    .read_revision(&workspace_id, &revision, offset, limit, body_limit)
                    .await
            }
            None => {
                self.store
                    .read_document(&workspace_id, &document_path, offset, limit, body_limit)
                    .await
            }
        }
        .map_err(tool_error)?;
        document_view(&read)
    }

    pub(super) async fn publish_revision(
        &self,
        workspace_key: &str,
        path_value: &str,
        expected_generation: u64,
    ) -> Result<OperationResult, P02ToolError> {
        let path = parse_path(path_value)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        let cursor = self
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .map_err(tool_error)?;
        let command = NormalizedCommand::PublishRevision(NormalizedPublishRevision::new(
            CommandId::generate(),
            workspace_id,
            cursor,
            path.clone(),
            expected_generation,
        ));
        let result = self
            .store
            .execute(&command)
            .await
            .map_err(super::mcp::command_error)?;
        Ok(OperationResult {
            path: path.to_string(),
            operation: "document_revision".into(),
            workspace_cursor: result.event().workspace_sequence(),
            context_digest: None,
            detail: "accepted".into(),
        })
    }

    pub(super) async fn search(
        &self,
        workspace_key: &str,
        request: DocumentSearchInput,
    ) -> Result<DocumentSearchView, P02ToolError> {
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        let search = DocumentSearchRequest::new(
            workspace_id,
            path,
            request.query,
            usize::try_from(request.limit.unwrap_or(20))
                .map_err(|_| invalid("limit is too large"))?,
            usize::try_from(request.excerpt_bytes.unwrap_or(512))
                .map_err(|_| invalid("excerpt limit is too large"))?,
            request.include_revisions.unwrap_or(false),
        )
        .map_err(tool_error)?;
        let result = self
            .store
            .search_documents(&search)
            .await
            .map_err(tool_error)?;
        Ok(DocumentSearchView {
            matches: result
                .matches()
                .iter()
                .map(|entry| DocumentSearchMatchView {
                    path: entry.entity_path().to_string(),
                    revision_path: entry.revision_path().map(ToString::to_string),
                    section_id: entry.section_id().to_string(),
                    heading: entry.heading().as_str().to_owned(),
                    excerpt: entry.excerpt().to_owned(),
                })
                .collect(),
            truncated: result.truncated(),
        })
    }

    pub(super) async fn status(
        &self,
        workspace_key: &str,
        request: StatusRequest,
    ) -> Result<StatusView, P02ToolError> {
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        self.store
            .lifecycle_status(&workspace_id, &path)
            .await
            .map_err(tool_error)
    }

    pub(super) async fn snapshot(&self) -> Result<DashboardSnapshot, P02ToolError> {
        dashboard_snapshot(&self.store).await.map_err(tool_error)
    }

    async fn resolve_workspace(
        &self,
        workspace_key: &str,
        path: &HierarchyPath,
    ) -> Result<WorkspaceId, P02ToolError> {
        let (workspace_id, _, _) = self
            .store
            .workspace_for_key(workspace_key)
            .await
            .map_err(tool_error)?
            .ok_or_else(|| invalid("workspace is not registered"))?;
        let connection = self.store.database.connect().map_err(tool_error)?;
        let mut rows = connection
            .query(
                "SELECT 1 FROM p02_entity_projection
                 WHERE workspace_id = ? AND canonical_path = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project_of(path).to_string()),
                ],
            )
            .await
            .map_err(tool_error)?;
        if rows.next().await.map_err(tool_error)?.is_none() {
            return Err(invalid("canonical project path is not registered"));
        }
        Ok(workspace_id)
    }

    async fn edit_dependencies(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        operations: &[DependencyEditInput],
    ) -> Result<(), P02ToolError> {
        let mut additions = Vec::new();
        let mut removals = Vec::new();
        for operation in operations {
            match operation {
                DependencyEditInput::Add { depends_on } => additions.push(parse_path(depends_on)?),
                DependencyEditInput::Remove { depends_on } => {
                    removals.push(parse_path(depends_on)?);
                }
            }
        }
        self.store
            .edit_action_dependencies(workspace_id, path, generation, additions, removals)
            .await
            .map_err(tool_error)?;
        Ok(())
    }
}

async fn dashboard_snapshot(store: &P02Store) -> Result<DashboardSnapshot, turso::Error> {
    let connection = store.database.connect()?;
    let mut revisions = BTreeMap::<String, Vec<String>>::new();
    let mut revision_rows = connection
        .query(
            "SELECT entity_path, revision_path FROM p02_document_revisions
             ORDER BY entity_path, revision_number DESC",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = revision_rows.next().await? {
        revisions
            .entry(row.get::<String>(0)?)
            .or_default()
            .push(row.get::<String>(1)?);
    }

    let mut workspace_rows = connection
        .query(
            "SELECT workspace.workspace_id,
                    COALESCE(runtime.workspace_key, workspace.workspace_id),
                    workspace.title,
                    MAX(COALESCE(core.last_workspace_sequence, 0),
                        COALESCE(role.last_workspace_sequence, 0))
             FROM p02_workspace_projection workspace
             LEFT JOIN p02_workspace_runtime runtime USING (workspace_id)
             LEFT JOIN p02_projection_metadata core USING (workspace_id)
             LEFT JOIN p02_role_projection_metadata role USING (workspace_id)
             GROUP BY workspace.workspace_id, runtime.workspace_key, workspace.title
             ORDER BY COALESCE(runtime.workspace_key, workspace.workspace_id)",
            Vec::<Value>::new(),
        )
        .await?;
    let mut workspaces = Vec::new();
    while let Some(workspace_row) = workspace_rows.next().await? {
        let workspace_id = workspace_row.get::<String>(0)?;
        let workspace_key = workspace_row.get::<String>(1)?;
        let mut project_rows = connection
            .query(
                "SELECT entity.canonical_path, entity.title, repository.canonical_root
                 FROM p02_entity_projection entity
                 JOIN p02_project_repository_projection link
                   ON link.project_entity_id = entity.entity_id
                 JOIN p02_repository_projection repository
                   ON repository.repository_id = link.repository_id
                 WHERE entity.workspace_id = ? AND entity.kind = 'project'
                 ORDER BY entity.numeric_code",
                vec![Value::Text(workspace_id.clone())],
            )
            .await?;
        let mut projects = Vec::new();
        while let Some(project_row) = project_rows.next().await? {
            let project_path = project_row.get::<String>(0)?;
            projects.push(
                load_dashboard_project(
                    &connection,
                    &workspace_id,
                    project_path,
                    project_row.get::<String>(1)?,
                    project_row.get::<String>(2)?,
                    &revisions,
                )
                .await?,
            );
        }
        workspaces.push(DashboardWorkspace {
            workspace_id,
            workspace_key,
            title: workspace_row.get::<String>(2)?,
            cursor: u64::try_from(workspace_row.get::<i64>(3)?).unwrap_or_default(),
            projects,
        });
    }
    Ok(DashboardSnapshot {
        schema: "surgeist-agent:p02:dashboard:v1",
        workspaces,
    })
}

async fn load_dashboard_project(
    connection: &turso::Connection,
    workspace_id: &str,
    path: String,
    title: String,
    repository_root: String,
    revisions: &BTreeMap<String, Vec<String>>,
) -> Result<DashboardProject, turso::Error> {
    let entities = load_entities(connection, workspace_id, &path, revisions).await?;
    let assignments = load_assignments(connection, workspace_id, &path).await?;
    let findings = load_findings(connection, workspace_id).await?;
    let verification = json_rows(
        connection,
        "SELECT bundle_json FROM p02_verification_runs
         WHERE workspace_id = ? ORDER BY recorded_sequence DESC LIMIT 20",
        workspace_id,
    )
    .await?;
    let git = load_git(connection, workspace_id).await?;
    let generation = load_generation(connection, workspace_id, &path).await?;
    let lifecycle_stage = load_stage(connection, workspace_id, &path).await?;
    Ok(DashboardProject {
        path,
        title,
        repository_root,
        lifecycle_stage,
        entities,
        assignments,
        findings,
        verification,
        git,
        generation,
    })
}

async fn load_entities(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
    revisions: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<DashboardEntity>, turso::Error> {
    let mut entity_rows = connection
        .query(
            "SELECT entity.canonical_path, parent.canonical_path, entity.kind, entity.title,
                    entity.archived, document.generation
             FROM p02_entity_projection entity
             LEFT JOIN p02_entity_projection parent ON parent.entity_id = entity.parent_entity_id
             JOIN p02_document_projection document ON document.entity_id = entity.entity_id
             WHERE entity.workspace_id = ?
               AND (entity.canonical_path = ? OR entity.canonical_path LIKE ?)
             ORDER BY entity.canonical_path",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
            ],
        )
        .await?;
    let mut entities = Vec::new();
    while let Some(row) = entity_rows.next().await? {
        let entity_path = row.get::<String>(0)?;
        entities.push(DashboardEntity {
            revisions: revisions.get(&entity_path).cloned().unwrap_or_default(),
            path: entity_path,
            parent_path: row.get::<Option<String>>(1)?,
            kind: row.get::<String>(2)?,
            title: row.get::<String>(3)?,
            archived: row.get::<i64>(4)? != 0,
            generation: u64::try_from(row.get::<i64>(5)?).unwrap_or_default(),
        });
    }
    Ok(entities)
}

async fn load_assignments(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Vec<DashboardAssignment>, turso::Error> {
    let mut assignment_rows = connection
        .query(
            "SELECT action.action_id, action.target_path, action.generation, action.role,
                    action.action_kind, action.lifecycle_stage, action.state
             FROM p02_action_projection action
             WHERE action.workspace_id = ? AND action.project_path = ?
             ORDER BY action.target_path, action.generation DESC",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    let mut assignments = Vec::new();
    while let Some(row) = assignment_rows.next().await? {
        let action_id = row.get::<String>(0)?;
        let mut dependency_rows = connection
            .query(
                "SELECT dependency_path FROM p02_action_dependencies
                 WHERE action_id = ? ORDER BY dependency_path",
                vec![Value::Text(action_id)],
            )
            .await?;
        let mut dependencies = Vec::new();
        while let Some(dependency) = dependency_rows.next().await? {
            dependencies.push(dependency.get::<String>(0)?);
        }
        assignments.push(DashboardAssignment {
            path: row.get::<String>(1)?,
            generation: u64::try_from(row.get::<i64>(2)?).unwrap_or_default(),
            role: row.get::<String>(3)?,
            action: row.get::<String>(4)?,
            stage: row.get::<String>(5)?,
            state: row.get::<String>(6)?,
            dependencies,
        });
    }
    Ok(assignments)
}

async fn load_findings(
    connection: &turso::Connection,
    workspace_id: &str,
) -> Result<Vec<DashboardFinding>, turso::Error> {
    let mut finding_rows = connection
        .query(
            "SELECT finding_id, finding_kind, section_id, severity, summary, detail,
                    disposition, invalidated_sequence
             FROM p02_findings
             WHERE workspace_id = ?
             ORDER BY recorded_sequence DESC LIMIT 100",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await?;
    let mut findings = Vec::new();
    while let Some(row) = finding_rows.next().await? {
        findings.push(DashboardFinding {
            finding_id: row.get::<String>(0)?,
            kind: row.get::<String>(1)?,
            section_id: row.get::<Option<String>>(2)?,
            severity: row.get::<String>(3)?,
            summary: row.get::<String>(4)?,
            detail: row.get::<String>(5)?,
            disposition: row.get::<String>(6)?,
            stale: row.get::<Option<i64>>(7)?.is_some(),
        });
    }
    Ok(findings)
}

async fn load_git(
    connection: &turso::Connection,
    workspace_id: &str,
) -> Result<DashboardGit, turso::Error> {
    let bases = json_rows(
        connection,
        "SELECT basis_json FROM p02_git_bases
         WHERE workspace_id = ? ORDER BY rowid DESC LIMIT 20",
        workspace_id,
    )
    .await?;
    let mut span_rows = connection
        .query(
            "SELECT target_path, head_commit FROM p02_git_spans
             WHERE workspace_id = ? ORDER BY rowid DESC LIMIT 20",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await?;
    let mut spans = Vec::new();
    while let Some(row) = span_rows.next().await? {
        spans.push(serde_json::json!({
            "target_path": row.get::<String>(0)?,
            "head_commit": row.get::<String>(1)?,
        }));
    }
    Ok(DashboardGit { bases, spans })
}

async fn load_generation(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Vec<DashboardGeneration>, turso::Error> {
    let mut generation_rows = connection
        .query(
            "SELECT state, snapshot_digest, resulting_commit, project_folder, failure
             FROM p02_git_operations
             WHERE workspace_id = ? AND project_path = ? AND operation_kind = 'generated_plans'
             ORDER BY rowid DESC LIMIT 20",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    let mut generation = Vec::new();
    while let Some(row) = generation_rows.next().await? {
        generation.push(DashboardGeneration {
            state: row.get::<String>(0)?,
            snapshot_digest: row.get::<String>(1)?,
            resulting_commit: row.get::<Option<String>>(2)?,
            project_folder: row.get::<Option<String>>(3)?,
            failure: row.get::<Option<String>>(4)?,
        });
    }
    Ok(generation)
}

async fn load_stage(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Option<String>, turso::Error> {
    let mut stage_rows = connection
        .query(
            "SELECT lifecycle_stage FROM p02_action_projection
             WHERE workspace_id = ? AND project_path = ?
             ORDER BY last_sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    stage_rows
        .next()
        .await?
        .map(|row| row.get::<String>(0))
        .transpose()
}

async fn json_rows(
    connection: &turso::Connection,
    sql: &str,
    workspace_id: &str,
) -> Result<Vec<JsonValue>, turso::Error> {
    let mut rows = connection
        .query(sql, vec![Value::Text(workspace_id.to_owned())])
        .await?;
    let mut values = Vec::new();
    while let Some(row) = rows.next().await? {
        let text = row.get::<String>(0)?;
        values.push(serde_json::from_str(&text).unwrap_or_else(
            |_| serde_json::json!({ "error": "stored evidence is not valid JSON" }),
        ));
    }
    Ok(values)
}
