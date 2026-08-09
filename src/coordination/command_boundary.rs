use super::transaction_boundary::StoreSql as _;

use turso::Value;

use super::{
    dashboard_projection::{self, DashboardSnapshotError, SerializedDashboardSnapshot},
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
        ToolError, dependency_edit_error, document_view, invalid, lifecycle_error,
        parse_document_address, parse_path, status_error, tool_error,
    },
    path::HierarchyPath,
    role::{
        CoordinatorEditRequest, DependencyEditInput, DocumentEditInput, DocumentReadRequest,
        DocumentSearchInput, DocumentSearchMatchView, DocumentSearchView, DocumentView,
        GitEvidenceRequest, GitEvidenceView, OperationResult, ReadFormat, SectionKindInput,
        StatusRequest, StatusView,
    },
    search::DocumentSearchRequest,
    store::CoordinationStore,
};

#[derive(Debug, Clone)]
pub(super) struct CoordinationCommandBoundary {
    store: CoordinationStore,
    #[cfg(test)]
    snapshot_resource_error:
        Option<std::sync::Arc<tokio::sync::Mutex<Option<DashboardSnapshotError>>>>,
}

#[derive(Debug)]
pub(super) enum SnapshotCommandError {
    Resource(DashboardSnapshotError),
    Tool(ToolError),
}

impl From<DashboardSnapshotError> for SnapshotCommandError {
    fn from(error: DashboardSnapshotError) -> Self {
        match error {
            resource_error @ (DashboardSnapshotError::SnapshotDeadlineExceeded
            | DashboardSnapshotError::SnapshotByteBudgetExceeded
            | DashboardSnapshotError::SnapshotOutputLimitExceeded
            | DashboardSnapshotError::SnapshotLimitExceeded { .. }) => {
                Self::Resource(resource_error)
            }
            DashboardSnapshotError::SnapshotSerializationFailed(error) => {
                Self::Tool(tool_error(error))
            }
            DashboardSnapshotError::Store(error) => Self::Tool(tool_error(error)),
        }
    }
}

impl SnapshotCommandError {
    #[cfg(test)]
    pub(super) fn into_failure(self) -> super::mcp::ToolFailure {
        match self {
            Self::Resource(error) => tool_error(error).into_failure(),
            Self::Tool(error) => error.into_failure(),
        }
    }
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
            DocumentEditInput::Restore {
                section_id,
                parent_section_id,
                ordinal,
            } => {
                let _ = (parent_section_id, ordinal);
                Self::Restore { section_id }
            }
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
        Self {
            store,
            #[cfg(test)]
            snapshot_resource_error: None,
        }
    }

    #[cfg(test)]
    pub(super) const fn repository_mutation_registry(
        &self,
    ) -> &std::sync::Arc<super::store::RepositoryMutationAdmissionRegistry> {
        self.store.repository_mutation_registry()
    }

    #[cfg(test)]
    pub(super) fn with_snapshot_resource_error(
        store: CoordinationStore,
        error: DashboardSnapshotError,
    ) -> Self {
        assert!(
            matches!(
                &error,
                DashboardSnapshotError::SnapshotDeadlineExceeded
                    | DashboardSnapshotError::SnapshotByteBudgetExceeded
                    | DashboardSnapshotError::SnapshotOutputLimitExceeded
                    | DashboardSnapshotError::SnapshotLimitExceeded { .. }
            ),
            "dashboard snapshot test injection accepts resource errors only"
        );
        Self {
            store,
            snapshot_resource_error: Some(std::sync::Arc::new(tokio::sync::Mutex::new(Some(
                error,
            )))),
        }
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
        let document_command = if document_decisions.is_empty() {
            None
        } else {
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
            Some(NormalizedCommand::EditDocument(
                NormalizedEditDocument::new(
                    CommandId::generate(),
                    workspace_id.to_owned(),
                    core_cursor,
                    path.clone(),
                    batch,
                ),
            ))
        };
        let (additions, removals) = dependency_paths(dependency_decisions)?;
        match (
            document_command.as_ref(),
            additions.is_empty() && removals.is_empty(),
        ) {
            (Some(command), true) => {
                self.store
                    .execute(command)
                    .await
                    .map_err(super::mcp::command_error)?;
            }
            (Some(command), false) => {
                self.store
                    .edit_document_and_action_dependencies(
                        workspace_id,
                        command,
                        &path,
                        expected_generation,
                        additions,
                        removals,
                    )
                    .await
                    .map_err(|error| dependency_edit_error(error, &path))?;
            }
            (None, false) => {
                self.store
                    .edit_action_dependencies(
                        workspace_id,
                        &path,
                        expected_generation,
                        additions,
                        removals,
                    )
                    .await
                    .map_err(|error| dependency_edit_error(error, &path))?;
            }
            (None, true) => unreachable!("empty edit batch rejected before normalization"),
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
            review_report: None,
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
            review_report: None,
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
        let StatusRequest {
            path,
            format,
            review_page,
        } = request;
        if review_page.is_some() && (path.is_none() || format != Some(ReadFormat::Json)) {
            return Err(invalid(
                "review_page requires a canonical path and format json",
            ));
        }
        let review_page = review_page.unwrap_or_default();
        let Some(path) = path else {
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
            .lifecycle_status_with_review_page(workspace_id, &path, review_page)
            .await
            .map_err(|error| status_error(error, &path))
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

    pub(super) async fn snapshot(
        &self,
    ) -> Result<SerializedDashboardSnapshot, SnapshotCommandError> {
        #[cfg(test)]
        if let Some(error) = &self.snapshot_resource_error
            && let Some(error) = error.lock().await.take()
        {
            return Err(error.into());
        }
        dashboard_projection::serialized_snapshot(&self.store)
            .await
            .map_err(Into::into)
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
            .sql_query(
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
}

fn dependency_paths(
    decisions: Vec<DependencyMutationDecision>,
) -> Result<(Vec<HierarchyPath>, Vec<HierarchyPath>), ToolError> {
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
    Ok((additions, removals))
}
