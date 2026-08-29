use super::transaction_boundary::StoreSql as _;

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

use serde::Serialize;
use turso::Value;

use super::sha256;

use super::{
    concise_output::{AsciiJsonString, DigestToken, LocatorToken, SourceToken},
    document::{
        ClosedDocumentReadLocator, ClosedDocumentReadRequest, ClosedDocumentReadSelection,
        ClosedDocumentReadSource, DocumentRead, ResolvedDocumentRead, ResolvedDocumentReadRow,
        RevisionSnapshot, SectionSnapshot, truncate_utf8,
    },
    domain::{
        ContentDigest, ContextDigest, DocumentId, DocumentRevisionId, PlanningSnapshotId,
        SectionId, Title, WorkspaceId,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    planning_store::{load_document, load_revision_by_path},
    role::{
        DocumentSearchArchivedInput, DocumentSearchFieldInput, DocumentSearchPositionInput,
        DocumentSourceInput, SectionKindInput,
    },
    store::{CoordinationStore, CoordinationStoreError},
};

#[cfg(test)]
use super::{
    document::{SectionRead, display_numbers},
    domain::FindingId,
};

pub(super) const MAX_SEARCH_RESULTS: usize = 128;
pub(super) const MAX_SEARCH_QUERY_BYTES: usize = 256;
pub(super) const MAX_SEARCH_EXCERPT_BYTES: usize = 512;
const MAX_SEARCH_CANDIDATES: usize = 4_096;
const MAX_SEARCH_CANDIDATE_IDENTITY_BYTES: usize = 512 * 1024;
const MAX_SEARCH_PAYLOAD_BYTES: usize = 1024 * 1024;
const MAX_SEARCH_SCANNED_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ClosedDocumentSearchBasis {
    Assignment {
        path: HierarchyPath,
        generation: u64,
        context_digest: ContextDigest,
    },
    Accepted {
        project_path: HierarchyPath,
        snapshot_id: PlanningSnapshotId,
        snapshot_digest: ContentDigest,
    },
    Candidate {
        project_path: HierarchyPath,
        snapshot_id: PlanningSnapshotId,
        snapshot_digest: ContentDigest,
    },
    Drafts {
        scope: HierarchyPath,
    },
    ExplicitRevisions {
        revision_paths: Vec<RevisionPath>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClosedDocumentSearchRequest {
    pub(super) workspace_id: WorkspaceId,
    pub(super) basis: ClosedDocumentSearchBasis,
    pub(super) scope: HierarchyPath,
    pub(super) query: String,
    pub(super) fields: BTreeSet<DocumentSearchFieldInput>,
    pub(super) section_kinds: Option<BTreeSet<SectionKindInput>>,
    pub(super) archived: DocumentSearchArchivedInput,
    pub(super) continuation_basis_digest: Option<ContentDigest>,
    pub(super) after: Option<DocumentSearchPositionInput>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClosedDocumentSearchMatch {
    pub(super) rank: u8,
    pub(super) source: DocumentSourceInput,
    pub(super) source_token: String,
    pub(super) locator: String,
    pub(super) excerpt: String,
    entity_path: HierarchyPath,
    revision_path: Option<RevisionPath>,
    section_order: usize,
}

impl ClosedDocumentSearchMatch {
    pub(super) fn position(&self) -> DocumentSearchPositionInput {
        DocumentSearchPositionInput {
            rank: self.rank,
            source: self.source.clone(),
            locator: self.locator.clone(),
        }
    }

    pub(super) fn row(&self) -> String {
        format!(
            "{} {} {}\n",
            self.source_token,
            self.locator,
            AsciiJsonString::new(&self.excerpt)
        )
    }

    fn ordering_key(&self) -> (u8, &HierarchyPath, Option<&RevisionPath>, usize, &str) {
        (
            self.rank,
            &self.entity_path,
            self.revision_path.as_ref(),
            self.section_order,
            &self.locator,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClosedDocumentSearchResult {
    pub(super) basis_digest: ContentDigest,
    pub(super) matches: Vec<ClosedDocumentSearchMatch>,
}

fn ascii_lowercase(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_uppercase() {
                character.to_ascii_lowercase()
            } else {
                character
            }
        })
        .collect()
}

fn literal_search_pattern(normalized_query: &str) -> String {
    let escaped_backslashes = normalized_query.replace('\\', "\\\\");
    let escaped_metacharacters = escaped_backslashes.replace('%', "\\%").replace('_', "\\_");
    format!("%{escaped_metacharacters}%")
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg(test)]
pub(super) enum SectionDocumentSelector {
    Draft(HierarchyPath),
    Revision(RevisionPath),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg(test)]
pub(super) struct SectionReadRequest {
    workspace_id: WorkspaceId,
    document: SectionDocumentSelector,
    section_id: SectionId,
    body_limit: usize,
}

#[cfg(test)]
impl SectionReadRequest {
    pub(super) fn new(
        workspace_id: WorkspaceId,
        document: SectionDocumentSelector,
        section_id: SectionId,
        body_limit: usize,
    ) -> Result<Self, CoordinationStoreError> {
        if body_limit == 0 || body_limit > super::document::MAX_BODY_READ_BYTES {
            return Err(CoordinationStoreError::InvalidSearchBound("body_limit"));
        }
        Ok(Self {
            workspace_id,
            document,
            section_id,
            body_limit,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DocumentSearchRequest {
    workspace_id: WorkspaceId,
    scope: HierarchyPath,
    query: String,
    limit: usize,
    excerpt_bytes: usize,
    include_revisions: bool,
}

impl DocumentSearchRequest {
    pub(super) fn new(
        workspace_id: WorkspaceId,
        scope: HierarchyPath,
        query: impl Into<String>,
        limit: usize,
        excerpt_bytes: usize,
        include_revisions: bool,
    ) -> Result<Self, CoordinationStoreError> {
        let query = query.into().trim().to_owned();
        if query.is_empty() || query.len() > MAX_SEARCH_QUERY_BYTES {
            return Err(CoordinationStoreError::InvalidSearchBound("query"));
        }
        if limit == 0 || limit > MAX_SEARCH_RESULTS {
            return Err(CoordinationStoreError::InvalidSearchBound("limit"));
        }
        if excerpt_bytes == 0 || excerpt_bytes > MAX_SEARCH_EXCERPT_BYTES {
            return Err(CoordinationStoreError::InvalidSearchBound("excerpt_bytes"));
        }
        Ok(Self {
            workspace_id,
            scope,
            query,
            limit,
            excerpt_bytes,
            include_revisions,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct DocumentSearchMatch {
    entity_path: HierarchyPath,
    revision_path: Option<RevisionPath>,
    section_id: SectionId,
    heading: Title,
    excerpt: String,
}

impl DocumentSearchMatch {
    pub(super) const fn entity_path(&self) -> &HierarchyPath {
        &self.entity_path
    }

    pub(super) const fn revision_path(&self) -> Option<&RevisionPath> {
        self.revision_path.as_ref()
    }

    pub(super) const fn section_id(&self) -> &SectionId {
        &self.section_id
    }

    pub(super) const fn heading(&self) -> &Title {
        &self.heading
    }

    pub(super) fn excerpt(&self) -> &str {
        &self.excerpt
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct DocumentSearchResult {
    matches: Vec<DocumentSearchMatch>,
    truncated: bool,
}

#[derive(Debug)]
struct SearchCandidate {
    entity_path: HierarchyPath,
    revision_path: Option<RevisionPath>,
    section_id: SectionId,
    heading_matches: bool,
    body_matches: bool,
    heading_bytes: usize,
    body_bytes: usize,
}

impl DocumentSearchResult {
    pub(super) fn matches(&self) -> &[DocumentSearchMatch] {
        &self.matches
    }

    pub(super) const fn truncated(&self) -> bool {
        self.truncated
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg(test)]
pub(super) struct FindingRead {
    finding_id: FindingId,
    snapshot_id: PlanningSnapshotId,
    revision_id: DocumentRevisionId,
    section_id: SectionId,
    current: bool,
}

#[cfg(test)]
impl FindingRead {
    pub(super) const fn finding_id(&self) -> &FindingId {
        &self.finding_id
    }

    pub(super) const fn current(&self) -> bool {
        self.current
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg(test)]
pub(super) struct SnapshotRead {
    snapshot_id: PlanningSnapshotId,
    scope: HierarchyPath,
    digest: ContentDigest,
    revisions: Vec<(HierarchyPath, RevisionPath)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ValidatedProjectSnapshotRead {
    scope: HierarchyPath,
    digest: ContentDigest,
    revisions: Vec<RevisionSnapshot>,
}

impl ValidatedProjectSnapshotRead {
    pub(super) fn from_validated_parts(
        scope: HierarchyPath,
        digest: ContentDigest,
        revisions: Vec<RevisionSnapshot>,
    ) -> Self {
        Self {
            scope,
            digest,
            revisions,
        }
    }

    pub(super) const fn scope(&self) -> &HierarchyPath {
        &self.scope
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }

    pub(super) fn revisions(&self) -> &[RevisionSnapshot] {
        &self.revisions
    }
}

#[cfg(test)]
impl SnapshotRead {
    pub(super) const fn snapshot_id(&self) -> &PlanningSnapshotId {
        &self.snapshot_id
    }

    pub(super) fn revisions(&self) -> &[(HierarchyPath, RevisionPath)] {
        &self.revisions
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }
}

#[derive(Clone, Copy)]
enum ProjectSnapshotBasis {
    Accepted,
    #[cfg(test)]
    LatestPublished,
}

impl CoordinationStore {
    pub(super) async fn resolve_project_snapshot(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<ValidatedProjectSnapshotRead, CoordinationStoreError> {
        self.resolve_project_snapshot_with_basis(
            workspace_id,
            scope,
            ProjectSnapshotBasis::Accepted,
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn resolve_latest_project_snapshot(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<ValidatedProjectSnapshotRead, CoordinationStoreError> {
        self.resolve_project_snapshot_with_basis(
            workspace_id,
            scope,
            ProjectSnapshotBasis::LatestPublished,
        )
        .await
    }

    async fn resolve_project_snapshot_with_basis(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
        basis: ProjectSnapshotBasis,
    ) -> Result<ValidatedProjectSnapshotRead, CoordinationStoreError> {
        if scope.kind() != EntityKind::Project {
            return Err(CoordinationStoreError::ProjectSnapshotRequired(
                scope.clone(),
            ));
        }

        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let (snapshot_id, observed_snapshot_digest) =
            snapshot_header(&transaction, workspace_id, scope, basis).await?;
        let selected = snapshot_revisions(&transaction, workspace_id, &snapshot_id).await?;
        let selected_paths = selected.keys().cloned().collect::<BTreeSet<_>>();
        let require_latest_revision = match basis {
            ProjectSnapshotBasis::Accepted => {
                validate_active_hierarchy(scope, &selected_paths, &selected_paths)?;
                false
            }
            #[cfg(test)]
            ProjectSnapshotBasis::LatestPublished => {
                let (all_paths, required_paths) =
                    scoped_entity_paths(&transaction, workspace_id, scope).await?;
                validate_active_hierarchy(scope, &all_paths, &required_paths)?;
                if selected_paths != required_paths {
                    return Err(CoordinationStoreError::IncompleteSnapshot {
                        required: required_paths.into_iter().collect(),
                        selected: selected_paths.into_iter().collect(),
                    });
                }
                true
            }
        };

        let (revisions, mut digest_selections) = validate_selected_revisions(
            &transaction,
            workspace_id,
            selected,
            require_latest_revision,
        )
        .await?;
        let expected_snapshot_digest = snapshot_digest(scope, &mut digest_selections);
        if expected_snapshot_digest != observed_snapshot_digest {
            return Err(CoordinationStoreError::SnapshotDigestMismatch {
                expected: expected_snapshot_digest,
                observed: observed_snapshot_digest,
            });
        }
        transaction.commit().await?;

        Ok(ValidatedProjectSnapshotRead {
            scope: scope.clone(),
            digest: expected_snapshot_digest,
            revisions,
        })
    }

    #[cfg(test)]
    pub(super) async fn read_section(
        &self,
        request: &SectionReadRequest,
    ) -> Result<SectionRead, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let sections = match &request.document {
            SectionDocumentSelector::Draft(path) => {
                load_document(&connection, &request.workspace_id, path)
                    .await?
                    .1
                    .sections()
                    .to_vec()
            }
            SectionDocumentSelector::Revision(path) => {
                load_revision_by_path(&connection, &request.workspace_id, path)
                    .await?
                    .sections
            }
        };
        let numbers = display_numbers(&sections)?;
        let section = sections
            .iter()
            .find(|section| section.section_id() == &request.section_id)
            .ok_or_else(|| {
                CoordinationStoreError::Document(super::document::DocumentError::UnknownSection(
                    request.section_id.clone(),
                ))
            })?;
        SectionRead::from_snapshot(
            section,
            numbers.get(&request.section_id).cloned(),
            request.body_limit,
        )
        .map_err(CoordinationStoreError::Document)
    }

    pub(super) async fn read_document(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        offset: usize,
        limit: usize,
        body_limit: usize,
    ) -> Result<DocumentRead, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let (_, draft) = load_document(&connection, workspace_id, path).await?;
        DocumentRead::from_draft(path.clone(), &draft, offset, limit, body_limit)
            .map_err(CoordinationStoreError::Document)
    }

    pub(super) async fn read_revision(
        &self,
        workspace_id: &WorkspaceId,
        path: &RevisionPath,
        offset: usize,
        limit: usize,
        body_limit: usize,
    ) -> Result<DocumentRead, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let revision = load_revision_by_path(&connection, workspace_id, path).await?;
        DocumentRead::from_revision(&revision, offset, limit, body_limit)
            .map_err(CoordinationStoreError::Document)
    }

    pub(super) async fn read_document_selection(
        &self,
        request: &ClosedDocumentReadRequest,
    ) -> Result<ResolvedDocumentRead, CoordinationStoreError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let mut sources = std::collections::BTreeMap::new();
        let ordered_sources = match &request.selection {
            ClosedDocumentReadSelection::Outline(source) => vec![source],
            ClosedDocumentReadSelection::Sections(items) => {
                items.iter().map(|item| &item.source).collect()
            }
        };
        for source in &ordered_sources {
            let key = source.token()?.as_str().to_owned();
            if let std::collections::btree_map::Entry::Vacant(entry) = sources.entry(key) {
                let resolved =
                    resolve_document_read_source(&transaction, &request.workspace_id, source)
                        .await?;
                entry.insert(resolved);
            }
        }

        let read_basis_digest =
            document_read_basis_digest(&request.first_page_digest, &ordered_sources, &sources)?;
        let rows = match &request.selection {
            ClosedDocumentReadSelection::Outline(source) => {
                let key = source.token()?.as_str().to_owned();
                outline_rows(
                    source,
                    request.archived,
                    sources.get(&key).ok_or_else(|| {
                        CoordinationStoreError::CorruptPlanningData(
                            "resolved document outline source disappeared".into(),
                        )
                    })?,
                )?
            }
            ClosedDocumentReadSelection::Sections(items) => {
                let mut rows = Vec::with_capacity(items.len());
                for item in items {
                    let key = item.source.token()?.as_str().to_owned();
                    rows.push(section_body_row(
                        &item.source,
                        &item.locator,
                        request.archived,
                        sources.get(&key).ok_or_else(|| {
                            CoordinationStoreError::CorruptPlanningData(
                                "resolved document section source disappeared".into(),
                            )
                        })?,
                    )?);
                }
                rows
            }
        };
        transaction.commit().await?;
        Ok(ResolvedDocumentRead {
            read_basis_digest,
            rows,
        })
    }

    pub(super) async fn search_document_page(
        &self,
        request: &ClosedDocumentSearchRequest,
    ) -> Result<ClosedDocumentSearchResult, CoordinationStoreError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let (basis_digest, sources) = resolve_closed_search_basis(&transaction, request).await?;
        if request
            .continuation_basis_digest
            .as_ref()
            .is_some_and(|digest| digest != &basis_digest)
        {
            return Err(match &request.basis {
                ClosedDocumentSearchBasis::Drafts { .. } => {
                    CoordinationStoreError::SearchBasisStale
                }
                _ => CoordinationStoreError::InvalidSearchContinuation,
            });
        }

        let normalized_query = ascii_lowercase(&request.query);
        let mut candidate_count = 0_usize;
        let mut identity_bytes = 0_usize;
        let mut selected_bytes = 0_usize;
        let mut matches = Vec::new();
        for source in sources.iter().filter(|source| {
            source.entity_path() == &request.scope
                || source.entity_path().is_descendant_of(&request.scope)
        }) {
            scan_closed_source(
                request,
                source,
                &basis_digest,
                &normalized_query,
                &mut candidate_count,
                &mut identity_bytes,
                &mut selected_bytes,
                &mut matches,
            )?;
        }
        matches.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));

        if let Some(after) = &request.after {
            let index = matches
                .iter()
                .position(|candidate| position_matches(candidate, after))
                .ok_or(CoordinationStoreError::InvalidSearchContinuation)?;
            matches.drain(..=index);
        }
        transaction.commit().await?;
        Ok(ClosedDocumentSearchResult {
            basis_digest,
            matches,
        })
    }

    pub(super) async fn search_documents(
        &self,
        request: &DocumentSearchRequest,
    ) -> Result<DocumentSearchResult, CoordinationStoreError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let normalized_query = ascii_lowercase(&request.query);
        let pattern = literal_search_pattern(&normalized_query);
        let mut aggregate_rows = transaction
            .sql_query(
                "SELECT COUNT(*),
                        COALESCE(SUM(
                            length(CAST(entity_path AS BLOB))
                            + length(CAST(section_id AS BLOB))
                            + CASE
                                WHEN revision_path IS NULL THEN 0
                                ELSE length(CAST(revision_path AS BLOB))
                              END
                        ), 0)
                 FROM (
                     SELECT entity.canonical_path AS entity_path,
                            NULL AS revision_path,
                            section.section_id AS section_id
                     FROM coordination_document_sections section
                     JOIN coordination_document_projection document
                       ON document.workspace_id = section.workspace_id
                      AND document.document_id = section.document_id
                     JOIN coordination_entity_projection entity
                       ON entity.workspace_id = document.workspace_id
                      AND entity.entity_id = document.entity_id
                     WHERE section.workspace_id = ?
                       AND entity.archived = 0
                       AND section.archived = 0
                       AND (entity.canonical_path = ? OR entity.canonical_path LIKE ?)
                       AND (lower(section.heading) LIKE ? ESCAPE '\\'
                            OR lower(section.body) LIKE ? ESCAPE '\\')
                     UNION ALL
                     SELECT revision.entity_path AS entity_path,
                            revision.revision_path AS revision_path,
                            section.section_id AS section_id
                     FROM coordination_revision_sections section
                     JOIN coordination_document_revisions revision
                       ON revision.revision_id = section.revision_id
                     WHERE ? = 1
                       AND revision.workspace_id = ?
                       AND section.archived = 0
                       AND (revision.entity_path = ? OR revision.entity_path LIKE ?)
                       AND (lower(section.heading) LIKE ? ESCAPE '\\'
                            OR lower(section.body) LIKE ? ESCAPE '\\')
                 )",
                search_parameters(request, &pattern),
            )
            .await?;
        let aggregate = aggregate_rows.next().await?.ok_or_else(|| {
            CoordinationStoreError::CorruptPlanningData(
                "document search aggregate returned no row".to_owned(),
            )
        })?;
        let candidate_count = stored_search_length(aggregate.get::<i64>(0)?, "candidate count")?;
        if candidate_count > MAX_SEARCH_CANDIDATES {
            return Err(CoordinationStoreError::SearchCandidateLimitExceeded);
        }
        let identity_bytes =
            stored_search_length(aggregate.get::<i64>(1)?, "candidate identity bytes")?;
        if identity_bytes > MAX_SEARCH_CANDIDATE_IDENTITY_BYTES {
            return Err(CoordinationStoreError::SearchCandidateByteLimitExceeded);
        }

        let mut candidate_rows = transaction
            .sql_query(
                "SELECT entity_path, revision_path, section_id,
                        heading_matches, body_matches, heading_bytes, body_bytes
                 FROM (
                     SELECT entity.canonical_path AS entity_path,
                            NULL AS revision_path,
                            section.section_id AS section_id,
                            lower(section.heading) LIKE ? ESCAPE '\\' AS heading_matches,
                            lower(section.body) LIKE ? ESCAPE '\\' AS body_matches,
                            length(CAST(section.heading AS BLOB)) AS heading_bytes,
                            length(CAST(section.body AS BLOB)) AS body_bytes
                     FROM coordination_document_sections section
                     JOIN coordination_document_projection document
                       ON document.workspace_id = section.workspace_id
                      AND document.document_id = section.document_id
                     JOIN coordination_entity_projection entity
                       ON entity.workspace_id = document.workspace_id
                      AND entity.entity_id = document.entity_id
                     WHERE section.workspace_id = ?
                       AND entity.archived = 0
                       AND section.archived = 0
                       AND (entity.canonical_path = ? OR entity.canonical_path LIKE ?)
                       AND (lower(section.heading) LIKE ? ESCAPE '\\'
                            OR lower(section.body) LIKE ? ESCAPE '\\')
                     UNION ALL
                     SELECT revision.entity_path AS entity_path,
                            revision.revision_path AS revision_path,
                            section.section_id AS section_id,
                            lower(section.heading) LIKE ? ESCAPE '\\' AS heading_matches,
                            lower(section.body) LIKE ? ESCAPE '\\' AS body_matches,
                            length(CAST(section.heading AS BLOB)) AS heading_bytes,
                            length(CAST(section.body AS BLOB)) AS body_bytes
                     FROM coordination_revision_sections section
                     JOIN coordination_document_revisions revision
                       ON revision.revision_id = section.revision_id
                     JOIN coordination_document_projection document
                       ON document.workspace_id = revision.workspace_id
                      AND document.document_id = revision.document_id
                     JOIN coordination_entity_projection entity
                       ON entity.workspace_id = document.workspace_id
                      AND entity.entity_id = document.entity_id
                      AND entity.canonical_path = revision.entity_path
                     JOIN coordination_document_sections mutable
                       ON mutable.workspace_id = revision.workspace_id
                      AND mutable.document_id = revision.document_id
                      AND mutable.section_id = section.section_id
                     WHERE ? = 1
                       AND revision.workspace_id = ?
                       AND section.archived = 0
                       AND (revision.entity_path = ? OR revision.entity_path LIKE ?)
                       AND (lower(section.heading) LIKE ? ESCAPE '\\'
                            OR lower(section.body) LIKE ? ESCAPE '\\')
                 )",
                search_candidate_parameters(request, &pattern),
            )
            .await?;
        let mut candidates = Vec::with_capacity(candidate_count);
        while let Some(row) = candidate_rows.next().await? {
            candidates.push(SearchCandidate {
                entity_path: HierarchyPath::parse(&row.get::<String>(0)?)
                    .map_err(super::domain::ModelError::from)?,
                revision_path: row
                    .get::<Option<String>>(1)?
                    .map(|path| RevisionPath::parse(&path))
                    .transpose()
                    .map_err(super::domain::ModelError::from)?,
                section_id: SectionId::parse(row.get::<String>(2)?)?,
                heading_matches: row.get::<i64>(3)? != 0,
                body_matches: row.get::<i64>(4)? != 0,
                heading_bytes: stored_search_length(row.get::<i64>(5)?, "heading bytes")?,
                body_bytes: stored_search_length(row.get::<i64>(6)?, "body bytes")?,
            });
        }
        if candidates.len() != candidate_count {
            return Err(CoordinationStoreError::CorruptPlanningData(format!(
                "document search aggregate counted {candidate_count} candidates but stage one returned {}",
                candidates.len()
            )));
        }
        candidates.sort_by(compare_candidate);
        let truncated = candidates.len() > request.limit;
        candidates.truncate(request.limit);

        let selected_payload_bytes = candidates.iter().try_fold(0_usize, |total, candidate| {
            total
                .checked_add(candidate.heading_bytes)
                .and_then(|total| total.checked_add(candidate.body_bytes))
                .ok_or(CoordinationStoreError::SearchPayloadByteLimitExceeded)
        })?;
        if selected_payload_bytes > MAX_SEARCH_PAYLOAD_BYTES {
            return Err(CoordinationStoreError::SearchPayloadByteLimitExceeded);
        }

        let mut matches = Vec::with_capacity(candidates.len());
        for candidate in &candidates {
            let (heading, body) =
                load_search_candidate_text(&transaction, request, candidate).await?;
            if heading.as_str().len() != candidate.heading_bytes
                || body.len() != candidate.body_bytes
            {
                return Err(CoordinationStoreError::CorruptPlanningData(
                    "document search candidate length changed during stable read".to_owned(),
                ));
            }
            let source = if candidate.heading_matches {
                heading.as_str()
            } else if candidate.body_matches {
                body.as_str()
            } else {
                return Err(CoordinationStoreError::CorruptPlanningData(
                    "document search candidate has no matching source".to_owned(),
                ));
            };
            if !ascii_lowercase(source).contains(&normalized_query) {
                return Err(CoordinationStoreError::CorruptPlanningData(
                    "document search match source disagrees with literal selection".to_owned(),
                ));
            }
            let excerpt = truncate_utf8(source, request.excerpt_bytes);
            matches.push(DocumentSearchMatch {
                entity_path: candidate.entity_path.clone(),
                revision_path: candidate.revision_path.clone(),
                section_id: candidate.section_id.clone(),
                heading,
                excerpt,
            });
        }
        transaction.commit().await?;
        Ok(DocumentSearchResult { matches, truncated })
    }

    #[cfg(test)]
    pub(super) async fn read_finding(
        &self,
        finding_id: &FindingId,
    ) -> Result<FindingRead, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT snapshot_id, revision_id, section_id, invalidated_sequence
                 FROM coordination_findings
                 WHERE finding_id = ?
                 LIMIT 1",
                vec![Value::Text(finding_id.to_string())],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| CoordinationStoreError::UnknownFinding(finding_id.clone()))?;
        Ok(FindingRead {
            finding_id: finding_id.clone(),
            snapshot_id: PlanningSnapshotId::parse(row.get::<String>(0)?)?,
            revision_id: DocumentRevisionId::parse(row.get::<String>(1)?)?,
            section_id: SectionId::parse(row.get::<String>(2)?)?,
            current: row.get::<Option<i64>>(3)?.is_none(),
        })
    }

    #[cfg(test)]
    pub(super) async fn latest_finding_for_section(
        &self,
        workspace_id: &WorkspaceId,
        section_id: &SectionId,
    ) -> Result<FindingRead, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT finding_id
                 FROM coordination_findings
                 WHERE workspace_id = ? AND section_id = ?
                 ORDER BY recorded_sequence DESC
                 LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(section_id.to_string()),
                ],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            CoordinationStoreError::CorruptPlanningData(format!(
                "no finding exists for section '{section_id}'"
            ))
        })?;
        let finding_id = FindingId::parse(row.get::<String>(0)?)?;
        self.read_finding(&finding_id).await
    }

    #[cfg(test)]
    pub(super) async fn latest_snapshot(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<SnapshotRead, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT snapshot_id, content_digest
                 FROM coordination_planning_snapshots
                 WHERE workspace_id = ? AND scope_path = ?
                 ORDER BY published_sequence DESC
                 LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(scope.to_string()),
                ],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| CoordinationStoreError::UnknownSnapshot(scope.clone()))?;
        let snapshot_id = PlanningSnapshotId::parse(row.get::<String>(0)?)?;
        let mut selection_rows = connection
            .sql_query(
                "SELECT selection.entity_path, revision.revision_path
                 FROM coordination_snapshot_revisions selection
                 JOIN coordination_document_revisions revision
                   ON revision.revision_id = selection.revision_id
                 WHERE selection.snapshot_id = ?
                 ORDER BY selection.entity_path",
                vec![Value::Text(snapshot_id.to_string())],
            )
            .await?;
        let mut revisions = Vec::new();
        while let Some(selection) = selection_rows.next().await? {
            revisions.push((
                HierarchyPath::parse(&selection.get::<String>(0)?)
                    .map_err(super::domain::ModelError::from)?,
                RevisionPath::parse(&selection.get::<String>(1)?)
                    .map_err(super::domain::ModelError::from)?,
            ));
        }
        revisions.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(SnapshotRead {
            snapshot_id,
            scope: scope.clone(),
            digest: ContentDigest::parse(row.get::<String>(1)?)?,
            revisions,
        })
    }

    #[cfg(test)]
    pub(super) async fn planning_state_bytes(&self) -> Result<Vec<u8>, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let queries = [
            (
                "entities",
                "SELECT json_array(
                            entity_id, workspace_id, kind, parent_entity_id, canonical_path,
                            numeric_code, title, archived, last_sequence
                        )
                 FROM coordination_entity_projection ORDER BY workspace_id, canonical_path",
            ),
            (
                "documents",
                "SELECT json_array(
                            document_id, workspace_id, entity_id, generation, title, last_sequence
                        )
                 FROM coordination_document_projection ORDER BY workspace_id, entity_id",
            ),
            (
                "draft_sections",
                "SELECT json_array(
                            section_id, workspace_id, document_id, parent_section_id, ordinal,
                            heading, body, section_kind, archived, last_sequence
                        )
                 FROM coordination_document_sections ORDER BY workspace_id, document_id, section_id",
            ),
            (
                "revisions",
                "SELECT json_array(
                            revision_id, workspace_id, document_id, revision_number,
                            revision_path, entity_path, title, content_digest, published_sequence
                        )
                 FROM coordination_document_revisions ORDER BY workspace_id, revision_path",
            ),
            (
                "revision_sections",
                "SELECT json_array(
                            revision_id, section_id, parent_section_id, ordinal, heading,
                            body, section_kind, archived
                        )
                 FROM coordination_revision_sections ORDER BY revision_id, section_id",
            ),
            (
                "snapshots",
                "SELECT json_array(
                            snapshot_id, workspace_id, scope_path, content_digest,
                            published_sequence
                        )
                 FROM coordination_planning_snapshots ORDER BY workspace_id, published_sequence",
            ),
            (
                "selections",
                "SELECT json_array(snapshot_id, revision_id, entity_path)
                 FROM coordination_snapshot_revisions ORDER BY snapshot_id, entity_path",
            ),
            (
                "findings",
                "SELECT json_array(
                            finding_id, workspace_id, snapshot_id, revision_id, section_id,
                            severity, summary, detail, disposition, recorded_sequence,
                            invalidated_sequence
                        )
                 FROM coordination_findings ORDER BY workspace_id, finding_id",
            ),
            (
                "bootstrap",
                "SELECT json_array(
                            packet_digest, workspace_id, project_path, normalized_packet_json,
                            published_sequence
                        )
                 FROM coordination_bootstrap_packets ORDER BY workspace_id, project_path",
            ),
        ];
        let mut state = Vec::new();
        for (tag, sql) in queries {
            let mut rows = connection.sql_query(sql, Vec::<Value>::new()).await?;
            while let Some(row) = rows.next().await? {
                state.push((tag, row.get::<String>(0)?));
            }
        }
        serde_json::to_vec(&state).map_err(CoordinationStoreError::Serialize)
    }
}

