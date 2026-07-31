use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value as JsonValue;
use turso::Value;

use super::{
    document::{
        DocumentEditBatch, DocumentEditOperation, NormalizedEditDocument,
        NormalizedPublishRevision, SectionContent, SectionPlacement,
    },
    domain::{
        Body, CanonicalRepositoryRoot, CommandId, NormalizedCommand, SectionId, SectionKind, Title,
        WorkspaceId, WorkspaceProvenanceKey,
    },
    lifecycle::project_of,
    mcp::{
        ToolError, document_view, invalid, lifecycle_error, parse_document_address, parse_path,
        tool_error,
    },
    path::HierarchyPath,
    role::{
        CoordinatorEditRequest, DependencyEditInput, DocumentEditInput, DocumentReadRequest,
        DocumentSearchInput, DocumentSearchMatchView, DocumentSearchView, DocumentView,
        GitEvidenceRequest, GitEvidenceView, OperationResult, SectionKindInput, StatusRequest,
        StatusView,
    },
    search::DocumentSearchRequest,
    store::{CoordinationStore, CoordinationStoreError},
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
pub(super) struct CoordinationCommandBoundary {
    store: CoordinationStore,
}

#[derive(Debug, Clone)]
pub(super) struct PublishDocumentRevision {
    path: String,
    expected_generation: u64,
}

#[derive(Debug)]
enum DocumentMutationDecision {
    Insert {
        parent_section_id: Option<String>,
        ordinal: u32,
        heading: String,
        body: String,
        section_kind: SectionKindInput,
    },
    Replace {
        section_id: String,
        heading: String,
        body: String,
        section_kind: SectionKindInput,
    },
    Move {
        section_id: String,
        parent_section_id: Option<String>,
        ordinal: u32,
    },
    Archive {
        section_id: String,
    },
    Restore {
        section_id: String,
    },
}

impl DocumentMutationDecision {
    fn select(operation: DocumentEditInput) -> Self {
        match operation {
            DocumentEditInput::Insert {
                parent_section_id,
                ordinal,
                heading,
                body,
                section_kind,
            } => Self::Insert {
                parent_section_id,
                ordinal,
                heading,
                body,
                section_kind,
            },
            DocumentEditInput::Replace {
                section_id,
                heading,
                body,
                section_kind,
            } => Self::Replace {
                section_id,
                heading,
                body,
                section_kind,
            },
            DocumentEditInput::Move {
                section_id,
                parent_section_id,
                ordinal,
            } => Self::Move {
                section_id,
                parent_section_id,
                ordinal,
            },
            DocumentEditInput::Archive { section_id } => Self::Archive { section_id },
            DocumentEditInput::Restore { section_id, .. } => Self::Restore { section_id },
        }
    }

    fn into_operation(self) -> Result<DocumentEditOperation, ToolError> {
        match self {
            Self::Insert {
                parent_section_id,
                ordinal,
                heading,
                body,
                section_kind,
            } => Ok(DocumentEditOperation::Insert {
                section_id: SectionId::generate(),
                placement: section_placement(parent_section_id, ordinal)?,
                content: section_content(heading, body, section_kind)?,
            }),
            Self::Replace {
                section_id,
                heading,
                body,
                section_kind,
            } => Ok(DocumentEditOperation::Replace {
                section_id: SectionId::parse(section_id).map_err(invalid)?,
                content: section_content(heading, body, section_kind)?,
            }),
            Self::Move {
                section_id,
                parent_section_id,
                ordinal,
            } => Ok(DocumentEditOperation::Move {
                section_id: SectionId::parse(section_id).map_err(invalid)?,
                placement: section_placement(parent_section_id, ordinal)?,
            }),
            Self::Archive { section_id } => Ok(DocumentEditOperation::Archive {
                section_id: SectionId::parse(section_id).map_err(invalid)?,
            }),
            Self::Restore { section_id } => Ok(DocumentEditOperation::Restore {
                section_id: SectionId::parse(section_id).map_err(invalid)?,
            }),
        }
    }

    #[cfg(test)]
    const fn catalog_mapping(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Insert { .. } => (
                "command_boundary.document_mutation",
                "insert",
                "coordinator_edit.document_insert",
            ),
            Self::Replace { .. } => (
                "command_boundary.document_mutation",
                "replace",
                "coordinator_edit.document_replace",
            ),
            Self::Move { .. } => (
                "command_boundary.document_mutation",
                "move",
                "coordinator_edit.document_move",
            ),
            Self::Archive { .. } => (
                "command_boundary.document_mutation",
                "archive",
                "coordinator_edit.document_archive",
            ),
            Self::Restore { .. } => (
                "command_boundary.document_mutation",
                "restore",
                "coordinator_edit.document_restore",
            ),
        }
    }
}

