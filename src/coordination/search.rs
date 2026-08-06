use super::transaction_boundary::StoreSql as _;

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

use serde::Serialize;
use turso::Value;

use super::sha256;

use super::{
    document::{DocumentRead, RevisionSnapshot, truncate_utf8},
    domain::{
        ContentDigest, DocumentRevisionId, PlanningSnapshotId, SectionId, Title, WorkspaceId,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    planning_store::{load_document, load_revision_by_path},
    store::{CoordinationStore, CoordinationStoreError},
};

#[cfg(test)]
use super::{
    document::{SectionRead, display_numbers},
    domain::FindingId,
};

pub(super) const MAX_SEARCH_RESULTS: usize = 100;
pub(super) const MAX_SEARCH_QUERY_BYTES: usize = 256;
pub(super) const MAX_SEARCH_EXCERPT_BYTES: usize = 1024;
const MAX_SEARCH_CANDIDATES: usize = 4_096;
const MAX_SEARCH_CANDIDATE_IDENTITY_BYTES: usize = 512 * 1024;
const MAX_SEARCH_PAYLOAD_BYTES: usize = 1024 * 1024;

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
                       ON document.document_id = section.document_id
                     JOIN coordination_entity_projection entity
                       ON entity.entity_id = document.entity_id
                     WHERE entity.workspace_id = ?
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
                       ON document.document_id = section.document_id
                     JOIN coordination_entity_projection entity
                       ON entity.entity_id = document.entity_id
                     WHERE entity.workspace_id = ?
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
        candidates.truncate(request.limit + 1);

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
        matches.truncate(request.limit);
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

const SNAPSHOT_DIGEST_FRAME: &[u8] = b"surgeist-agent:coordination:planning-snapshot:v1";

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
             FROM coordination_snapshot_revisions selection
             LEFT JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
             WHERE selection.snapshot_id = ?
             ORDER BY selection.entity_path COLLATE BINARY,
                      selection.revision_id COLLATE BINARY",
            vec![Value::Text(snapshot_id.to_string())],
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
    let mut rows = if let Some(revision_path) = &candidate.revision_path {
        connection
            .sql_query(
                "SELECT section.heading, section.body
                 FROM coordination_revision_sections section
                 JOIN coordination_document_revisions revision
                   ON revision.revision_id = section.revision_id
                 WHERE revision.workspace_id = ?
                   AND revision.entity_path = ?
                   AND revision.revision_path = ?
                   AND section.section_id = ?
                   AND section.archived = 0
                 LIMIT 2",
                vec![
                    Value::Text(request.workspace_id.to_string()),
                    Value::Text(candidate.entity_path.to_string()),
                    Value::Text(revision_path.to_string()),
                    Value::Text(candidate.section_id.to_string()),
                ],
            )
            .await?
    } else {
        connection
            .sql_query(
                "SELECT section.heading, section.body
                 FROM coordination_document_sections section
                 JOIN coordination_document_projection document
                   ON document.document_id = section.document_id
                 JOIN coordination_entity_projection entity
                   ON entity.entity_id = document.entity_id
                 WHERE entity.workspace_id = ?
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
            .await?
    };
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
