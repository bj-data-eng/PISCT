use super::transaction_boundary::StoreSql as _;

use turso::Value;

use super::{
    concise_output::{
        AsciiJsonString, BodyFrame, ConciseOutputBuilder, ConciseOutputError, ContinuationLine,
        ContinuationRequest, DigestToken, LocatorToken, ResponseByteBudget, SourceToken,
    },
    dashboard_projection::{self, DashboardSnapshotError, SerializedDashboardSnapshot},
    document::{
        ClosedDocumentReadItem, ClosedDocumentReadLocator, ClosedDocumentReadRequest,
        ClosedDocumentReadSelection, ClosedDocumentReadSource, DocumentDraft, DocumentEditBatch,
        DocumentEditOperation, NormalizedEditDocument, NormalizedPublishRevision,
        ResolvedDocumentRead, ResolvedDocumentReadRow, SectionContent, SectionPlacement,
    },
    domain::{
        Body, CanonicalRepositoryRoot, CommandId, ContentDigest, ContextDigest, NormalizedCommand,
        PlanningSnapshotId, SectionId, SectionKind, Title, WorkspaceId, WorkspaceProvenanceKey,
    },
    lifecycle::project_of,
    mcp::{
        ToolError, dependency_edit_error, document_view, invalid, lifecycle_error,
        parse_document_address, parse_path, status_error, tool_error,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    planning_store::load_document,
    request_workspace::{RequestCancellation, RequestCancelled},
    review_status::ReviewStatusError,
    role::{
        CoordinatorEditRequest, CoordinatorEditResult, DependencyEditInput,
        DocumentBodyContinuationInput, DocumentEditInput, DocumentEditResult,
        DocumentReadContinuationInput, DocumentReadInput, DocumentReadItemInput,
        DocumentReadRequest, DocumentReadSelectionInput, DocumentReadView,
        DocumentRevisionPublishResult, DocumentSearchArchivedInput, DocumentSearchBasisInput,
        DocumentSearchInput, DocumentSearchQueryInput, DocumentSearchView, DocumentSectionReceipt,
        DocumentSourceInput, DocumentView, GitEvidenceContinuationInput, GitEvidenceReadView,
        GitEvidenceRequest, OperationResult, ReviewPageInput, SectionKindInput, StatusRequest,
        StatusView,
        control_contract::{
            CoordinatorStatusRequest, CoordinatorStatusResult, RecoveryStatusRequest,
            ReviewRecordsStatusRequest, ScopeStatusRequest, WorkspaceStatusRequest,
        },
    },
    search::{
        ClosedDocumentSearchBasis, ClosedDocumentSearchRequest, DocumentSearchRequest,
        MAX_SEARCH_QUERY_BYTES, MAX_SEARCH_RESULTS,
    },
    sequence::AuthoredSequenceEdits,
    status::{RecoveryReadError, read_recovery_status},
    store::{CoordinationStore, CoordinationStoreError},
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

#[derive(Debug, serde::Serialize)]
pub(super) struct DashboardDocumentSearchView {
    matches: Vec<DashboardDocumentSearchMatchView>,
    truncated: bool,
}

#[derive(Debug, serde::Serialize)]
struct DashboardDocumentSearchMatchView {
    path: String,
    revision_path: Option<String>,
    section_id: String,
    heading: String,
    excerpt: String,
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

#[derive(Debug)]
struct NormalizedDocumentRead {
    request: DocumentReadInput,
    closed: ClosedDocumentReadRequest,
    limit: usize,
    start_index: usize,
}

fn normalize_document_read(
    request: DocumentReadInput,
    workspace_id: WorkspaceId,
) -> Result<NormalizedDocumentRead, ToolError> {
    if request.continuation.is_some() && request.limit.is_none() {
        return Err(invalid(
            "document read continuation must repeat the normalized limit",
        ));
    }
    let limit = usize::try_from(request.limit.unwrap_or(32))
        .map_err(|_| invalid("document read limit is too large"))?;
    if limit == 0 || limit > super::document::MAX_READ_SECTIONS {
        return Err(invalid("document read limit must be in 1..=128"));
    }
    let archived = request
        .archived
        .unwrap_or(DocumentSearchArchivedInput::Exclude);
    let (selection, normalized_selection) = normalize_document_read_selection(request.selection)?;
    let first_project = match &selection {
        ClosedDocumentReadSelection::Outline(source) => project_of(source.document_path()),
        ClosedDocumentReadSelection::Sections(items) => project_of(
            items
                .first()
                .expect("nonempty section selection was normalized")
                .source
                .document_path(),
        ),
    };
    let same_project = match &selection {
        ClosedDocumentReadSelection::Outline(_) => true,
        ClosedDocumentReadSelection::Sections(items) => items
            .iter()
            .all(|item| project_of(item.source.document_path()) == first_project),
    };
    if !same_project {
        return Err(invalid(
            "document read selections must belong to one canonical project",
        ));
    }

    let mut normalized = DocumentReadInput {
        selection: normalized_selection,
        archived: Some(archived),
        limit: Some(u32::try_from(limit).expect("bounded document read limit")),
        continuation: None,
    };
    let first_page_bytes = serde_json::to_vec(&normalized).map_err(tool_error)?;
    let first_page_digest =
        ContentDigest::parse(super::sha256::digest_hex(&first_page_bytes)).map_err(tool_error)?;
    let start_index = request
        .continuation
        .as_ref()
        .map_or(Ok(0_usize), |continuation| {
            if continuation.next_item_index > i64::MAX as u64 {
                return Err(invalid("document read continuation index is too large"));
            }
            usize::try_from(continuation.next_item_index)
                .map_err(|_| invalid("document read continuation index is too large"))
        })?;
    normalized.continuation = request
        .continuation
        .map(|continuation| {
            normalize_document_read_continuation(continuation, &normalized.selection)
        })
        .transpose()?;
    if serde_json::to_vec(&normalized).map_err(tool_error)?.len()
        > super::concise_output::MAX_CONCISE_RESPONSE_BYTES
    {
        return Err(ToolError::Domain(super::mcp::ToolFailure {
            code: "request_too_large",
            message: "document_read request exceeds one MiB".into(),
            retryable: false,
            path: Some(first_project.to_string()),
            expected_generation: None,
            observed_generation: None,
        }));
    }
    Ok(NormalizedDocumentRead {
        request: normalized,
        closed: ClosedDocumentReadRequest {
            workspace_id,
            selection,
            archived,
            first_page_digest,
        },
        limit,
        start_index,
    })
}

pub(super) fn document_read_anchor(
    request: &DocumentReadInput,
) -> Result<HierarchyPath, ToolError> {
    let source = match &request.selection {
        DocumentReadSelectionInput::Outline { source } => source,
        DocumentReadSelectionInput::Sections { items } => {
            &items
                .first()
                .ok_or_else(|| invalid("document read sections require 1..=128 items"))?
                .source
        }
    };
    match source {
        DocumentSourceInput::Revision { revision_path } => RevisionPath::parse(revision_path)
            .map(|revision| revision.document().clone())
            .map_err(invalid),
        DocumentSourceInput::Draft { path, .. } => parse_path(path),
    }
}

fn normalize_document_read_selection(
    selection: DocumentReadSelectionInput,
) -> Result<(ClosedDocumentReadSelection, DocumentReadSelectionInput), ToolError> {
    match selection {
        DocumentReadSelectionInput::Outline { source } => {
            let (source, normalized) = normalize_document_read_source(source)?;
            Ok((
                ClosedDocumentReadSelection::Outline(source),
                DocumentReadSelectionInput::Outline { source: normalized },
            ))
        }
        DocumentReadSelectionInput::Sections { items } => {
            if items.is_empty() || items.len() > super::document::MAX_READ_SECTIONS {
                return Err(invalid("document read sections require 1..=128 items"));
            }
            let mut closed = Vec::with_capacity(items.len());
            let mut normalized = Vec::with_capacity(items.len());
            let mut distinct = std::collections::BTreeSet::new();
            for item in items {
                let (source, source_input) = normalize_document_read_source(item.source)?;
                let (locator, locator_input) = normalize_document_read_locator(&item.locator)?;
                let normalized_item = DocumentReadItemInput {
                    source: source_input,
                    locator: locator_input,
                };
                if !distinct.insert(normalized_item.clone()) {
                    return Err(invalid("document read section selectors must be distinct"));
                }
                closed.push(ClosedDocumentReadItem { source, locator });
                normalized.push(normalized_item);
            }
            Ok((
                ClosedDocumentReadSelection::Sections(closed),
                DocumentReadSelectionInput::Sections { items: normalized },
            ))
        }
    }
}

fn normalize_document_read_source(
    source: DocumentSourceInput,
) -> Result<(ClosedDocumentReadSource, DocumentSourceInput), ToolError> {
    match source {
        DocumentSourceInput::Revision { revision_path } => {
            let revision_path = RevisionPath::parse(&revision_path).map_err(invalid)?;
            SourceToken::revision(&revision_path);
            Ok((
                ClosedDocumentReadSource::Revision {
                    revision_path: revision_path.clone(),
                },
                DocumentSourceInput::Revision {
                    revision_path: revision_path.to_string(),
                },
            ))
        }
        DocumentSourceInput::Draft {
            path,
            generation,
            basis_digest,
        } => {
            let path = parse_path(&path)?;
            if generation > i64::MAX as u64 {
                return Err(invalid("document draft generation is too large"));
            }
            let basis_digest = ContentDigest::parse(basis_digest).map_err(invalid)?;
            SourceToken::draft(&path, generation, &DigestToken::from_content(&basis_digest))
                .map_err(invalid)?;
            Ok((
                ClosedDocumentReadSource::Draft {
                    path: path.clone(),
                    generation,
                    basis_digest: basis_digest.clone(),
                },
                DocumentSourceInput::Draft {
                    path: path.to_string(),
                    generation,
                    basis_digest: basis_digest.as_str().to_owned(),
                },
            ))
        }
    }
}

fn normalize_document_read_locator(
    locator: &str,
) -> Result<(ClosedDocumentReadLocator, String), ToolError> {
    let token = LocatorToken::parse(locator).map_err(invalid)?;
    if token.as_str() == "outline" {
        return Err(invalid("section selections require a section_id"));
    }
    let closed =
        ClosedDocumentReadLocator::Section(SectionId::parse(token.as_str()).map_err(invalid)?);
    Ok((closed, token.as_str().to_owned()))
}

fn normalize_document_read_continuation(
    continuation: DocumentReadContinuationInput,
    selection: &DocumentReadSelectionInput,
) -> Result<DocumentReadContinuationInput, ToolError> {
    if continuation.next_item_index > i64::MAX as u64 {
        return Err(invalid("document read continuation index is too large"));
    }
    let read_basis_digest =
        ContentDigest::parse(continuation.read_basis_digest).map_err(invalid)?;
    let body = continuation
        .body
        .map(|body| {
            if body.next_utf8_byte_offset == 0 || body.next_utf8_byte_offset > i64::MAX as u64 {
                return Err(invalid(
                    "document body continuation offset is outside its bound",
                ));
            }
            let (_, source) = normalize_document_read_source(body.source)?;
            let (_, locator) = normalize_document_read_locator(&body.locator)?;
            let body_digest = ContentDigest::parse(body.body_digest).map_err(invalid)?;
            let index = usize::try_from(continuation.next_item_index)
                .map_err(|_| invalid("document read continuation index is too large"))?;
            let matches_selection = match selection {
                DocumentReadSelectionInput::Outline { .. } => false,
                DocumentReadSelectionInput::Sections { items } => items
                    .get(index)
                    .is_some_and(|item| item.source == source && item.locator == locator),
            };
            if !matches_selection {
                return Err(invalid(
                    "document body continuation does not match its selected item",
                ));
            }
            Ok(DocumentBodyContinuationInput {
                source,
                locator,
                body_digest: body_digest.as_str().to_owned(),
                next_utf8_byte_offset: body.next_utf8_byte_offset,
            })
        })
        .transpose()?;
    Ok(DocumentReadContinuationInput {
        read_basis_digest: read_basis_digest.as_str().to_owned(),
        next_item_index: continuation.next_item_index,
        body,
    })
}

fn normalize_document_search(
    request: DocumentSearchInput,
    workspace_id: WorkspaceId,
    scope: HierarchyPath,
) -> Result<
    (
        DocumentSearchInput,
        ClosedDocumentSearchRequest,
        usize,
        ContentDigest,
    ),
    ToolError,
> {
    let DocumentSearchInput {
        basis,
        scope: _,
        query,
        fields,
        section_kinds,
        archived,
        limit,
        continuation,
    } = request;
    let query = match query {
        DocumentSearchQueryInput::Literal { value } => value.trim().to_owned(),
    };
    if query.is_empty() || query.len() > MAX_SEARCH_QUERY_BYTES {
        return Err(invalid(
            "literal query must contain 1..=256 normalized UTF-8 bytes",
        ));
    }
    let mut normalized_fields = fields.clone();
    normalized_fields.sort();
    let fields = fields
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    if fields.is_empty() || fields.len() != normalized_fields.len() {
        return Err(invalid("fields must be a nonempty duplicate-free subset"));
    }
    normalized_fields.dedup();

    let (section_kinds, normalized_section_kinds) = match section_kinds {
        Some(mut values) => {
            let original_len = values.len();
            values.sort();
            values.dedup();
            if values.is_empty() || values.len() != original_len {
                return Err(invalid(
                    "section_kinds must be omitted or duplicate-free and nonempty",
                ));
            }
            (
                Some(
                    values
                        .iter()
                        .copied()
                        .collect::<std::collections::BTreeSet<_>>(),
                ),
                Some(values),
            )
        }
        None => (None, None),
    };
    let archived = archived.unwrap_or(DocumentSearchArchivedInput::Exclude);
    let limit = usize::try_from(limit.unwrap_or(32)).map_err(|_| invalid("limit is too large"))?;
    if limit == 0 || limit > MAX_SEARCH_RESULTS {
        return Err(invalid("limit must be in 1..=128"));
    }

    let (basis, normalized_basis) = normalize_search_basis(basis, &scope)?;
    let mut normalized = DocumentSearchInput {
        basis: normalized_basis,
        scope: scope.to_string(),
        query: DocumentSearchQueryInput::Literal {
            value: query.clone(),
        },
        fields: normalized_fields,
        section_kinds: normalized_section_kinds,
        archived: Some(archived),
        limit: Some(u32::try_from(limit).expect("bounded search limit")),
        continuation: None,
    };
    let request_digest = normalized_document_search_digest(&normalized)?;
    let (continuation_basis_digest, after, normalized_continuation) = continuation
        .map(|continuation| {
            normalize_search_continuation(continuation, &basis, &scope, &request_digest)
        })
        .transpose()?
        .map_or((None, None, None), |(digest, after, normalized)| {
            (Some(digest), Some(after), Some(normalized))
        });
    normalized.continuation = normalized_continuation;
    if serde_json::to_vec(&normalized).map_err(tool_error)?.len()
        > super::concise_output::MAX_CONCISE_RESPONSE_BYTES
    {
        return Err(super::mcp::ToolError::Domain(super::mcp::ToolFailure {
            code: "request_too_large",
            message: "document_search request exceeds one MiB".into(),
            retryable: false,
            path: Some(scope.to_string()),
            expected_generation: None,
            observed_generation: None,
        }));
    }
    Ok((
        normalized,
        ClosedDocumentSearchRequest {
            workspace_id,
            basis,
            scope,
            query,
            fields,
            section_kinds,
            archived,
            continuation_basis_digest,
            after,
        },
        limit,
        request_digest,
    ))
}

fn normalized_document_search_digest(
    first_page: &DocumentSearchInput,
) -> Result<ContentDigest, ToolError> {
    debug_assert!(first_page.continuation.is_none());
    let bytes = serde_json::to_vec(first_page).map_err(tool_error)?;
    ContentDigest::parse(super::sha256::digest_hex(&bytes)).map_err(tool_error)
}

fn normalize_search_basis(
    basis: DocumentSearchBasisInput,
    scope: &HierarchyPath,
) -> Result<(ClosedDocumentSearchBasis, DocumentSearchBasisInput), ToolError> {
    match basis {
        DocumentSearchBasisInput::Assignment {
            path,
            generation,
            context_digest,
        } => {
            let path = parse_path(&path)?;
            require_search_scope(scope, &path)?;
            let context_digest = ContextDigest::parse(context_digest).map_err(invalid)?;
            Ok((
                ClosedDocumentSearchBasis::Assignment {
                    path: path.clone(),
                    generation,
                    context_digest: context_digest.clone(),
                },
                DocumentSearchBasisInput::Assignment {
                    path: path.to_string(),
                    generation,
                    context_digest: context_digest.as_str().to_owned(),
                },
            ))
        }
        DocumentSearchBasisInput::Accepted {
            project_path,
            snapshot_id,
            snapshot_digest,
        } => normalize_snapshot_search_basis(
            false,
            project_path,
            snapshot_id,
            snapshot_digest,
            scope,
        ),
        DocumentSearchBasisInput::Candidate {
            project_path,
            snapshot_id,
            snapshot_digest,
        } => {
            normalize_snapshot_search_basis(true, project_path, snapshot_id, snapshot_digest, scope)
        }
        DocumentSearchBasisInput::Drafts { scope: basis_scope } => {
            let basis_scope = parse_path(&basis_scope)?;
            require_search_scope(scope, &basis_scope)?;
            Ok((
                ClosedDocumentSearchBasis::Drafts {
                    scope: basis_scope.clone(),
                },
                DocumentSearchBasisInput::Drafts {
                    scope: basis_scope.to_string(),
                },
            ))
        }
        DocumentSearchBasisInput::ExplicitRevisions { revision_paths } => {
            if revision_paths.is_empty() || revision_paths.len() > 128 {
                return Err(invalid("explicit revisions require 1..=128 paths"));
            }
            let original_len = revision_paths.len();
            let mut revision_paths = revision_paths
                .into_iter()
                .map(|value| RevisionPath::parse(&value).map_err(invalid))
                .collect::<Result<Vec<_>, _>>()?;
            if revision_paths
                .iter()
                .any(|revision| !search_scope_contains(scope, revision.document()))
            {
                return Err(invalid("explicit revision lies outside search scope"));
            }
            revision_paths.sort();
            revision_paths.dedup();
            if revision_paths.len() != original_len {
                return Err(invalid("explicit revisions must be distinct"));
            }
            Ok((
                ClosedDocumentSearchBasis::ExplicitRevisions {
                    revision_paths: revision_paths.clone(),
                },
                DocumentSearchBasisInput::ExplicitRevisions {
                    revision_paths: revision_paths.iter().map(ToString::to_string).collect(),
                },
            ))
        }
    }
}

fn normalize_snapshot_search_basis(
    candidate: bool,
    project_path: String,
    snapshot_id: String,
    snapshot_digest: String,
    scope: &HierarchyPath,
) -> Result<(ClosedDocumentSearchBasis, DocumentSearchBasisInput), ToolError> {
    let project_path = parse_path(&project_path)?;
    if project_path.kind() != EntityKind::Project {
        return Err(invalid("snapshot basis project_path must be a project"));
    }
    require_search_scope(scope, &project_path)?;
    let snapshot_id = PlanningSnapshotId::parse(snapshot_id).map_err(invalid)?;
    let snapshot_digest = ContentDigest::parse(snapshot_digest).map_err(invalid)?;
    if candidate {
        Ok((
            ClosedDocumentSearchBasis::Candidate {
                project_path: project_path.clone(),
                snapshot_id: snapshot_id.clone(),
                snapshot_digest: snapshot_digest.clone(),
            },
            DocumentSearchBasisInput::Candidate {
                project_path: project_path.to_string(),
                snapshot_id: snapshot_id.to_string(),
                snapshot_digest: snapshot_digest.as_str().to_owned(),
            },
        ))
    } else {
        Ok((
            ClosedDocumentSearchBasis::Accepted {
                project_path: project_path.clone(),
                snapshot_id: snapshot_id.clone(),
                snapshot_digest: snapshot_digest.clone(),
            },
            DocumentSearchBasisInput::Accepted {
                project_path: project_path.to_string(),
                snapshot_id: snapshot_id.to_string(),
                snapshot_digest: snapshot_digest.as_str().to_owned(),
            },
        ))
    }
}

fn normalize_search_continuation(
    continuation: super::role::DocumentSearchContinuationInput,
    basis: &ClosedDocumentSearchBasis,
    scope: &HierarchyPath,
    request_digest: &ContentDigest,
) -> Result<
    (
        ContentDigest,
        super::role::DocumentSearchPositionInput,
        super::role::DocumentSearchContinuationInput,
    ),
    ToolError,
> {
    let submitted_request_digest =
        ContentDigest::parse(continuation.request_digest.clone()).map_err(invalid)?;
    if &submitted_request_digest != request_digest {
        return Err(invalid("document search continuation is invalid"));
    }
    let digest = ContentDigest::parse(continuation.basis_digest.clone()).map_err(invalid)?;
    if continuation.after.rank > 4 {
        return Err(invalid("document search continuation rank is invalid"));
    }
    LocatorToken::parse(&continuation.after.locator).map_err(invalid)?;
    match (&continuation.after.source, basis) {
        (
            DocumentSourceInput::Revision { revision_path },
            ClosedDocumentSearchBasis::ExplicitRevisions { revision_paths },
        ) => {
            let revision = RevisionPath::parse(revision_path).map_err(invalid)?;
            if !revision_paths.contains(&revision)
                || !search_scope_contains(scope, revision.document())
            {
                return Err(invalid("continuation revision is outside the exact basis"));
            }
            SourceToken::revision(&revision);
        }
        (
            DocumentSourceInput::Revision { revision_path },
            ClosedDocumentSearchBasis::Accepted { .. }
            | ClosedDocumentSearchBasis::Candidate { .. }
            | ClosedDocumentSearchBasis::Assignment { .. },
        ) => {
            let revision = RevisionPath::parse(revision_path).map_err(invalid)?;
            if !search_scope_contains(scope, revision.document()) {
                return Err(invalid("continuation revision is outside search scope"));
            }
            SourceToken::revision(&revision);
        }
        (
            DocumentSourceInput::Draft {
                path,
                generation,
                basis_digest,
            },
            ClosedDocumentSearchBasis::Drafts { scope: basis_scope },
        ) => {
            let path = parse_path(path)?;
            if !search_scope_contains(scope, &path) || !search_scope_contains(basis_scope, &path) {
                return Err(invalid("continuation draft is outside the exact basis"));
            }
            if ContentDigest::parse(basis_digest.clone()).map_err(invalid)? != digest {
                return Err(invalid("continuation draft and page basis digests differ"));
            }
            SourceToken::draft(&path, *generation, &DigestToken::from_content(&digest))
                .map_err(invalid)?;
        }
        _ => return Err(invalid("continuation source kind does not match its basis")),
    }
    Ok((
        digest.clone(),
        continuation.after.clone(),
        super::role::DocumentSearchContinuationInput {
            request_digest: request_digest.as_str().to_owned(),
            basis_digest: digest.as_str().to_owned(),
            after: continuation.after,
        },
    ))
}

fn require_search_scope(
    scope: &HierarchyPath,
    basis_scope: &HierarchyPath,
) -> Result<(), ToolError> {
    if search_scope_contains(basis_scope, scope) {
        Ok(())
    } else {
        Err(invalid("search scope lies outside its basis scope"))
    }
}

fn search_scope_contains(scope: &HierarchyPath, candidate: &HierarchyPath) -> bool {
    candidate == scope || candidate.is_descendant_of(scope)
}

fn document_search_error(error: CoordinationStoreError) -> ToolError {
    let (code, retryable) = match &error {
        CoordinationStoreError::SearchBasisStale => ("stale_generation", true),
        CoordinationStoreError::InvalidSearchBound(_)
        | CoordinationStoreError::InvalidSearchContinuation => ("invalid_input", false),
        CoordinationStoreError::SearchCandidateLimitExceeded
        | CoordinationStoreError::SearchCandidateByteLimitExceeded
        | CoordinationStoreError::SearchScannedByteLimitExceeded => ("query_too_broad", false),
        CoordinationStoreError::SearchPayloadByteLimitExceeded => ("query_too_broad", false),
        CoordinationStoreError::UnknownEntity(_)
        | CoordinationStoreError::UnknownRevision(_)
        | CoordinationStoreError::UnknownSnapshot(_) => ("not_found", false),
        CoordinationStoreError::Backend(_) => ("backend_error", true),
        CoordinationStoreError::Serialize(_)
        | CoordinationStoreError::Model(_)
        | CoordinationStoreError::CorruptLedger { .. }
        | CoordinationStoreError::CorruptPlanningData(_)
        | CoordinationStoreError::ProjectionMismatch { .. }
        | CoordinationStoreError::SnapshotDigestMismatch { .. }
        | CoordinationStoreError::RevisionDigestMismatch { .. }
        | CoordinationStoreError::MissingSnapshotRevision(_) => ("corrupt_ledger", false),
        _ => ("coordination_rejected", false),
    };
    ToolError::Domain(super::mcp::ToolFailure {
        code,
        message: error.to_string(),
        retryable,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn concise_search_error(error: ConciseOutputError) -> ToolError {
    let code = match error {
        ConciseOutputError::ResponseTooLarge => "response_too_large",
        _ => "coordination_rejected",
    };
    ToolError::Domain(super::mcp::ToolFailure {
        code,
        message: error.to_string(),
        retryable: false,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn status_concise_error(error: ConciseOutputError, path: Option<&HierarchyPath>) -> ToolError {
    let code = if matches!(error, ConciseOutputError::ResponseTooLarge) {
        "response_too_large"
    } else {
        "corrupt_ledger"
    };
    status_failure(code, error, false, path, None)
}

fn status_failure(
    code: &'static str,
    message: impl ToString,
    retryable: bool,
    path: Option<&HierarchyPath>,
    recovery: Option<serde_json::Value>,
) -> ToolError {
    ToolError::Status(Box::new(super::mcp::StatusToolFailure {
        code,
        message: message.to_string(),
        retryable,
        path: path.map(ToString::to_string),
        recovery,
    }))
}

fn review_status_tool_error(error: ReviewStatusError, path: &HierarchyPath) -> ToolError {
    match error {
        ReviewStatusError::Backend(error) => {
            status_failure("backend_error", error, true, Some(path), None)
        }
        ReviewStatusError::InvalidInput(reason) => {
            status_failure("invalid_input", reason, false, Some(path), None)
        }
        ReviewStatusError::StaleReviewCursor { expected, observed } => status_failure(
            "stale_review_cursor",
            format!("review cursor is stale: expected {expected}, observed {observed}"),
            true,
            Some(path),
            Some(serde_json::json!({
                "concern": "review_records",
                "path": path.to_string()
            })),
        ),
        ReviewStatusError::Corrupt(reason) => {
            status_failure("corrupt_ledger", reason, false, Some(path), None)
        }
    }
}

fn recovery_status_tool_error(error: RecoveryReadError, path: &HierarchyPath) -> ToolError {
    match error {
        RecoveryReadError::Backend(error) => {
            status_failure("backend_error", error, true, Some(path), None)
        }
        RecoveryReadError::Serialize(error) => {
            status_failure("corrupt_ledger", error, false, Some(path), None)
        }
        RecoveryReadError::Corrupt(error) => {
            status_failure("corrupt_ledger", error, false, Some(path), None)
        }
        RecoveryReadError::InvalidInput(reason) => {
            status_failure("invalid_input", reason, false, Some(path), None)
        }
        RecoveryReadError::StaleCursor { expected, observed } => status_failure(
            "stale_recovery_cursor",
            format!("recovery cursor is stale: expected {expected}, observed {observed}"),
            true,
            Some(path),
            Some(serde_json::json!({
                "concern": "recovery",
                "path": path.to_string()
            })),
        ),
    }
}

fn concern_status_lifecycle_error(
    error: super::lifecycle::LifecycleError,
    path: Option<&HierarchyPath>,
) -> ToolError {
    match error {
        super::lifecycle::LifecycleError::ObservabilityBound(reason) => {
            status_failure("response_too_large", reason, false, path, None)
        }
        error => match path {
            Some(path) => status_error(error, path),
            None => lifecycle_error(error),
        },
    }
}

fn document_read_error(error: CoordinationStoreError) -> ToolError {
    let (code, retryable) = match &error {
        CoordinationStoreError::DocumentReadBasisStale => ("stale_generation", true),
        CoordinationStoreError::DocumentReadBasisTooBroad => ("query_too_broad", false),
        CoordinationStoreError::InvalidDocumentReadContinuation
        | CoordinationStoreError::InvalidSearchBound(_)
        | CoordinationStoreError::Document(super::document::DocumentError::InvalidReadBound {
            ..
        }) => ("invalid_input", false),
        CoordinationStoreError::UnknownEntity(_)
        | CoordinationStoreError::UnknownRevision(_)
        | CoordinationStoreError::Document(super::document::DocumentError::UnknownReadLocator(_)) => {
            ("not_found", false)
        }
        CoordinationStoreError::Backend(_) => ("backend_error", true),
        CoordinationStoreError::Serialize(_)
        | CoordinationStoreError::Model(_)
        | CoordinationStoreError::CorruptLedger { .. }
        | CoordinationStoreError::CorruptPlanningData(_)
        | CoordinationStoreError::ProjectionMismatch { .. }
        | CoordinationStoreError::RevisionDigestMismatch { .. } => ("corrupt_ledger", false),
        _ => ("coordination_rejected", false),
    };
    ToolError::Domain(super::mcp::ToolFailure {
        code,
        message: error.to_string(),
        retryable,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn concise_document_read_error(error: ConciseOutputError) -> ToolError {
    let code = match error {
        ConciseOutputError::ResponseTooLarge => "response_too_large",
        _ => "coordination_rejected",
    };
    ToolError::Domain(super::mcp::ToolFailure {
        code,
        message: error.to_string(),
        retryable: false,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn git_evidence_failure(
    code: &'static str,
    message: impl Into<String>,
    retryable: bool,
) -> ToolError {
    ToolError::Domain(super::mcp::ToolFailure {
        code,
        message: message.into(),
        retryable,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn concise_git_evidence_error(error: ConciseOutputError) -> ToolError {
    let code = match error {
        ConciseOutputError::ResponseTooLarge => "response_too_large",
        _ => "invalid_input",
    };
    git_evidence_failure(code, error.to_string(), false)
}

pub(super) fn render_git_evidence_page(
    request: &GitEvidenceRequest,
    evidence: &super::role::GitEvidenceSetView,
    span_ids: &[String],
    snapshot_digest: &ContentDigest,
    start: usize,
    limit: usize,
) -> Result<String, ToolError> {
    let mut header = String::new();
    for span in &evidence.spans {
        use std::fmt::Write as _;
        writeln!(
            header,
            "{} {}..{}",
            span.path, span.repository_basis.base_commit, span.head_commit
        )
        .expect("writing to String cannot fail");
    }
    let page_end = start.saturating_add(limit).min(evidence.commits.len());
    let continuation_for =
        |next_commit_index: usize| -> Result<Option<ContinuationLine>, ToolError> {
            if next_commit_index >= evidence.commits.len() {
                return Ok(None);
            }
            let next = GitEvidenceRequest {
                path: request.path.clone(),
                aggregation: request.aggregation,
                limit: request.limit,
                continuation: Some(GitEvidenceContinuationInput {
                    snapshot_digest: snapshot_digest.as_str().to_owned(),
                    span_ids: span_ids.to_vec(),
                    next_commit_index: u32::try_from(next_commit_index)
                        .map_err(|_| invalid("Git evidence continuation index is too large"))?,
                }),
            };
            let request =
                ContinuationRequest::git_evidence(&next).map_err(concise_git_evidence_error)?;
            ContinuationLine::new(&request, ResponseByteBudget::maximum())
                .map(Some)
                .map_err(concise_git_evidence_error)
        };

    let initial_continuation = continuation_for(start)?;
    let mut output = ConciseOutputBuilder::new(ResponseByteBudget::maximum());
    if !header.is_empty() {
        output
            .try_push(&header, initial_continuation)
            .map_err(concise_git_evidence_error)?;
    }
    for (emitted, (index, commit)) in evidence
        .commits
        .iter()
        .enumerate()
        .take(page_end)
        .skip(start)
        .enumerate()
    {
        use std::fmt::Write as _;
        let mut block = String::new();
        writeln!(
            block,
            "{} {}",
            commit.commit_id,
            AsciiJsonString::new(&commit.subject)
        )
        .expect("writing to String cannot fail");
        for change in &commit.changes {
            writeln!(
                block,
                "{} {}",
                change.kind.as_str(),
                AsciiJsonString::new(&change.path)
            )
            .expect("writing to String cannot fail");
        }
        let next = continuation_for(index + 1)?;
        if !output
            .try_push(&block, next)
            .map_err(concise_git_evidence_error)?
        {
            if emitted == 0 {
                return Err(git_evidence_failure(
                    "response_too_large",
                    "one complete captured Git commit does not fit the response",
                    false,
                ));
            }
            break;
        }
    }
    if header.is_empty() && evidence.commits.is_empty() {
        return Ok(String::new());
    }
    Ok(output.finish())
}

fn invalid_document_read_continuation() -> ToolError {
    document_read_error(CoordinationStoreError::InvalidDocumentReadContinuation)
}

fn render_document_read(
    normalized: &NormalizedDocumentRead,
    resolved: &ResolvedDocumentRead,
) -> Result<String, ToolError> {
    if let Some(continuation) = &normalized.request.continuation {
        let submitted = ContentDigest::parse(continuation.read_basis_digest.clone())
            .map_err(|_| invalid_document_read_continuation())?;
        if submitted != resolved.read_basis_digest {
            return Err(invalid_document_read_continuation());
        }
    }
    if normalized.start_index >= resolved.rows.len() {
        return Err(invalid_document_read_continuation());
    }
    if let Some(body) = normalized
        .request
        .continuation
        .as_ref()
        .and_then(|continuation| continuation.body.as_ref())
    {
        let row = resolved
            .rows
            .get(normalized.start_index)
            .ok_or_else(invalid_document_read_continuation)?;
        let ResolvedDocumentReadRow::Section {
            source,
            locator,
            body: current_body,
            body_digest,
            ..
        } = row
        else {
            return Err(invalid_document_read_continuation());
        };
        if source != &body.source
            || locator.as_str() != body.locator
            || body_digest.as_str() != body.body_digest
        {
            return Err(invalid_document_read_continuation());
        }
        let start = usize::try_from(body.next_utf8_byte_offset)
            .map_err(|_| invalid_document_read_continuation())?;
        if start == 0 || start >= current_body.len() || !current_body.is_char_boundary(start) {
            return Err(invalid_document_read_continuation());
        }
        return render_document_body_chunk(
            &normalized.request,
            resolved,
            normalized.start_index,
            start,
        );
    }

    let mut output = ConciseOutputBuilder::new(ResponseByteBudget::maximum());
    let page_end = normalized
        .start_index
        .saturating_add(normalized.limit)
        .min(resolved.rows.len());
    for index in normalized.start_index..page_end {
        let row = &resolved.rows[index];
        let rendered = match row {
            ResolvedDocumentReadRow::Outline {
                source_token,
                locator,
                parent_section_id,
                heading,
                ..
            } => format!(
                "{} {} {} {}\n",
                source_token,
                locator,
                parent_section_id
                    .as_ref()
                    .map_or_else(|| "root".to_owned(), ToString::to_string),
                AsciiJsonString::new(heading)
            ),
            ResolvedDocumentReadRow::Section {
                source_token,
                locator,
                heading,
                body,
                ..
            } => BodyFrame::new(source_token, locator, heading, body, 0, body.len())
                .map_err(concise_document_read_error)?
                .as_str()
                .to_owned(),
        };
        let continuation =
            document_read_continuation_line(&normalized.request, resolved, index + 1, None)?;
        match output.try_push(&rendered, continuation) {
            Ok(true) => {}
            Ok(false) => break,
            Err(ConciseOutputError::ResponseTooLarge)
                if index == normalized.start_index
                    && matches!(row, ResolvedDocumentReadRow::Section { body, .. } if !body.is_empty()) =>
            {
                return render_document_body_chunk(&normalized.request, resolved, index, 0);
            }
            Err(error) => return Err(concise_document_read_error(error)),
        }
    }
    Ok(output.finish())
}

fn document_read_continuation_line(
    request: &DocumentReadInput,
    resolved: &ResolvedDocumentRead,
    next_item_index: usize,
    next_body_offset: Option<usize>,
) -> Result<Option<ContinuationLine>, ToolError> {
    if next_item_index >= resolved.rows.len() {
        return Ok(None);
    }
    let body = next_body_offset
        .map(|offset| {
            let ResolvedDocumentReadRow::Section {
                source,
                locator,
                body_digest,
                ..
            } = &resolved.rows[next_item_index]
            else {
                return Err(invalid_document_read_continuation());
            };
            Ok(DocumentBodyContinuationInput {
                source: source.clone(),
                locator: locator.as_str().to_owned(),
                body_digest: body_digest.as_str().to_owned(),
                next_utf8_byte_offset: u64::try_from(offset)
                    .map_err(|_| invalid_document_read_continuation())?,
            })
        })
        .transpose()?;
    let mut next = request.clone();
    next.continuation = Some(DocumentReadContinuationInput {
        read_basis_digest: resolved.read_basis_digest.as_str().to_owned(),
        next_item_index: u64::try_from(next_item_index)
            .map_err(|_| invalid_document_read_continuation())?,
        body,
    });
    let request = ContinuationRequest::document_read(&next).map_err(concise_document_read_error)?;
    ContinuationLine::new(&request, ResponseByteBudget::maximum())
        .map(Some)
        .map_err(concise_document_read_error)
}

fn render_document_body_chunk(
    request: &DocumentReadInput,
    resolved: &ResolvedDocumentRead,
    index: usize,
    start: usize,
) -> Result<String, ToolError> {
    let ResolvedDocumentReadRow::Section {
        source_token,
        locator,
        heading,
        body,
        ..
    } = &resolved.rows[index]
    else {
        return Err(invalid_document_read_continuation());
    };
    let mut ends = body[start..]
        .char_indices()
        .skip(1)
        .map(|(offset, _)| start + offset)
        .collect::<Vec<_>>();
    if ends.last().copied() != Some(body.len()) {
        ends.push(body.len());
    }
    let mut low = 0_usize;
    let mut high = ends.len();
    let mut best = None;
    while low < high {
        let middle = low + (high - low) / 2;
        let end = ends[middle];
        let frame = BodyFrame::new(source_token, locator, heading, body, start, end)
            .map_err(concise_document_read_error)?;
        let (next_index, next_offset) = if end < body.len() {
            (index, Some(end))
        } else {
            (index + 1, None)
        };
        let continuation =
            document_read_continuation_line(request, resolved, next_index, next_offset)?;
        let mut candidate = ConciseOutputBuilder::new(ResponseByteBudget::maximum());
        match candidate.try_push(frame.as_str(), continuation) {
            Ok(true) => {
                best = Some(candidate.finish());
                low = middle + 1;
            }
            Ok(false) | Err(ConciseOutputError::ResponseTooLarge) => high = middle,
            Err(error) => return Err(concise_document_read_error(error)),
        }
    }
    best.ok_or_else(|| concise_document_read_error(ConciseOutputError::ResponseTooLarge))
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

    #[cfg(test)]
    pub(super) async fn edit(
        &self,
        workspace_key: &str,
        request: CoordinatorEditRequest,
    ) -> Result<CoordinatorEditResult, ToolError> {
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        self.edit_resolved(
            &workspace_id,
            path,
            request,
            false,
            &RequestCancellation::pending(),
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn edit_in_workspace(
        &self,
        workspace_id: &WorkspaceId,
        request: CoordinatorEditRequest,
    ) -> Result<CoordinatorEditResult, ToolError> {
        let path = parse_path(&request.path)?;
        self.require_project_registered(workspace_id, &path).await?;
        self.edit_resolved(
            workspace_id,
            path,
            request,
            false,
            &RequestCancellation::pending(),
        )
        .await
    }

    pub(super) async fn edit_in_workspace_under_planning_transition(
        &self,
        workspace_id: &WorkspaceId,
        request: CoordinatorEditRequest,
        cancellation: &RequestCancellation,
    ) -> Result<CoordinatorEditResult, ToolError> {
        let path = parse_path(&request.path)?;
        cancellation
            .wait_for(self.require_project_registered(workspace_id, &path))
            .await
            .map_err(|error| planning_edit_cancelled(error, &path))??;
        self.edit_resolved(workspace_id, path, request, true, cancellation)
            .await
    }

    async fn edit_resolved(
        &self,
        workspace_id: &WorkspaceId,
        path: HierarchyPath,
        request: CoordinatorEditRequest,
        planning_transition_held: bool,
        cancellation: &RequestCancellation,
    ) -> Result<CoordinatorEditResult, ToolError> {
        if !request.sequence_operations.is_empty() && !request.dependency_operations.is_empty() {
            return Err(invalid(
                "dependency operations are inapplicable when sequence operations are present",
            ));
        }
        let request_bytes = serde_json::to_vec(&request).map_err(tool_error)?;
        if !request.sequence_operations.is_empty() && request_bytes.len() > 1_048_576 {
            return Err(super::mcp::sequence_edit_error(
                super::lifecycle::LifecycleError::Sequence(
                    super::sequence::SequenceModelError::RequestTooLarge {
                        maximum: 1_048_576,
                        observed: request_bytes.len(),
                    },
                ),
                &path,
            ));
        }
        let CoordinatorEditRequest {
            path: _,
            planning_session: _,
            expected_generation,
            document_operations,
            dependency_operations,
            sequence_operations,
            expected_workspace_cursor,
        } = request;
        if document_operations.is_empty()
            && dependency_operations.is_empty()
            && sequence_operations.is_empty()
        {
            return Err(invalid("edit batch is empty"));
        }
        if sequence_operations.is_empty() && expected_workspace_cursor.is_some() {
            return Err(invalid(
                "expected_workspace_cursor is forbidden without sequence operations",
            ));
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
            let core_cursor = cancellation
                .wait_for(self.store.core_workspace_cursor(workspace_id))
                .await
                .map_err(|error| planning_edit_cancelled(error, &path))?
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
        if !sequence_operations.is_empty() {
            let sequence_edits = AuthoredSequenceEdits::new(sequence_operations)
                .and_then(|edits| edits.normalize(&path))
                .map_err(invalid)?;
            let result = if planning_transition_held {
                self.store
                    .edit_sequence_under_planning_transition(
                        workspace_id,
                        &path,
                        expected_generation,
                        expected_workspace_cursor,
                        sequence_edits,
                        document_command.as_ref(),
                        additions,
                        removals,
                        cancellation,
                    )
                    .await
            } else {
                self.store
                    .edit_sequence(
                        workspace_id,
                        &path,
                        expected_generation,
                        expected_workspace_cursor,
                        sequence_edits,
                        document_command.as_ref(),
                        additions,
                        removals,
                    )
                    .await
            };
            let result = result.map_err(|error| super::mcp::sequence_edit_error(error, &path))?;
            return Ok(result.into());
        }
        let section_receipts = if let Some(command) = document_command.as_ref() {
            let connection = self.store.database.connect().map_err(tool_error)?;
            let (_, draft) = cancellation
                .wait_for(load_document(&connection, workspace_id, &path))
                .await
                .map_err(|error| planning_edit_cancelled(error, &path))?
                .map_err(tool_error)?;
            Some(document_section_receipts(command, &path, &draft))
        } else {
            None
        };
        match (
            document_command.as_ref(),
            additions.is_empty() && removals.is_empty(),
        ) {
            (Some(command), true) => {
                if planning_transition_held {
                    self.store
                        .edit_document_under_planning_transition(command, cancellation)
                        .await
                        .map_err(|error| super::mcp::planning_document_edit_error(error, &path))?;
                } else {
                    self.store
                        .execute(command)
                        .await
                        .map_err(super::mcp::command_error)?;
                }
            }
            (Some(command), false) => {
                let result = if planning_transition_held {
                    self.store
                        .edit_document_and_action_dependencies_under_planning_transition(
                            workspace_id,
                            command,
                            &path,
                            expected_generation,
                            additions,
                            removals,
                            cancellation,
                        )
                        .await
                } else {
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
                };
                result.map_err(|error| dependency_edit_error(error, &path))?;
            }
            (None, false) => {
                let result = if planning_transition_held {
                    self.store
                        .edit_action_dependencies_under_planning_transition(
                            workspace_id,
                            &path,
                            expected_generation,
                            additions,
                            removals,
                            cancellation,
                        )
                        .await
                } else {
                    self.store
                        .edit_action_dependencies(
                            workspace_id,
                            &path,
                            expected_generation,
                            additions,
                            removals,
                        )
                        .await
                };
                result.map_err(|error| dependency_edit_error(error, &path))?;
            }
            (None, true) => unreachable!("empty edit batch rejected before normalization"),
        }
        let section_receipts = section_receipts
            .transpose()
            .map_err(|error| super::mcp::command_error(error.into()))?
            .unwrap_or_default();
        let cursor = self
            .store
            .workspace_cursor(workspace_id)
            .await
            .map_err(tool_error)?;
        Ok(DocumentEditResult {
            result: OperationResult {
                path: path.to_string(),
                operation: "coordinator_edit".into(),
                workspace_cursor: cursor,
                context_digest: None,
                detail: "typed edit applied".into(),
                review_report: None,
                publication_preparation: None,
            },
            section_receipts,
        }
        .into())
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
        let selected_revision = revision_path.clone();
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
        if let Some(revision_path) = selected_revision.as_ref() {
            let connection = self.store.database.connect().map_err(tool_error)?;
            view.sequence_candidate = super::sequence_storage::revision_candidate_view(
                &connection,
                &workspace_id,
                revision_path,
            )
            .await
            .map_err(tool_error)?;
        }
        view.planning = Some(
            self.store
                .planning_readback(&workspace_id, &document_path)
                .await
                .map_err(tool_error)?,
        );
        Ok(view)
    }

    pub(super) async fn read_document_concise(
        &self,
        workspace_key: &str,
        request: DocumentReadInput,
    ) -> Result<DocumentReadView, ToolError> {
        let anchor = document_read_anchor(&request)?;
        let workspace_id = self.resolve_workspace(workspace_key, &anchor).await?;
        let normalized = normalize_document_read(request, workspace_id)?;
        let resolved = self
            .store
            .read_document_selection(&normalized.closed)
            .await
            .map_err(document_read_error)?;
        let concise = render_document_read(&normalized, &resolved)?;
        Ok(DocumentReadView { concise })
    }

    #[cfg(test)]
    pub(super) async fn publish_revision(
        &self,
        workspace_key: &str,
        request: PublishDocumentRevision,
    ) -> Result<DocumentRevisionPublishResult, ToolError> {
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        self.publish_revision_resolved(&workspace_id, path, request.expected_generation)
            .await
    }

    pub(super) async fn publish_revision_in_workspace(
        &self,
        workspace_id: &WorkspaceId,
        request: PublishDocumentRevision,
    ) -> Result<DocumentRevisionPublishResult, ToolError> {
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
    ) -> Result<DocumentRevisionPublishResult, ToolError> {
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
        let command_result = self
            .store
            .execute(&command)
            .await
            .map_err(super::mcp::command_error)?;
        let revision_path = self
            .store
            .published_revision_for_result(&command_result)
            .await
            .map_err(tool_error)?;
        let cursor = self
            .store
            .workspace_cursor(workspace_id)
            .await
            .map_err(tool_error)?;
        Ok(DocumentRevisionPublishResult {
            result: OperationResult {
                path: path.to_string(),
                operation: "document_revision".into(),
                workspace_cursor: cursor,
                context_digest: None,
                detail: "accepted".into(),
                review_report: None,
                publication_preparation: None,
            },
            revision_path: revision_path.to_string(),
        })
    }

    pub(super) async fn search(
        &self,
        workspace_key: &str,
        request: DocumentSearchInput,
    ) -> Result<DocumentSearchView, ToolError> {
        let scope = parse_path(&request.scope)?;
        let workspace_id = self.resolve_workspace(workspace_key, &scope).await?;
        let (normalized, search, limit, request_digest) =
            normalize_document_search(request, workspace_id, scope)?;
        let result = self
            .store
            .search_document_page(&search)
            .await
            .map_err(document_search_error)?;
        let mut output =
            super::concise_output::ConciseOutputBuilder::new(ResponseByteBudget::maximum());
        for (index, matched) in result.matches.iter().take(limit).enumerate() {
            let more = index + 1 < result.matches.len();
            let continuation = more
                .then(|| {
                    let mut next = normalized.clone();
                    next.continuation = Some(super::role::DocumentSearchContinuationInput {
                        request_digest: request_digest.as_str().to_owned(),
                        basis_digest: result.basis_digest.as_str().to_owned(),
                        after: matched.position(),
                    });
                    let request = ContinuationRequest::document_search(&next)?;
                    ContinuationLine::new(&request, ResponseByteBudget::maximum())
                })
                .transpose()
                .map_err(concise_search_error)?;
            if !output
                .try_push(&matched.row(), continuation)
                .map_err(concise_search_error)?
            {
                break;
            }
        }
        Ok(DocumentSearchView {
            concise: output.finish(),
        })
    }

    pub(super) async fn search_dashboard(
        &self,
        workspace_key: &str,
        path: String,
        query: String,
    ) -> Result<DashboardDocumentSearchView, ToolError> {
        let path = parse_path(&path)?;
        let workspace_id = self.resolve_workspace(workspace_key, &path).await?;
        let search = DocumentSearchRequest::new(workspace_id, path, query, 50, 512, true)
            .map_err(tool_error)?;
        let result = self
            .store
            .search_documents(&search)
            .await
            .map_err(tool_error)?;
        Ok(DashboardDocumentSearchView {
            matches: result
                .matches()
                .iter()
                .map(|entry| DashboardDocumentSearchMatchView {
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
    ) -> Result<CoordinatorStatusResult, ToolError> {
        let request_bytes = serde_json::to_vec(&request).map_err(tool_error)?.len();
        if request_bytes > super::role::control_contract::MAX_PUBLIC_PAYLOAD_BYTES {
            return Err(status_failure(
                "request_too_large",
                format!("status request is {request_bytes} bytes; maximum is one MiB"),
                false,
                None,
                None,
            ));
        }
        match request {
            CoordinatorStatusRequest::Workspace(WorkspaceStatusRequest { .. }) => {
                let canonical_repository = canonical_repository.ok_or_else(|| {
                    invalid("workspace discovery requires canonical caller repository metadata")
                })?;
                let provenance_key =
                    WorkspaceProvenanceKey::parse(workspace_key.to_owned()).map_err(invalid)?;
                let canonical_repository =
                    CanonicalRepositoryRoot::normalize(canonical_repository.to_owned())
                        .map_err(invalid)?;
                let status = self
                    .store
                    .caller_workspace_status(&provenance_key, &canonical_repository)
                    .await
                    .map_err(|error| concern_status_lifecycle_error(error, None))?;
                let concise = super::read_output::render_workspace_status(&status.workspace)
                    .map_err(|error| status_concise_error(error, None))?;
                Ok(CoordinatorStatusResult::Workspace(concise))
            }
            CoordinatorStatusRequest::Scope(ScopeStatusRequest { path, .. }) => {
                let (workspace_id, path) = self
                    .status_scope(workspace_key, canonical_repository, &path)
                    .await?;
                let scope = self
                    .store
                    .concern_scope_status(&workspace_id, &path)
                    .await
                    .map_err(|error| concern_status_lifecycle_error(error, Some(&path)))?;
                let concise = super::read_output::render_scope_status(&scope)
                    .map_err(|error| status_concise_error(error, Some(&path)))?;
                Ok(CoordinatorStatusResult::Scope(concise))
            }
            CoordinatorStatusRequest::ReviewRecords(ReviewRecordsStatusRequest {
                path,
                page,
                ..
            }) => {
                let (workspace_id, path) = self
                    .status_scope(workspace_key, canonical_repository, &path)
                    .await?;
                let page = page.unwrap_or_default();
                let legacy_page = ReviewPageInput {
                    review_cursor: page.review_cursor,
                    finding_after: page.finding_after.clone(),
                    evidence_after: page.evidence_after.clone(),
                    limit: page.limit,
                };
                let capture = super::review_status::read_review_status(
                    &self.store.database,
                    &workspace_id,
                    &path,
                    legacy_page,
                )
                .await
                .map_err(|error| review_status_tool_error(error, &path))?;
                let concise =
                    super::read_output::render_review_status(&path.to_string(), &capture, &page)
                        .map_err(|error| status_concise_error(error, Some(&path)))?;
                Ok(CoordinatorStatusResult::ReviewRecords(concise))
            }
            CoordinatorStatusRequest::Recovery(RecoveryStatusRequest { path, page, .. }) => {
                let (workspace_id, path) = self
                    .status_scope(workspace_key, canonical_repository, &path)
                    .await?;
                let result = read_recovery_status(
                    &self.store.database,
                    &workspace_id,
                    &path,
                    page.unwrap_or_default(),
                )
                .await
                .map_err(|error| recovery_status_tool_error(error, &path))?;
                let bytes = serde_json::to_vec(&result).map_err(tool_error)?.len();
                if bytes > super::role::control_contract::MAX_PUBLIC_PAYLOAD_BYTES {
                    return Err(status_failure(
                        "response_too_large",
                        format!("recovery status result is {bytes} bytes; maximum is one MiB"),
                        false,
                        Some(&path),
                        None,
                    ));
                }
                Ok(CoordinatorStatusResult::Recovery(result))
            }
        }
    }

    async fn status_scope(
        &self,
        workspace_key: &str,
        canonical_repository: Option<&str>,
        raw_path: &str,
    ) -> Result<(WorkspaceId, HierarchyPath), ToolError> {
        let path = parse_path(raw_path)?;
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
        Ok((workspace_id.clone(), path))
    }

    pub(super) async fn dashboard_status(
        &self,
        workspace_key: &str,
        raw_path: &str,
    ) -> Result<StatusView, ToolError> {
        let path = parse_path(raw_path)?;
        let runtime = self
            .store
            .workspace_for_key(workspace_key)
            .await
            .map_err(lifecycle_error)?
            .ok_or_else(|| invalid("workspace is not registered"))?;
        let workspace_id = runtime.workspace_id();
        self.require_project_registered(workspace_id, &path).await?;
        self.store
            .lifecycle_status_with_review_page(workspace_id, &path, ReviewPageInput::default())
            .await
            .map_err(|error| status_error(error, &path))
    }

    pub(super) async fn git_evidence(
        &self,
        canonical_repository: &str,
        request: GitEvidenceRequest,
    ) -> Result<GitEvidenceReadView, ToolError> {
        let path = parse_path(&request.path)?;
        let limit = usize::try_from(request.limit.unwrap_or(32))
            .map_err(|_| invalid("Git evidence limit is too large"))?;
        if !(1..=128).contains(&limit) {
            return Err(invalid("Git evidence limit must be in 1..=128"));
        }
        let span_ids = request
            .continuation
            .as_ref()
            .map(|continuation| continuation.span_ids.as_slice());
        let runtime = self
            .store
            .workspace_for_repository(canonical_repository)
            .await
            .map_err(lifecycle_error)?
            .ok_or_else(|| invalid("workspace is not registered"))?;
        let workspace_id = runtime.workspace_id();
        self.require_project_registered(workspace_id, &path).await?;
        let (evidence, captured_span_ids) = self
            .store
            .selected_git_evidence(workspace_id, &path, request.aggregation, span_ids)
            .await
            .map_err(tool_error)?;
        let snapshot_digest = ContentDigest::parse(super::sha256::digest_hex(
            &serde_json::to_vec(&(path.to_string(), request.aggregation, &evidence))
                .map_err(tool_error)?,
        ))
        .map_err(tool_error)?;
        let start = request
            .continuation
            .as_ref()
            .map_or(0, |continuation| continuation.next_commit_index as usize);
        if let Some(continuation) = &request.continuation
            && (continuation.snapshot_digest != snapshot_digest.as_str()
                || continuation.span_ids != captured_span_ids
                || start > evidence.commits.len())
        {
            return Err(git_evidence_failure(
                "stale_generation",
                "captured Git evidence continuation is stale",
                true,
            ));
        }
        let concise = render_git_evidence_page(
            &request,
            &evidence,
            &captured_span_ids,
            &snapshot_digest,
            start,
            limit,
        )?;
        Ok(GitEvidenceReadView { concise })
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

pub(super) fn document_section_receipts(
    command: &NormalizedCommand,
    path: &HierarchyPath,
    draft: &DocumentDraft,
) -> Result<Vec<DocumentSectionReceipt>, super::document::DocumentError> {
    match command {
        NormalizedCommand::EditDocument(command) => {
            let (candidate, affected_sections) = draft.edited_with_effects(command.batch(), 0)?;
            Ok(affected_sections
                .into_iter()
                .map(|section_id| DocumentSectionReceipt {
                    path: path.to_string(),
                    section_id: section_id.to_string(),
                    generation: candidate.generation(),
                })
                .collect())
        }
        _ => Ok(Vec::new()),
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

fn planning_edit_cancelled(error: RequestCancelled, path: &HierarchyPath) -> ToolError {
    super::mcp::request_cancelled_error(error, path)
}