const SNAPSHOT_DIGEST_FRAME: &[u8] = b"pisct:coordination:planning-snapshot:v1";

async fn snapshot_header(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    basis: ProjectSnapshotBasis,
) -> Result<(PlanningSnapshotId, ContentDigest), CoordinationStoreError> {
    let (query, parameters) = match basis {
        ProjectSnapshotBasis::Accepted => {
            let mut planning_rows = connection
                .sql_query(
                    "SELECT accepted_snapshot_id
                     FROM coordination_project_planning_projection
                     WHERE workspace_id = ? AND project_path = ? LIMIT 1",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(scope.to_string()),
                    ],
                )
                .await?;
            let snapshot_id = planning_rows
                .next()
                .await?
                .ok_or_else(|| CoordinationStoreError::UnknownSnapshot(scope.clone()))?
                .get::<Option<String>>(0)?
                .ok_or_else(|| CoordinationStoreError::UnknownSnapshot(scope.clone()))?;
            (
                "SELECT snapshot_id, content_digest
                 FROM coordination_planning_snapshots
                 WHERE workspace_id = ? AND scope_path = ? AND snapshot_id = ?
                 LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(scope.to_string()),
                    Value::Text(snapshot_id),
                ],
            )
        }
        #[cfg(test)]
        ProjectSnapshotBasis::LatestPublished => (
            "SELECT snapshot_id, content_digest
                 FROM coordination_planning_snapshots
                 WHERE workspace_id = ? AND scope_path = ?
                 ORDER BY published_sequence DESC
                 LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(scope.to_string()),
            ],
        ),
    };
    let mut rows = connection.sql_query(query, parameters).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::UnknownSnapshot(scope.clone()))?;
    Ok((
        PlanningSnapshotId::parse(row.get::<String>(0)?)?,
        ContentDigest::parse(row.get::<String>(1)?)?,
    ))
}