#[derive(Debug)]
enum DependencyMutationDecision {
    Add(String),
    Remove(String),
}

impl DependencyMutationDecision {
    fn select(operation: DependencyEditInput) -> Self {
        match operation {
            DependencyEditInput::Add { depends_on } => Self::Add(depends_on),
            DependencyEditInput::Remove { depends_on } => Self::Remove(depends_on),
        }
    }

    #[cfg(test)]
    const fn catalog_mapping(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Add(_) => (
                "command_boundary.dependency_mutation",
                "add",
                "coordinator_edit.dependency_add",
            ),
            Self::Remove(_) => (
                "command_boundary.dependency_mutation",
                "remove",
                "coordinator_edit.dependency_remove",
            ),
        }
    }
}

fn section_placement(parent: Option<String>, ordinal: u32) -> Result<SectionPlacement, ToolError> {
    SectionPlacement::new(
        parent.map(SectionId::parse).transpose().map_err(invalid)?,
        ordinal,
    )
    .map_err(tool_error)
}

fn section_content(
    heading: String,
    body: String,
    kind: SectionKindInput,
) -> Result<SectionContent, ToolError> {
    Ok(SectionContent::new(
        Title::normalize(heading).map_err(invalid)?,
        Body::normalize(body).map_err(invalid)?,
        match kind {
            SectionKindInput::Purpose => SectionKind::Purpose,
            SectionKindInput::Objective => SectionKind::Objective,
            SectionKindInput::Scope => SectionKind::Scope,
            SectionKindInput::Constraint => SectionKind::Constraint,
            SectionKindInput::Acceptance => SectionKind::Acceptance,
            SectionKindInput::Evidence => SectionKind::Evidence,
            SectionKindInput::Dependency => SectionKind::Dependency,
            SectionKindInput::ReturnContract => SectionKind::ReturnContract,
            SectionKindInput::Narrative => SectionKind::Narrative,
        },
    ))
}

impl PublishDocumentRevision {
    pub(super) fn new(path: String, expected_generation: u64) -> Self {
        Self {
            path,
            expected_generation,
        }
    }
}

impl CoordinationCommandBoundary {
    pub(super) fn new(store: CoordinationStore) -> Self {
        Self { store }
    }

    pub(super) async fn edit(
        &self,
        workspace_key: &str,
        request: CoordinatorEditRequest,
    ) -> Result<OperationResult, ToolError> {
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        self.edit_resolved(&workspace_id, path, request).await
    }

    pub(super) async fn edit_in_workspace(
        &self,
        workspace_id: &WorkspaceId,
        request: CoordinatorEditRequest,
    ) -> Result<OperationResult, ToolError> {
        let path = parse_path(&request.path)?;
        self.require_project_registered(workspace_id, &path).await?;
        self.edit_resolved(workspace_id, path, request).await
    }

    async fn edit_resolved(
        &self,
        workspace_id: &WorkspaceId,
        path: HierarchyPath,
        request: CoordinatorEditRequest,
    ) -> Result<OperationResult, ToolError> {
        let CoordinatorEditRequest {
            path: _,
            expected_generation,
            document_operations,
            dependency_operations,
        } = request;
        if document_operations.is_empty() && dependency_operations.is_empty() {
            return Err(invalid("edit batch is empty"));
        }
        let document_decisions = document_operations
            .into_iter()
            .map(DocumentMutationDecision::select)
            .collect::<Vec<_>>();
        let dependency_decisions = dependency_operations
            .into_iter()
            .map(DependencyMutationDecision::select)
            .collect::<Vec<_>>();
        if !document_decisions.is_empty() {
            let operations = document_decisions
                .into_iter()
                .map(DocumentMutationDecision::into_operation)
                .collect::<Result<Vec<_>, _>>()?;
            let batch =
                DocumentEditBatch::new(expected_generation, operations).map_err(tool_error)?;
            let core_cursor = self
                .store
                .core_workspace_cursor(workspace_id)
                .await
                .map_err(tool_error)?;
            let command = NormalizedCommand::EditDocument(NormalizedEditDocument::new(
                CommandId::generate(),
                workspace_id.to_owned(),
                core_cursor,
                path.clone(),
                batch,
            ));
            self.store
                .execute(&command)
                .await
                .map_err(super::mcp::command_error)?;
        }
        if !dependency_decisions.is_empty() {
            self.edit_dependencies(
                workspace_id,
                &path,
                expected_generation,
                dependency_decisions,
            )
            .await?;
        }
        let cursor = self
            .store
            .workspace_cursor(workspace_id)
            .await
            .map_err(tool_error)?;
        Ok(OperationResult {
            path: path.to_string(),
            operation: "coordinator_edit".into(),
            workspace_cursor: cursor,
            context_digest: None,
            detail: "typed edit applied".into(),
            publication_preparation: None,
        })
    }

    pub(super) async fn read_document(
        &self,
        workspace_key: &str,
        request: DocumentReadRequest,
    ) -> Result<DocumentView, ToolError> {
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
        let mut view = document_view(&read)?;
        view.planning = Some(
            self.store
                .planning_readback(&workspace_id, &document_path)
                .await
                .map_err(tool_error)?,
        );
        Ok(view)
    }

    pub(super) async fn publish_revision(
        &self,
        workspace_key: &str,
        request: PublishDocumentRevision,
    ) -> Result<OperationResult, ToolError> {
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        self.publish_revision_resolved(&workspace_id, path, request.expected_generation)
            .await
    }

    pub(super) async fn publish_revision_in_workspace(
        &self,
        workspace_id: &WorkspaceId,
        request: PublishDocumentRevision,
    ) -> Result<OperationResult, ToolError> {
        let path = parse_path(&request.path)?;
        self.require_project_registered(workspace_id, &path).await?;
        self.publish_revision_resolved(workspace_id, path, request.expected_generation)
            .await
    }

    async fn publish_revision_resolved(
        &self,
        workspace_id: &WorkspaceId,
        path: HierarchyPath,
        expected_generation: u64,
    ) -> Result<OperationResult, ToolError> {
        let cursor = self
            .store
            .core_workspace_cursor(workspace_id)
            .await
            .map_err(tool_error)?;
        let command = NormalizedCommand::PublishRevision(NormalizedPublishRevision::new(
            CommandId::generate(),
            workspace_id.to_owned(),
            cursor,
            path.clone(),
            expected_generation,
        ));
        self.store
            .execute(&command)
            .await
            .map_err(super::mcp::command_error)?;
        let cursor = self
            .store
            .workspace_cursor(workspace_id)
            .await
            .map_err(tool_error)?;
        Ok(OperationResult {
            path: path.to_string(),
            operation: "document_revision".into(),
            workspace_cursor: cursor,
            context_digest: None,
            detail: "accepted".into(),
            publication_preparation: None,
        })
    }