async fn snapshot_revisions(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &PlanningSnapshotId,
) -> Result<BTreeMap<HierarchyPath, RevisionSnapshot>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path, selection.revision_id, revision.revision_path
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             LEFT JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
             WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?
             ORDER BY selection.entity_path COLLATE BINARY,
                      selection.revision_id COLLATE BINARY",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_string()),
            ],
        )
        .await?;
    let mut selected = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        let selected_path = HierarchyPath::parse(&row.get::<String>(0)?)
            .map_err(super::domain::ModelError::from)?;
        let selected_revision_id = DocumentRevisionId::parse(row.get::<String>(1)?)?;
        let revision_path = row
            .get::<Option<String>>(2)?
            .ok_or_else(|| CoordinationStoreError::MissingSnapshotRevision(selected_path.clone()))
            .and_then(|path| {
                RevisionPath::parse(&path)
                    .map_err(super::domain::ModelError::from)
                    .map_err(CoordinationStoreError::from)
            })?;
        let revision = load_revision_by_path(connection, workspace_id, &revision_path).await?;
        if revision.revision_id != selected_revision_id
            || revision.entity_path != selected_path
            || revision.revision_path.document() != &selected_path
        {
            return Err(CoordinationStoreError::MissingSnapshotRevision(
                selected_path,
            ));
        }
        if selected.insert(selected_path.clone(), revision).is_some() {
            return Err(CoordinationStoreError::DuplicateSnapshotEntity(
                selected_path,
            ));
        }
    }
    Ok(selected)
}

async fn validate_selected_revisions(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    selected: BTreeMap<HierarchyPath, RevisionSnapshot>,
    require_latest_revision: bool,
) -> Result<
    (
        Vec<RevisionSnapshot>,
        Vec<(HierarchyPath, RevisionPath, ContentDigest)>,
    ),
    CoordinationStoreError,
> {
    let mut revisions = Vec::with_capacity(selected.len());
    let mut digest_selections = Vec::with_capacity(selected.len());
    for (_, revision) in selected {
        if require_latest_revision {
            let mut rows = connection
                .sql_query(
                    "SELECT MAX(revision_number)
                     FROM coordination_document_revisions
                     WHERE workspace_id = ? AND document_id = ?",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(revision.document_id.to_string()),
                    ],
                )
                .await?;
            let latest = rows
                .next()
                .await?
                .and_then(|row| row.get::<Option<i64>>(0).ok().flatten())
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| {
                    CoordinationStoreError::MissingSnapshotRevision(revision.entity_path.clone())
                })?;
            if latest != revision.revision_path.revision().get() {
                return Err(CoordinationStoreError::StaleRevision(
                    revision.revision_path.clone(),
                ));
            }
        }
        let expected_digest = revision.validated_content_digest()?;
        if expected_digest != revision.content_digest {
            return Err(CoordinationStoreError::RevisionDigestMismatch {
                revision: revision.revision_path.clone(),
                expected: expected_digest,
                observed: revision.content_digest.clone(),
            });
        }
        digest_selections.push((
            revision.entity_path.clone(),
            revision.revision_path.clone(),
            revision.content_digest.clone(),
        ));
        revisions.push(revision);
    }
    revisions.sort_by(|left, right| left.entity_path.cmp(&right.entity_path));
    Ok((revisions, digest_selections))
}

#[cfg(test)]
async fn scoped_entity_paths(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<(BTreeSet<HierarchyPath>, BTreeSet<HierarchyPath>), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT canonical_path, archived
             FROM coordination_entity_projection
             WHERE workspace_id = ?
               AND (canonical_path = ? OR canonical_path LIKE ?)
             ORDER BY canonical_path COLLATE BINARY",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(scope.to_string()),
                Value::Text(format!("{scope}/%")),
            ],
        )
        .await?;
    let mut all = BTreeSet::new();
    let mut active = BTreeSet::new();
    while let Some(row) = rows.next().await? {
        let path = HierarchyPath::parse(&row.get::<String>(0)?)
            .map_err(super::domain::ModelError::from)?;
        if row.get::<i64>(1)? == 0 {
            active.insert(path.clone());
        }
        all.insert(path);
    }
    if !all.contains(scope) {
        return Err(CoordinationStoreError::UnknownEntity(scope.clone()));
    }
    Ok((all, active))
}