    pub(super) async fn search(
        &self,
        workspace_key: &str,
        request: DocumentSearchInput,
    ) -> Result<DocumentSearchView, ToolError> {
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
        canonical_repository: Option<&str>,
        request: StatusRequest,
    ) -> Result<StatusView, ToolError> {
        let Some(path) = request.path else {
            let canonical_repository = canonical_repository.ok_or_else(|| {
                invalid("workspace discovery requires canonical caller repository metadata")
            })?;
            let provenance_key =
                WorkspaceProvenanceKey::parse(workspace_key.to_owned()).map_err(invalid)?;
            let canonical_repository =
                CanonicalRepositoryRoot::normalize(canonical_repository.to_owned())
                    .map_err(invalid)?;
            return self
                .store
                .caller_workspace_status(&provenance_key, &canonical_repository)
                .await
                .map_err(lifecycle_error);
        };
        let path = parse_path(&path)?;
        let runtime = match canonical_repository {
            Some(repository) => self
                .store
                .workspace_for_repository(repository)
                .await
                .map_err(lifecycle_error)?,
            None => self
                .store
                .workspace_for_key(workspace_key)
                .await
                .map_err(lifecycle_error)?,
        }
        .ok_or_else(|| invalid("workspace is not registered"))?;
        let workspace_id = runtime.workspace_id();
        self.require_project_registered(workspace_id, &path).await?;
        self.store
            .lifecycle_status(workspace_id, &path)
            .await
            .map_err(lifecycle_error)
    }

    pub(super) async fn git_evidence(
        &self,
        canonical_repository: &str,
        request: GitEvidenceRequest,
    ) -> Result<GitEvidenceView, ToolError> {
        let path = parse_path(&request.path)?;
        let runtime = self
            .store
            .workspace_for_repository(canonical_repository)
            .await
            .map_err(lifecycle_error)?
            .ok_or_else(|| invalid("workspace is not registered"))?;
        let workspace_id = runtime.workspace_id();
        self.require_project_registered(workspace_id, &path).await?;
        self.store
            .git_evidence(workspace_id, &path)
            .await
            .map_err(tool_error)
    }

    pub(super) async fn snapshot(&self) -> Result<DashboardSnapshot, ToolError> {
        dashboard_snapshot(&self.store).await.map_err(tool_error)
    }

    async fn resolve_workspace(
        &self,
        workspace_key: &str,
        path: &HierarchyPath,
    ) -> Result<WorkspaceId, ToolError> {
        let runtime = self
            .store
            .workspace_for_key(workspace_key)
            .await
            .map_err(lifecycle_error)?
            .ok_or_else(|| invalid("workspace is not registered"))?;
        let workspace_id = runtime.workspace_id();
        self.require_project_registered(workspace_id, path).await?;
        Ok(workspace_id.clone())
    }