fn validate_active_hierarchy(
    scope: &HierarchyPath,
    all: &BTreeSet<HierarchyPath>,
    active: &BTreeSet<HierarchyPath>,
) -> Result<(), CoordinationStoreError> {
    if !active.contains(scope) {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "project scope '{scope}' is archived"
        )));
    }
    for path in all {
        if path != scope && !path.is_descendant_of(scope) {
            return Err(CoordinationStoreError::CorruptPlanningData(format!(
                "entity '{path}' escapes project scope '{scope}'"
            )));
        }
    }
    for path in active {
        if path != scope && path.parent().is_none_or(|parent| !active.contains(&parent)) {
            return Err(CoordinationStoreError::CorruptPlanningData(format!(
                "active entity '{path}' has a missing or archived parent"
            )));
        }
    }
    Ok(())
}

fn snapshot_digest(
    scope: &HierarchyPath,
    revisions: &mut [(HierarchyPath, RevisionPath, ContentDigest)],
) -> ContentDigest {
    revisions
        .sort_by(|left, right| (&left.0, &left.1, &left.2).cmp(&(&right.0, &right.1, &right.2)));
    let mut framed = Vec::new();
    append_digest_part(&mut framed, SNAPSHOT_DIGEST_FRAME);
    append_digest_part(&mut framed, scope.to_string().as_bytes());
    framed.extend_from_slice(
        &u64::try_from(revisions.len())
            .unwrap_or(u64::MAX)
            .to_be_bytes(),
    );
    for (entity_path, revision_path, content_digest) in revisions {
        append_digest_part(&mut framed, entity_path.to_string().as_bytes());
        append_digest_part(&mut framed, revision_path.to_string().as_bytes());
        append_digest_part(&mut framed, content_digest.as_str().as_bytes());
    }
    ContentDigest::parse(sha256::digest_hex(&framed))
        .expect("sha256 helper emits a canonical digest")
}

fn append_digest_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

#[derive(Debug)]
struct ResolvedClosedSource {
    identity: ResolvedClosedSourceIdentity,
    title: Title,
    sections: Vec<SectionSnapshot>,
}

#[derive(Debug)]
enum ResolvedClosedSourceIdentity {
    Revision {
        workspace_id: WorkspaceId,
        revision_id: DocumentRevisionId,
        document_id: DocumentId,
        revision_path: RevisionPath,
        entity_path: HierarchyPath,
        content_digest: ContentDigest,
    },
    Draft {
        workspace_id: WorkspaceId,
        document_id: DocumentId,
        entity_path: HierarchyPath,
        generation: u64,
    },
}

impl ResolvedClosedSource {
    fn entity_path(&self) -> &HierarchyPath {
        match &self.identity {
            ResolvedClosedSourceIdentity::Revision { entity_path, .. }
            | ResolvedClosedSourceIdentity::Draft { entity_path, .. } => entity_path,
        }
    }

    fn revision_path(&self) -> Option<&RevisionPath> {
        match &self.identity {
            ResolvedClosedSourceIdentity::Revision { revision_path, .. } => Some(revision_path),
            ResolvedClosedSourceIdentity::Draft { .. } => None,
        }
    }
}

async fn resolve_closed_search_basis(
    connection: &turso::Connection,
    request: &ClosedDocumentSearchRequest,
) -> Result<(ContentDigest, Vec<ResolvedClosedSource>), CoordinationStoreError> {
    let mut sources = match &request.basis {
        ClosedDocumentSearchBasis::Drafts { scope } => {
            resolved_draft_sources(connection, &request.workspace_id, scope).await?
        }
        ClosedDocumentSearchBasis::ExplicitRevisions { revision_paths } => {
            let mut sources = Vec::with_capacity(revision_paths.len());
            for path in revision_paths {
                let revision =
                    load_revision_by_path(connection, &request.workspace_id, path).await?;
                let expected_digest = revision.validated_content_digest()?;
                if expected_digest != revision.content_digest {
                    return Err(CoordinationStoreError::RevisionDigestMismatch {
                        revision: revision.revision_path,
                        expected: expected_digest,
                        observed: revision.content_digest,
                    });
                }
                sources.push(resolved_revision_source(&request.workspace_id, revision));
            }
            sources
        }
        ClosedDocumentSearchBasis::Accepted {
            project_path,
            snapshot_id,
            snapshot_digest,
        } => {
            require_current_snapshot_pointer(
                connection,
                &request.workspace_id,
                project_path,
                "accepted",
                snapshot_id,
                snapshot_digest,
            )
            .await?;
            resolved_snapshot_sources(connection, request, snapshot_id, Some(snapshot_digest))
                .await?
        }
        ClosedDocumentSearchBasis::Candidate {
            project_path,
            snapshot_id,
            snapshot_digest,
        } => {
            require_current_snapshot_pointer(
                connection,
                &request.workspace_id,
                project_path,
                "candidate",
                snapshot_id,
                snapshot_digest,
            )
            .await?;
            resolved_snapshot_sources(connection, request, snapshot_id, Some(snapshot_digest))
                .await?
        }
        ClosedDocumentSearchBasis::Assignment {
            path,
            generation,
            context_digest,
        } => {
            let mut rows = connection
                .sql_query(
                    "SELECT action.planning_snapshot_id, action.planning_snapshot_digest
                     FROM coordination_action_projection action
                     JOIN coordination_role_assignment_context context
                       ON context.assignment_id = action.assignment_id
                     WHERE action.workspace_id = ? AND action.target_path = ?
                       AND action.generation = ? AND context.context_digest = ?
                       AND action.invalidated_sequence IS NULL
                       AND action.state IN ('checked_out', 'blocked', 'completed')
                     LIMIT 2",
                    vec![
                        Value::Text(request.workspace_id.to_string()),
                        Value::Text(path.to_string()),
                        Value::Integer(i64::try_from(*generation).map_err(|_| {
                            CoordinationStoreError::InvalidSearchBound("assignment generation")
                        })?),
                        Value::Text(context_digest.as_str().to_owned()),
                    ],
                )
                .await?;
            let row = rows
                .next()
                .await?
                .ok_or(CoordinationStoreError::SearchBasisStale)?;
            if rows.next().await?.is_some() {
                return Err(CoordinationStoreError::CorruptPlanningData(
                    "document search assignment basis is ambiguous".into(),
                ));
            }
            let snapshot_id = PlanningSnapshotId::parse(
                row.get::<Option<String>>(0)?
                    .ok_or(CoordinationStoreError::SearchBasisStale)?,
            )?;
            let recorded_digest = ContentDigest::parse(
                row.get::<Option<String>>(1)?
                    .ok_or(CoordinationStoreError::SearchBasisStale)?,
            )?;
            let mut snapshot_rows = connection
                .sql_query(
                    "SELECT content_digest FROM coordination_planning_snapshots
                     WHERE workspace_id = ? AND snapshot_id = ? LIMIT 1",
                    vec![
                        Value::Text(request.workspace_id.to_string()),
                        Value::Text(snapshot_id.to_string()),
                    ],
                )
                .await?;
            let stored_row = snapshot_rows
                .next()
                .await?
                .ok_or(CoordinationStoreError::SearchBasisStale)?;
            let stored_digest = ContentDigest::parse(stored_row.get::<String>(0)?)?;
            if stored_digest != recorded_digest {
                return Err(CoordinationStoreError::CorruptPlanningData(
                    "assignment search snapshot digest disagrees with snapshot storage".into(),
                ));
            }
            let sources = resolved_snapshot_sources(
                connection,
                request,
                &snapshot_id,
                Some(&recorded_digest),
            )
            .await?;
            let actual_digest = closed_basis_digest(&sources)?;
            return Ok((actual_digest, sources));
        }
    };
    sources.sort_by(|left, right| {
        (left.entity_path(), left.revision_path())
            .cmp(&(right.entity_path(), right.revision_path()))
    });
    let digest = closed_basis_digest(&sources)?;
    Ok((digest, sources))
}

async fn require_current_snapshot_pointer(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    pointer: &'static str,
    expected_id: &PlanningSnapshotId,
    expected_digest: &ContentDigest,
) -> Result<(), CoordinationStoreError> {
    let (id_column, digest_column) = match pointer {
        "accepted" => ("accepted_snapshot_id", "accepted_snapshot_digest"),
        "candidate" => ("candidate_snapshot_id", "candidate_snapshot_digest"),
        _ => unreachable!("closed pointer kind"),
    };
    let query = format!(
        "SELECT {id_column}, {digest_column}
         FROM coordination_project_planning_projection
         WHERE workspace_id = ? AND project_path = ? LIMIT 1"
    );
    let mut rows = connection
        .sql_query(
            &query,
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::UnknownSnapshot(project_path.clone()))?;
    let observed_id = row.get::<Option<String>>(0)?;
    let observed_digest = row.get::<Option<String>>(1)?;
    match (observed_id, observed_digest) {
        (Some(id), Some(digest))
            if id == expected_id.to_string() && digest == expected_digest.as_str() =>
        {
            Ok(())
        }
        (Some(_), Some(_)) => Err(CoordinationStoreError::SearchBasisStale),
        (None, None) => Err(CoordinationStoreError::SearchBasisStale),
        _ => Err(CoordinationStoreError::CorruptPlanningData(format!(
            "{pointer} planning snapshot identity and digest disagree"
        ))),
    }
}