    async fn require_project_registered(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
    ) -> Result<(), ToolError> {
        let connection = self.store.database.connect().map_err(tool_error)?;
        let mut rows = connection
            .query(
                "SELECT 1 FROM coordination_entity_projection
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
        Ok(())
    }

    async fn edit_dependencies(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        decisions: Vec<DependencyMutationDecision>,
    ) -> Result<(), ToolError> {
        let mut additions = Vec::new();
        let mut removals = Vec::new();
        for decision in decisions {
            match decision {
                DependencyMutationDecision::Add(depends_on) => {
                    additions.push(parse_path(&depends_on)?);
                }
                DependencyMutationDecision::Remove(depends_on) => {
                    removals.push(parse_path(&depends_on)?);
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

#[cfg(test)]
pub(super) fn p04_c02_t05_stateful_decision_mappings()
-> Vec<(&'static str, &'static str, &'static str)> {
    [
        DocumentMutationDecision::select(DocumentEditInput::Archive {
            section_id: "section".into(),
        })
        .catalog_mapping(),
        DocumentMutationDecision::select(DocumentEditInput::Insert {
            parent_section_id: None,
            ordinal: 0,
            heading: String::new(),
            body: String::new(),
            section_kind: SectionKindInput::Narrative,
        })
        .catalog_mapping(),
        DocumentMutationDecision::select(DocumentEditInput::Move {
            section_id: "section".into(),
            parent_section_id: None,
            ordinal: 0,
        })
        .catalog_mapping(),
        DocumentMutationDecision::select(DocumentEditInput::Replace {
            section_id: "section".into(),
            heading: String::new(),
            body: String::new(),
            section_kind: SectionKindInput::Narrative,
        })
        .catalog_mapping(),
        DocumentMutationDecision::select(DocumentEditInput::Restore {
            section_id: "section".into(),
            parent_section_id: None,
            ordinal: 0,
        })
        .catalog_mapping(),
        DependencyMutationDecision::select(DependencyEditInput::Add {
            depends_on: "P01".into(),
        })
        .catalog_mapping(),
        DependencyMutationDecision::select(DependencyEditInput::Remove {
            depends_on: "P01".into(),
        })
        .catalog_mapping(),
    ]
    .into()
}

async fn dashboard_snapshot(
    store: &CoordinationStore,
) -> Result<DashboardSnapshot, CoordinationStoreError> {
    let connection = store.database.connect()?;
    let mut revisions = BTreeMap::<(String, String), Vec<String>>::new();
    let mut revision_rows = connection
        .query(
            "SELECT workspace_id, entity_path, revision_path FROM coordination_document_revisions
             ORDER BY workspace_id, entity_path, revision_number DESC",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = revision_rows.next().await? {
        revisions
            .entry((row.get::<String>(0)?, row.get::<String>(1)?))
            .or_default()
            .push(row.get::<String>(2)?);
    }

    let mut workspace_rows = connection
        .query(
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
             ORDER BY COALESCE(runtime.provenance_key, workspace.workspace_id)",
            Vec::<Value>::new(),
        )
        .await?;
    let mut workspaces = Vec::new();
    while let Some(workspace_row) = workspace_rows.next().await? {
        let workspace_id = workspace_row.get::<String>(0)?;
        let provenance_key = workspace_row.get::<Option<String>>(1)?;
        let canonical_repository = workspace_row.get::<Option<String>>(2)?;
        let workspace_key = dashboard_workspace_key(
            provenance_key,
            canonical_repository.as_deref(),
            &workspace_id,
        )?;
        let mut project_rows = connection
            .query(
                "SELECT entity.canonical_path, entity.title, repository.canonical_root
                 FROM coordination_entity_projection entity
                 JOIN coordination_project_repository_projection link
                   ON link.project_entity_id = entity.entity_id
                 JOIN coordination_repository_projection repository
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
            title: workspace_row.get::<String>(3)?,
            cursor: dashboard_u64(workspace_row.get::<i64>(4)?, "workspace cursor")?,
            projects,
        });
    }
    Ok(DashboardSnapshot {
        schema: "surgeist-agent:coordination:dashboard:v1",
        workspaces,
    })
}

fn dashboard_workspace_key(
    provenance_key: Option<String>,
    canonical_repository: Option<&str>,
    workspace_id: &str,
) -> Result<String, CoordinationStoreError> {
    let provenance_key = provenance_key.ok_or_else(|| CoordinationStoreError::CorruptLedger {
        sequence: 0,
        reason: format!("dashboard workspace '{workspace_id}' has no provenance key"),
    })?;
    let canonical_repository = CanonicalRepositoryRoot::normalize(
        canonical_repository
            .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                sequence: 0,
                reason: format!(
                    "dashboard workspace '{workspace_id}' has no canonical repository identity"
                ),
            })?
            .to_owned(),
    )
    .map_err(|error| CoordinationStoreError::CorruptLedger {
        sequence: 0,
        reason: format!(
            "dashboard workspace '{workspace_id}' has invalid canonical repository identity: \
             {error}"
        ),
    })?;
    let provenance_key = WorkspaceProvenanceKey::parse(provenance_key).map_err(|error| {
        CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!(
                "dashboard workspace '{workspace_id}' has invalid provenance key: {error}"
            ),
        }
    })?;
    if provenance_key != WorkspaceProvenanceKey::for_repository(&canonical_repository) {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!(
                "dashboard workspace '{workspace_id}' provenance does not bind its canonical \
                 repository"
            ),
        });
    }
    Ok(provenance_key.to_string())
}