async fn resolved_snapshot_sources(
    connection: &turso::Connection,
    request: &ClosedDocumentSearchRequest,
    snapshot_id: &PlanningSnapshotId,
    authoritative_digest: Option<&ContentDigest>,
) -> Result<Vec<ResolvedClosedSource>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT scope_path, content_digest
             FROM coordination_planning_snapshots
             WHERE workspace_id = ? AND snapshot_id = ? LIMIT 1",
            vec![
                Value::Text(request.workspace_id.to_string()),
                Value::Text(snapshot_id.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::UnknownSnapshot(request.scope.clone()))?;
    let snapshot_scope =
        HierarchyPath::parse(&row.get::<String>(0)?).map_err(super::domain::ModelError::from)?;
    let observed_digest = ContentDigest::parse(row.get::<String>(1)?)?;
    if let Some(expected) = authoritative_digest
        && expected != &observed_digest
    {
        return Err(CoordinationStoreError::SnapshotDigestMismatch {
            expected: expected.clone(),
            observed: observed_digest,
        });
    }
    if request.scope != snapshot_scope && !request.scope.is_descendant_of(&snapshot_scope) {
        return Err(CoordinationStoreError::UnknownSnapshot(
            request.scope.clone(),
        ));
    }

    let selected = snapshot_revisions(connection, &request.workspace_id, snapshot_id).await?;
    let (revisions, mut digest_selections) =
        validate_selected_revisions(connection, &request.workspace_id, selected, false).await?;
    let expected_digest = snapshot_digest(&snapshot_scope, &mut digest_selections);
    if expected_digest != observed_digest {
        return Err(CoordinationStoreError::SnapshotDigestMismatch {
            expected: expected_digest,
            observed: observed_digest,
        });
    }
    Ok(revisions
        .into_iter()
        .map(|revision| resolved_revision_source(&request.workspace_id, revision))
        .collect())
}

fn resolved_revision_source(
    workspace_id: &WorkspaceId,
    revision: RevisionSnapshot,
) -> ResolvedClosedSource {
    ResolvedClosedSource {
        identity: ResolvedClosedSourceIdentity::Revision {
            workspace_id: workspace_id.clone(),
            revision_id: revision.revision_id,
            document_id: revision.document_id,
            revision_path: revision.revision_path,
            entity_path: revision.entity_path,
            content_digest: revision.content_digest,
        },
        title: revision.title,
        sections: revision.sections,
    }
}

fn closed_basis_digest(
    sources: &[ResolvedClosedSource],
) -> Result<ContentDigest, CoordinationStoreError> {
    let mut framed = Vec::new();
    append_digest_part(&mut framed, b"pisct:coordination:document-search-basis:v3");
    for source in sources {
        append_digest_part(&mut framed, source.entity_path().to_string().as_bytes());
        match &source.identity {
            ResolvedClosedSourceIdentity::Revision {
                workspace_id,
                revision_id,
                document_id,
                revision_path,
                content_digest,
                ..
            } => {
                append_digest_part(&mut framed, workspace_id.to_string().as_bytes());
                append_digest_part(&mut framed, revision_id.to_string().as_bytes());
                append_digest_part(&mut framed, document_id.to_string().as_bytes());
                append_digest_part(&mut framed, revision_path.to_string().as_bytes());
                append_digest_part(&mut framed, content_digest.as_str().as_bytes());
            }
            ResolvedClosedSourceIdentity::Draft {
                workspace_id,
                document_id,
                generation,
                ..
            } => {
                append_digest_part(&mut framed, workspace_id.to_string().as_bytes());
                append_digest_part(&mut framed, document_id.to_string().as_bytes());
                append_digest_part(&mut framed, &generation.to_be_bytes());
            }
        }
    }
    ContentDigest::parse(sha256::digest_hex(&framed)).map_err(CoordinationStoreError::from)
}

async fn resolved_draft_sources(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<Vec<ResolvedClosedSource>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity.canonical_path
             FROM coordination_entity_projection entity
             JOIN coordination_document_projection document
               ON document.workspace_id = entity.workspace_id
              AND document.entity_id = entity.entity_id
             WHERE document.workspace_id = ? AND entity.archived = 0
               AND (entity.canonical_path = ? OR entity.canonical_path LIKE ?)
             ORDER BY entity.canonical_path COLLATE BINARY",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(scope.to_string()),
                Value::Text(format!("{scope}/%")),
            ],
        )
        .await?;
    let mut paths = Vec::new();
    while let Some(row) = rows.next().await? {
        paths.push(
            HierarchyPath::parse(&row.get::<String>(0)?)
                .map_err(super::domain::ModelError::from)?,
        );
    }
    if paths.is_empty() {
        return Err(CoordinationStoreError::UnknownEntity(scope.clone()));
    }
    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        let (document_id, draft) = load_document(connection, workspace_id, &path).await?;
        sources.push(ResolvedClosedSource {
            identity: ResolvedClosedSourceIdentity::Draft {
                workspace_id: workspace_id.clone(),
                document_id,
                entity_path: path,
                generation: draft.generation(),
            },
            title: draft.title().clone(),
            sections: draft.sections().to_vec(),
        });
    }
    Ok(sources)
}

async fn resolve_document_read_source(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    source: &ClosedDocumentReadSource,
) -> Result<ResolvedClosedSource, CoordinationStoreError> {
    match source {
        ClosedDocumentReadSource::Revision { revision_path } => {
            let revision = load_revision_by_path(connection, workspace_id, revision_path).await?;
            let expected_digest = revision.validated_content_digest()?;
            if expected_digest != revision.content_digest {
                return Err(CoordinationStoreError::RevisionDigestMismatch {
                    revision: revision.revision_path,
                    expected: expected_digest,
                    observed: revision.content_digest,
                });
            }
            Ok(resolved_revision_source(workspace_id, revision))
        }
        ClosedDocumentReadSource::Draft {
            path,
            generation,
            basis_digest,
        } => {
            let (document_id, current) = load_document(connection, workspace_id, path).await?;
            if current.generation() != *generation {
                return Err(CoordinationStoreError::DocumentReadBasisStale);
            }
            let mut scope = Some(path.clone());
            while let Some(candidate_scope) = scope {
                let candidate_digest =
                    match bounded_draft_basis_digest(connection, workspace_id, &candidate_scope)
                        .await
                    {
                        Ok(digest) => digest,
                        Err(CoordinationStoreError::UnknownEntity(_)) => {
                            scope = candidate_scope.parent();
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                if candidate_digest == *basis_digest {
                    return Ok(ResolvedClosedSource {
                        identity: ResolvedClosedSourceIdentity::Draft {
                            workspace_id: workspace_id.clone(),
                            document_id,
                            entity_path: path.clone(),
                            generation: *generation,
                        },
                        title: current.title().clone(),
                        sections: current.sections().to_vec(),
                    });
                }
                scope = candidate_scope.parent();
            }
            Err(CoordinationStoreError::DocumentReadBasisStale)
        }
    }
}

async fn bounded_draft_basis_digest(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<ContentDigest, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity.canonical_path, document.document_id, document.generation
             FROM coordination_entity_projection entity
             JOIN coordination_document_projection document
               ON document.workspace_id = entity.workspace_id
              AND document.entity_id = entity.entity_id
             WHERE document.workspace_id = ? AND entity.archived = 0
               AND (entity.canonical_path = ? OR entity.canonical_path LIKE ?)
             ORDER BY entity.canonical_path COLLATE BINARY",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(scope.to_string()),
                Value::Text(format!("{scope}/%")),
            ],
        )
        .await?;
    let mut framed = Vec::new();
    append_digest_part(&mut framed, b"pisct:coordination:document-search-basis:v3");
    let mut candidates = 0_usize;
    let mut identity_bytes = 0_usize;
    while let Some(row) = rows.next().await? {
        candidates = candidates
            .checked_add(1)
            .ok_or(CoordinationStoreError::DocumentReadBasisTooBroad)?;
        if candidates > MAX_SEARCH_CANDIDATES {
            return Err(CoordinationStoreError::DocumentReadBasisTooBroad);
        }
        let raw_path = row.get::<String>(0)?;
        identity_bytes = identity_bytes
            .checked_add(raw_path.len())
            .ok_or(CoordinationStoreError::DocumentReadBasisTooBroad)?;
        if identity_bytes > MAX_SEARCH_CANDIDATE_IDENTITY_BYTES {
            return Err(CoordinationStoreError::DocumentReadBasisTooBroad);
        }
        let path = HierarchyPath::parse(&raw_path).map_err(super::domain::ModelError::from)?;
        let document_id = DocumentId::parse(row.get::<String>(1)?)?;
        let generation = u64::try_from(row.get::<i64>(2)?).map_err(|_| {
            CoordinationStoreError::CorruptPlanningData(
                "document read draft generation is negative".into(),
            )
        })?;
        append_digest_part(&mut framed, path.to_string().as_bytes());
        append_digest_part(&mut framed, workspace_id.to_string().as_bytes());
        append_digest_part(&mut framed, document_id.to_string().as_bytes());
        append_digest_part(&mut framed, &generation.to_be_bytes());
    }
    if candidates == 0 {
        return Err(CoordinationStoreError::UnknownEntity(scope.clone()));
    }
    ContentDigest::parse(sha256::digest_hex(&framed)).map_err(CoordinationStoreError::from)
}

fn document_read_basis_digest(
    first_page_digest: &ContentDigest,
    ordered_sources: &[&ClosedDocumentReadSource],
    sources: &BTreeMap<String, ResolvedClosedSource>,
) -> Result<ContentDigest, CoordinationStoreError> {
    let mut framed = Vec::new();
    append_digest_part(&mut framed, b"pisct:coordination:document-read-basis:v3");
    append_digest_part(&mut framed, first_page_digest.as_str().as_bytes());
    for source in ordered_sources {
        let token = source.token()?;
        append_digest_part(&mut framed, token.as_str().as_bytes());
        let resolved = sources.get(token.as_str()).ok_or_else(|| {
            CoordinationStoreError::CorruptPlanningData(
                "document read basis source was not resolved".into(),
            )
        })?;
        match source {
            ClosedDocumentReadSource::Revision { revision_path } => {
                let ResolvedClosedSourceIdentity::Revision {
                    workspace_id,
                    revision_id,
                    document_id,
                    revision_path: resolved_path,
                    entity_path,
                    content_digest,
                } = &resolved.identity
                else {
                    return Err(CoordinationStoreError::CorruptPlanningData(
                        "document read revision resolved to a draft source".into(),
                    ));
                };
                if resolved_path != revision_path {
                    return Err(CoordinationStoreError::CorruptPlanningData(
                        "document read revision identity changed during resolution".into(),
                    ));
                }
                append_digest_part(&mut framed, workspace_id.to_string().as_bytes());
                append_digest_part(&mut framed, revision_id.to_string().as_bytes());
                append_digest_part(&mut framed, document_id.to_string().as_bytes());
                append_digest_part(&mut framed, entity_path.to_string().as_bytes());
                append_digest_part(&mut framed, resolved_path.to_string().as_bytes());
                append_digest_part(&mut framed, content_digest.as_str().as_bytes());
            }
            ClosedDocumentReadSource::Draft {
                generation,
                basis_digest,
                ..
            } => {
                let ResolvedClosedSourceIdentity::Draft {
                    workspace_id,
                    document_id,
                    entity_path,
                    generation: resolved_generation,
                } = &resolved.identity
                else {
                    return Err(CoordinationStoreError::CorruptPlanningData(
                        "document read draft resolved to an immutable source".into(),
                    ));
                };
                if resolved_generation != generation {
                    return Err(CoordinationStoreError::DocumentReadBasisStale);
                }
                append_digest_part(&mut framed, workspace_id.to_string().as_bytes());
                append_digest_part(&mut framed, document_id.to_string().as_bytes());
                append_digest_part(&mut framed, entity_path.to_string().as_bytes());
                append_digest_part(&mut framed, &generation.to_be_bytes());
                append_digest_part(&mut framed, basis_digest.as_str().as_bytes());
            }
        }
    }
    ContentDigest::parse(sha256::digest_hex(&framed)).map_err(CoordinationStoreError::from)
}

fn outline_rows(
    source: &ClosedDocumentReadSource,
    archived: DocumentSearchArchivedInput,
    resolved: &ResolvedClosedSource,
) -> Result<Vec<ResolvedDocumentReadRow>, CoordinationStoreError> {
    let source_input = source.input();
    let source_token = source.token()?;
    let mut rows = vec![ResolvedDocumentReadRow::Outline {
        source: source_input.clone(),
        source_token: source_token.clone(),
        locator: LocatorToken::outline(),
        parent_section_id: None,
        heading: resolved.title.as_str().to_owned(),
    }];
    for section in ordered_search_sections(&resolved.sections)?
        .into_iter()
        .filter(|section| archive_selected(archived, section.archived()))
    {
        rows.push(ResolvedDocumentReadRow::Outline {
            source: source_input.clone(),
            source_token: source_token.clone(),
            locator: LocatorToken::section(section.section_id()),
            parent_section_id: section.parent_section_id().cloned(),
            heading: section.heading().as_str().to_owned(),
        });
    }
    Ok(rows)
}