async fn load_dashboard_project(
    connection: &turso::Connection,
    workspace_id: &str,
    path: String,
    title: String,
    repository_root: String,
    revisions: &BTreeMap<(String, String), Vec<String>>,
) -> Result<DashboardProject, CoordinationStoreError> {
    let entities = load_entities(connection, workspace_id, &path, revisions).await?;
    let assignments = load_assignments(connection, workspace_id, &path).await?;
    let findings = load_findings(connection, workspace_id, &path).await?;
    let verification = json_rows(
        connection,
        "SELECT verification.bundle_json
         FROM coordination_verification_runs verification
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = verification.assignment_id
          AND assignment.workspace_id = verification.workspace_id
         JOIN coordination_action_projection action
           ON action.assignment_id = assignment.assignment_id
          AND action.workspace_id = assignment.workspace_id
         WHERE verification.workspace_id = ? AND action.project_path = ?
         ORDER BY verification.recorded_sequence DESC LIMIT 20",
        vec![
            Value::Text(workspace_id.to_owned()),
            Value::Text(path.clone()),
        ],
        "verification bundle",
    )
    .await?;
    let git = load_git(connection, workspace_id, &path).await?;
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
    revisions: &BTreeMap<(String, String), Vec<String>>,
) -> Result<Vec<DashboardEntity>, CoordinationStoreError> {
    let mut entity_rows = connection
        .query(
            "SELECT entity.canonical_path, parent.canonical_path, entity.kind, entity.title,
                    entity.archived, document.generation
             FROM coordination_entity_projection entity
             LEFT JOIN coordination_entity_projection parent ON parent.entity_id = entity.parent_entity_id
             JOIN coordination_document_projection document ON document.entity_id = entity.entity_id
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
            revisions: revisions
                .get(&(workspace_id.to_owned(), entity_path.clone()))
                .cloned()
                .unwrap_or_default(),
            path: entity_path,
            parent_path: row.get::<Option<String>>(1)?,
            kind: row.get::<String>(2)?,
            title: row.get::<String>(3)?,
            archived: row.get::<i64>(4)? != 0,
            generation: dashboard_u64(row.get::<i64>(5)?, "document generation")?,
        });
    }
    Ok(entities)
}