fn section_body_row(
    source: &ClosedDocumentReadSource,
    locator: &ClosedDocumentReadLocator,
    archived: DocumentSearchArchivedInput,
    resolved: &ResolvedClosedSource,
) -> Result<ResolvedDocumentReadRow, CoordinationStoreError> {
    let section = match locator {
        ClosedDocumentReadLocator::Section(section_id) => {
            resolved.sections.iter().find(|section| {
                section.section_id() == section_id && archive_selected(archived, section.archived())
            })
        }
    }
    .ok_or_else(|| {
        CoordinationStoreError::Document(super::document::DocumentError::UnknownReadLocator(
            locator
                .token()
                .map_or_else(|_| "invalid".into(), |token| token.as_str().to_owned()),
        ))
    })?;
    let body = section.body().as_str().to_owned();
    let body_digest = ContentDigest::parse(sha256::digest_hex(body.as_bytes()))?;
    Ok(ResolvedDocumentReadRow::Section {
        source: source.input(),
        source_token: source.token()?,
        locator: locator.token()?,
        heading: section.heading().as_str().to_owned(),
        body,
        body_digest,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "bounded search accounting is shared across each source scan"
)]
fn scan_closed_source(
    request: &ClosedDocumentSearchRequest,
    source: &ResolvedClosedSource,
    basis_digest: &ContentDigest,
    normalized_query: &str,
    candidate_count: &mut usize,
    identity_bytes: &mut usize,
    selected_bytes: &mut usize,
    matches: &mut Vec<ClosedDocumentSearchMatch>,
) -> Result<(), CoordinationStoreError> {
    let source_input = source_input(source, basis_digest)?;
    let source_token = source_token(source, basis_digest)?;
    let title_selected = request.fields.contains(&DocumentSearchFieldInput::Title)
        && request.archived != DocumentSearchArchivedInput::Only;
    if title_selected {
        account_candidate(
            candidate_count,
            identity_bytes,
            selected_bytes,
            source_token.len() + "outline".len(),
            source.title.as_str().len(),
        )?;
        if let Some(rank) = match_rank(source.title.as_str(), normalized_query, 0, 2) {
            matches.push(ClosedDocumentSearchMatch {
                rank,
                source: source_input.clone(),
                source_token: source_token.clone(),
                locator: "outline".into(),
                excerpt: match_centered_excerpt(source.title.as_str(), normalized_query),
                entity_path: source.entity_path().clone(),
                revision_path: source.revision_path().cloned(),
                section_order: 0,
            });
        }
    }

    let ordered = ordered_search_sections(&source.sections)?;
    for (index, section) in ordered.into_iter().enumerate() {
        if !archive_selected(request.archived, section.archived())
            || request
                .section_kinds
                .as_ref()
                .is_some_and(|kinds| !kinds.contains(&SectionKindInput::from(section.kind())))
        {
            continue;
        }
        let heading_selected = request.fields.contains(&DocumentSearchFieldInput::Heading);
        let body_selected = request.fields.contains(&DocumentSearchFieldInput::Body);
        if !heading_selected && !body_selected {
            continue;
        }
        let locator = section.section_id().to_string();
        let heading_bytes = if heading_selected {
            section.heading().as_str().len()
        } else {
            0
        };
        let body_bytes = if body_selected {
            section.body().as_str().len()
        } else {
            0
        };
        let scanned = heading_bytes
            .checked_add(body_bytes)
            .ok_or(CoordinationStoreError::SearchScannedByteLimitExceeded)?;
        account_candidate(
            candidate_count,
            identity_bytes,
            selected_bytes,
            source_token.len() + locator.len(),
            scanned,
        )?;

        let heading_rank = heading_selected
            .then(|| match_rank(section.heading().as_str(), normalized_query, 1, 3))
            .flatten();
        let (rank, excerpt_source) = if let Some(rank) = heading_rank {
            (rank, section.heading().as_str())
        } else if body_selected
            && ascii_lowercase(section.body().as_str()).contains(normalized_query)
        {
            (4, section.body().as_str())
        } else {
            continue;
        };
        matches.push(ClosedDocumentSearchMatch {
            rank,
            source: source_input.clone(),
            source_token: source_token.clone(),
            locator,
            excerpt: match_centered_excerpt(excerpt_source, normalized_query),
            entity_path: source.entity_path().clone(),
            revision_path: source.revision_path().cloned(),
            section_order: index + 1,
        });
    }
    Ok(())
}

fn source_input(
    source: &ResolvedClosedSource,
    basis_digest: &ContentDigest,
) -> Result<DocumentSourceInput, CoordinationStoreError> {
    match &source.identity {
        ResolvedClosedSourceIdentity::Revision { revision_path, .. } => {
            Ok(DocumentSourceInput::Revision {
                revision_path: revision_path.to_string(),
            })
        }
        ResolvedClosedSourceIdentity::Draft { generation, .. } => Ok(DocumentSourceInput::Draft {
            path: source.entity_path().to_string(),
            generation: *generation,
            basis_digest: basis_digest.as_str().to_owned(),
        }),
    }
}

fn source_token(
    source: &ResolvedClosedSource,
    basis_digest: &ContentDigest,
) -> Result<String, CoordinationStoreError> {
    match &source.identity {
        ResolvedClosedSourceIdentity::Revision { revision_path, .. } => {
            Ok(SourceToken::revision(revision_path).as_str().to_owned())
        }
        ResolvedClosedSourceIdentity::Draft { generation, .. } => SourceToken::draft(
            source.entity_path(),
            *generation,
            &DigestToken::from_content(basis_digest),
        )
        .map(|token| token.as_str().to_owned())
        .map_err(|error| CoordinationStoreError::CorruptPlanningData(error.to_string())),
    }
}

fn ordered_search_sections(
    sections: &[SectionSnapshot],
) -> Result<Vec<SectionSnapshot>, CoordinationStoreError> {
    let draft = super::document::DocumentDraft::from_parts(
        Title::normalize("Search order")?,
        0,
        sections.to_vec(),
    )
    .map_err(CoordinationStoreError::Document)?;
    Ok(draft
        .ordered_sections()
        .map_err(CoordinationStoreError::Document)?
        .into_iter()
        .cloned()
        .collect())
}

fn archive_selected(mode: DocumentSearchArchivedInput, archived: bool) -> bool {
    match mode {
        DocumentSearchArchivedInput::Exclude => !archived,
        DocumentSearchArchivedInput::Include => true,
        DocumentSearchArchivedInput::Only => archived,
    }
}

fn account_candidate(
    candidates: &mut usize,
    identity_bytes: &mut usize,
    selected_bytes: &mut usize,
    identity: usize,
    selected: usize,
) -> Result<(), CoordinationStoreError> {
    *candidates = candidates
        .checked_add(1)
        .ok_or(CoordinationStoreError::SearchCandidateLimitExceeded)?;
    if *candidates > MAX_SEARCH_CANDIDATES {
        return Err(CoordinationStoreError::SearchCandidateLimitExceeded);
    }
    *identity_bytes = identity_bytes
        .checked_add(identity)
        .ok_or(CoordinationStoreError::SearchCandidateByteLimitExceeded)?;
    if *identity_bytes > MAX_SEARCH_CANDIDATE_IDENTITY_BYTES {
        return Err(CoordinationStoreError::SearchCandidateByteLimitExceeded);
    }
    *selected_bytes = selected_bytes
        .checked_add(selected)
        .ok_or(CoordinationStoreError::SearchScannedByteLimitExceeded)?;
    if *selected_bytes > MAX_SEARCH_SCANNED_BYTES {
        return Err(CoordinationStoreError::SearchScannedByteLimitExceeded);
    }
    Ok(())
}

fn match_rank(value: &str, normalized_query: &str, exact: u8, other: u8) -> Option<u8> {
    let normalized = ascii_lowercase(value);
    normalized
        .contains(normalized_query)
        .then_some(if normalized == normalized_query {
            exact
        } else {
            other
        })
}

fn match_centered_excerpt(value: &str, normalized_query: &str) -> String {
    let normalized = ascii_lowercase(value);
    let Some(match_start) = normalized.find(normalized_query) else {
        return String::new();
    };
    let match_end = match_start + normalized_query.len();
    let words = word_spans(value);
    let first = words
        .iter()
        .position(|(start, word)| start + word.len() > match_start)
        .unwrap_or(0);
    let last = words
        .iter()
        .rposition(|(start, _)| *start < match_end)
        .unwrap_or(first);
    let start_word = first.saturating_sub(5);
    let end_word = (last + 5).min(words.len().saturating_sub(1));
    let mut start = words.get(start_word).map_or(0, |(start, _)| *start);
    let mut end = words
        .get(end_word)
        .map_or(value.len(), |(start, word)| start + word.len());
    let mut leading = start > 0;
    let mut trailing = end < value.len();
    let marker_bytes = usize::from(leading) * 3 + usize::from(trailing) * 3;
    if end - start + marker_bytes > MAX_SEARCH_EXCERPT_BYTES {
        leading = match_start > 0;
        trailing = match_end < value.len();
        let available =
            MAX_SEARCH_EXCERPT_BYTES - usize::from(leading) * 3 - usize::from(trailing) * 3;
        let surrounding = available.saturating_sub(match_end - match_start);
        start = match_start.saturating_sub(surrounding / 2);
        while !value.is_char_boundary(start) {
            start += 1;
        }
        end = (match_end + surrounding - surrounding / 2).min(value.len());
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        leading = start > 0;
        trailing = end < value.len();
    }
    format!(
        "{}{}{}",
        if leading { "..." } else { "" },
        &value[start..end],
        if trailing { "..." } else { "" }
    )
}

fn word_spans(value: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut start = None;
    for (index, character) in value.char_indices() {
        if character.is_whitespace() {
            if let Some(word_start) = start.take() {
                words.push((word_start, &value[word_start..index]));
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(word_start) = start {
        words.push((word_start, &value[word_start..]));
    }
    words
}

fn position_matches(
    candidate: &ClosedDocumentSearchMatch,
    position: &DocumentSearchPositionInput,
) -> bool {
    candidate.rank == position.rank
        && candidate.source == position.source
        && candidate.locator == position.locator
}

fn search_parameters(request: &DocumentSearchRequest, pattern: &str) -> Vec<Value> {
    vec![
        Value::Text(request.workspace_id.to_string()),
        Value::Text(request.scope.to_string()),
        Value::Text(format!("{}/%", request.scope)),
        Value::Text(pattern.to_owned()),
        Value::Text(pattern.to_owned()),
        Value::Integer(i64::from(request.include_revisions)),
        Value::Text(request.workspace_id.to_string()),
        Value::Text(request.scope.to_string()),
        Value::Text(format!("{}/%", request.scope)),
        Value::Text(pattern.to_owned()),
        Value::Text(pattern.to_owned()),
    ]
}

fn search_candidate_parameters(request: &DocumentSearchRequest, pattern: &str) -> Vec<Value> {
    vec![
        Value::Text(pattern.to_owned()),
        Value::Text(pattern.to_owned()),
        Value::Text(request.workspace_id.to_string()),
        Value::Text(request.scope.to_string()),
        Value::Text(format!("{}/%", request.scope)),
        Value::Text(pattern.to_owned()),
        Value::Text(pattern.to_owned()),
        Value::Text(pattern.to_owned()),
        Value::Text(pattern.to_owned()),
        Value::Integer(i64::from(request.include_revisions)),
        Value::Text(request.workspace_id.to_string()),
        Value::Text(request.scope.to_string()),
        Value::Text(format!("{}/%", request.scope)),
        Value::Text(pattern.to_owned()),
        Value::Text(pattern.to_owned()),
    ]
}

fn stored_search_length(value: i64, field: &'static str) -> Result<usize, CoordinationStoreError> {
    usize::try_from(value).map_err(|_| {
        CoordinationStoreError::CorruptPlanningData(format!(
            "document search {field} is outside the storage domain"
        ))
    })
}

async fn load_search_candidate_text(
    connection: &turso::Connection,
    request: &DocumentSearchRequest,
    candidate: &SearchCandidate,
) -> Result<(Title, String), CoordinationStoreError> {
    if let Some(revision_path) = &candidate.revision_path {
        let revision =
            load_revision_by_path(connection, &request.workspace_id, revision_path).await?;
        if revision.entity_path != candidate.entity_path {
            return Err(CoordinationStoreError::CorruptPlanningData(format!(
                "document search revision '{}' escaped entity '{}'",
                revision_path, candidate.entity_path
            )));
        }
        let section = revision
            .sections
            .iter()
            .find(|section| section.section_id() == &candidate.section_id && !section.archived())
            .ok_or_else(|| {
                CoordinationStoreError::CorruptPlanningData(
                    "document search immutable candidate disappeared during stable read".into(),
                )
            })?;
        return Ok((
            section.heading().clone(),
            section.body().as_str().to_owned(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT section.heading, section.body
                 FROM coordination_document_sections section
                 JOIN coordination_document_projection document
                   ON document.workspace_id = section.workspace_id
                  AND document.document_id = section.document_id
                 JOIN coordination_entity_projection entity
                   ON entity.workspace_id = document.workspace_id
                  AND entity.entity_id = document.entity_id
                 WHERE section.workspace_id = ?
                   AND entity.canonical_path = ?
                   AND entity.archived = 0
                   AND section.section_id = ?
                   AND section.archived = 0
                 LIMIT 2",
            vec![
                Value::Text(request.workspace_id.to_string()),
                Value::Text(candidate.entity_path.to_string()),
                Value::Text(candidate.section_id.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        CoordinationStoreError::CorruptPlanningData(
            "document search candidate disappeared during stable read".to_owned(),
        )
    })?;
    let heading = Title::normalize(row.get::<String>(0)?)?;
    let body = row.get::<String>(1)?;
    if rows.next().await?.is_some() {
        return Err(CoordinationStoreError::CorruptPlanningData(
            "document search candidate identity is ambiguous".to_owned(),
        ));
    }
    Ok((heading, body))
}

fn compare_candidate(left: &SearchCandidate, right: &SearchCandidate) -> Ordering {
    (&left.entity_path, &left.revision_path, &left.section_id).cmp(&(
        &right.entity_path,
        &right.revision_path,
        &right.section_id,
    ))
}

#[cfg(test)]
mod tests {
    use super::{MAX_SEARCH_EXCERPT_BYTES, literal_search_pattern, match_centered_excerpt};

    #[test]
    fn match_centered_excerpt_retains_literal_with_bounded_context() {
        let source = format!(
            "{} before one two three four five NEEDLE after one two three four five {}",
            "prefix ".repeat(100),
            "suffix ".repeat(100)
        );
        let excerpt = match_centered_excerpt(&source, "needle");
        assert!(excerpt.to_ascii_lowercase().contains("needle"));
        assert!(excerpt.starts_with("..."));
        assert!(excerpt.ends_with("..."));
        assert!(excerpt.len() <= MAX_SEARCH_EXCERPT_BYTES);
    }

    #[test]
    fn literal_pattern_escapes_sql_metacharacters_without_changing_meaning() {
        assert_eq!(literal_search_pattern(r"50%_\done"), r"%50\%\_\\done%");
    }
}