async fn load_assignments(
    connection: &turso::Connection,
    workspace_id: &str,
    path: &str,
) -> Result<Vec<DashboardAssignment>, CoordinationStoreError> {
    let mut assignment_rows = connection
        .query(
            "SELECT action.action_id, action.target_path, action.generation, action.role,
                    action.action_kind, action.lifecycle_stage, action.state
             FROM coordination_action_projection action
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
                "SELECT dependency_path FROM coordination_action_dependencies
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
            generation: dashboard_u64(row.get::<i64>(2)?, "assignment generation")?,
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
    path: &str,
) -> Result<Vec<DashboardFinding>, CoordinationStoreError> {
    let mut finding_rows = connection
        .query(
            "SELECT finding.finding_id, finding.finding_kind, finding.section_id,
                    finding.severity, finding.summary, finding.detail,
                    finding.disposition, finding.invalidated_sequence
             FROM coordination_findings finding
             WHERE finding.workspace_id = ?
               AND (
                   (
                       finding.finding_kind = 'planning'
                       AND EXISTS (
                           SELECT 1
                           FROM coordination_planning_snapshots snapshot
                           JOIN coordination_snapshot_revisions selection
                             ON selection.snapshot_id = snapshot.snapshot_id
                           JOIN coordination_document_revisions revision
                             ON revision.revision_id = selection.revision_id
                            AND revision.entity_path = selection.entity_path
                           JOIN coordination_entity_projection entity
                             ON entity.workspace_id = revision.workspace_id
                            AND entity.canonical_path = revision.entity_path
                           WHERE snapshot.snapshot_id = finding.snapshot_id
                             AND snapshot.workspace_id = finding.workspace_id
                             AND selection.revision_id = finding.revision_id
                             AND revision.workspace_id = finding.workspace_id
                             AND (
                                 snapshot.scope_path = ?
                                 OR snapshot.scope_path LIKE ?
                             )
                             AND (
                                 entity.canonical_path = ?
                                 OR entity.canonical_path LIKE ?
                             )
                       )
                   )
                   OR (
                       finding.finding_kind = 'implementation'
                       AND EXISTS (
                           SELECT 1
                           FROM coordination_assignments assignment
                           JOIN coordination_action_projection action
                             ON action.assignment_id = assignment.assignment_id
                            AND action.workspace_id = assignment.workspace_id
                           WHERE assignment.assignment_id = finding.assignment_id
                             AND assignment.workspace_id = finding.workspace_id
                             AND action.project_path = ?
                       )
                   )
               )
             ORDER BY finding.recorded_sequence DESC LIMIT 100",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
                Value::Text(path.to_owned()),
                Value::Text(format!("{path}/%")),
                Value::Text(path.to_owned()),
            ],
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
    path: &str,
) -> Result<DashboardGit, CoordinationStoreError> {
    let bases = json_rows(
        connection,
        "SELECT basis.basis_json
         FROM coordination_git_bases basis
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = basis.assignment_id
          AND assignment.workspace_id = basis.workspace_id
         JOIN coordination_action_projection action
           ON action.assignment_id = assignment.assignment_id
          AND action.workspace_id = assignment.workspace_id
         WHERE basis.workspace_id = ? AND action.project_path = ?
         ORDER BY basis.rowid DESC LIMIT 20",
        vec![
            Value::Text(workspace_id.to_owned()),
            Value::Text(path.to_owned()),
        ],
        "Git basis",
    )
    .await?;
    let mut span_rows = connection
        .query(
            "SELECT span.target_path, span.head_commit
             FROM coordination_git_spans span
             JOIN coordination_assignments assignment
               ON assignment.assignment_id = span.assignment_id
              AND assignment.workspace_id = span.workspace_id
             JOIN coordination_action_projection action
               ON action.assignment_id = assignment.assignment_id
              AND action.workspace_id = assignment.workspace_id
             WHERE span.workspace_id = ? AND action.project_path = ?
             ORDER BY span.rowid DESC LIMIT 20",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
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
) -> Result<Vec<DashboardGeneration>, CoordinationStoreError> {
    let mut generation_rows = connection
        .query(
            "SELECT state, snapshot_digest, resulting_commit, project_folder, failure
             FROM coordination_git_operations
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
) -> Result<Option<String>, CoordinationStoreError> {
    let mut stage_rows = connection
        .query(
            "SELECT lifecycle_stage FROM coordination_action_projection
             WHERE workspace_id = ? AND project_path = ?
             ORDER BY last_sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(path.to_owned()),
            ],
        )
        .await?;
    Ok(stage_rows
        .next()
        .await?
        .map(|row| row.get::<String>(0))
        .transpose()?)
}

async fn json_rows(
    connection: &turso::Connection,
    sql: &str,
    parameters: Vec<Value>,
    evidence_kind: &str,
) -> Result<Vec<JsonValue>, CoordinationStoreError> {
    let mut rows = connection.query(sql, parameters).await?;
    let mut values = Vec::new();
    while let Some(row) = rows.next().await? {
        let text = row.get::<String>(0)?;
        values.push(serde_json::from_str(&text).map_err(|error| {
            CoordinationStoreError::CorruptPlanningData(format!(
                "dashboard {evidence_kind} evidence is not valid JSON: {error}"
            ))
        })?);
    }
    Ok(values)
}

fn dashboard_u64(value: i64, field: &str) -> Result<u64, CoordinationStoreError> {
    u64::try_from(value).map_err(|_| {
        CoordinationStoreError::CorruptPlanningData(format!("dashboard {field} is negative"))
    })
}
