use std::{collections::BTreeMap, fmt};

use turso::{Database, Error as TursoError, Value, transaction::Transaction};
use uuid::Uuid;

use super::{
    domain::WorkspaceId,
    path::{HierarchyPath, RevisionPath},
    role::{
        FindingDispositionInput, FindingKindInput, FindingSeverityInput, FindingStatusView,
        PlanningReviewDispositionInput, ReviewEvidencePageView, ReviewEvidenceView,
        ReviewFindingPageView, ReviewFindingView, ReviewPageInput, ReviewRecordStateInput,
        ReviewRecordsView,
    },
    transaction_boundary::{StoreSql as _, begin_deferred_read},
};

const SUMMARY_LIMIT: usize = 128;

#[derive(Debug)]
pub(super) enum ReviewStatusError {
    Backend(TursoError),
    InvalidInput(String),
    StaleReviewCursor { expected: u64, observed: u64 },
    Corrupt(String),
}

impl fmt::Display for ReviewStatusError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(formatter, "review status store failed: {error}"),
            Self::InvalidInput(reason) => write!(formatter, "invalid review page: {reason}"),
            Self::StaleReviewCursor { expected, observed } => write!(
                formatter,
                "review cursor is stale: expected {expected}, observed {observed}"
            ),
            Self::Corrupt(reason) => {
                write!(formatter, "review status projection is corrupt: {reason}")
            }
        }
    }
}

impl std::error::Error for ReviewStatusError {}

impl From<TursoError> for ReviewStatusError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CanonicalUuid(String);

impl CanonicalUuid {
    fn parse_input(value: String, field: &'static str) -> Result<Self, ReviewStatusError> {
        let parsed = Uuid::parse_str(&value).map_err(|_| {
            ReviewStatusError::InvalidInput(format!("{field} must be a canonical lowercase UUID"))
        })?;
        if parsed.to_string() != value {
            return Err(ReviewStatusError::InvalidInput(format!(
                "{field} must be a canonical lowercase UUID"
            )));
        }
        Ok(Self(value))
    }

    fn parse_stored(value: String, field: &'static str) -> Result<Self, ReviewStatusError> {
        let parsed = Uuid::parse_str(&value)
            .map_err(|_| ReviewStatusError::Corrupt(format!("{field} is not a canonical UUID")))?;
        if parsed.get_version_num() != 7 || parsed.to_string() != value {
            return Err(ReviewStatusError::Corrupt(format!(
                "{field} is not a canonical UUIDv7"
            )));
        }
        Ok(Self(value))
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn into_string(self) -> String {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedReviewPage {
    finding_after: Option<CanonicalUuid>,
    evidence_after: Option<CanonicalUuid>,
    limit: usize,
    review_cursor: Option<u64>,
}

impl NormalizedReviewPage {
    #[cfg(test)]
    fn limit(&self) -> usize {
        self.limit
    }
}

impl TryFrom<ReviewPageInput> for NormalizedReviewPage {
    type Error = ReviewStatusError;

    fn try_from(input: ReviewPageInput) -> Result<Self, Self::Error> {
        if !(1..=128).contains(&input.limit) {
            return Err(ReviewStatusError::InvalidInput(
                "limit must be between 1 and 128".to_owned(),
            ));
        }
        let finding_after = input
            .finding_after
            .map(|value| CanonicalUuid::parse_input(value, "finding_after"))
            .transpose()?;
        let evidence_after = input
            .evidence_after
            .map(|value| CanonicalUuid::parse_input(value, "evidence_after"))
            .transpose()?;
        if (finding_after.is_some() || evidence_after.is_some()) && input.review_cursor.is_none() {
            return Err(ReviewStatusError::InvalidInput(
                "item cursors require review_cursor".to_owned(),
            ));
        }
        if input
            .review_cursor
            .is_some_and(|cursor| cursor > i64::MAX as u64)
        {
            return Err(ReviewStatusError::InvalidInput(
                "review_cursor exceeds the persistence cursor domain".to_owned(),
            ));
        }
        Ok(Self {
            finding_after,
            evidence_after,
            limit: usize::from(input.limit),
            review_cursor: input.review_cursor,
        })
    }
}

#[derive(Debug)]
pub(super) struct ReviewStatusCapture {
    pub(super) findings: Vec<FindingStatusView>,
    pub(super) finding_count: u64,
    pub(super) findings_truncated: bool,
    pub(super) current_clean_evidence_count: u64,
    pub(super) current_changes_requested_evidence_count: u64,
    pub(super) review_records: ReviewRecordsView,
}

#[derive(Debug, Clone)]
struct FindingRow {
    finding_id: CanonicalUuid,
    path: HierarchyPath,
    kind: FindingKindInput,
    snapshot_id: Option<CanonicalUuid>,
    revision_path: Option<RevisionPath>,
    section_id: Option<CanonicalUuid>,
    assignment_id: Option<CanonicalUuid>,
    evidence_id: Option<CanonicalUuid>,
    severity: FindingSeverityInput,
    disposition: FindingDispositionInput,
    recorded_sequence: u64,
    invalidated_sequence: Option<u64>,
}

impl FindingRow {
    fn state(&self) -> ReviewRecordStateInput {
        if self.invalidated_sequence.is_some() {
            ReviewRecordStateInput::Invalidated
        } else {
            ReviewRecordStateInput::Current
        }
    }
}

#[derive(Debug, Clone)]
struct EvidenceRow {
    evidence_id: CanonicalUuid,
    snapshot_id: CanonicalUuid,
    disposition: PlanningReviewDispositionInput,
    recorded_sequence: u64,
    invalidated_sequence: Option<u64>,
    matching_finding_ids: Vec<String>,
}

impl EvidenceRow {
    fn state(&self) -> ReviewRecordStateInput {
        if self.invalidated_sequence.is_some() {
            ReviewRecordStateInput::Invalidated
        } else {
            ReviewRecordStateInput::Current
        }
    }
}

#[derive(Debug)]
struct EvidenceBase {
    evidence_id: CanonicalUuid,
    snapshot_id: CanonicalUuid,
    snapshot_scope: HierarchyPath,
    disposition: PlanningReviewDispositionInput,
    recorded_sequence: u64,
    invalidated_sequence: Option<u64>,
    authored_clean: bool,
}

#[derive(Debug)]
struct ReportLink {
    finding_id: CanonicalUuid,
    finding_scope: HierarchyPath,
    ordinal: u64,
}

pub(super) async fn read_review_status(
    database: &Database,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    page: ReviewPageInput,
) -> Result<ReviewStatusCapture, ReviewStatusError> {
    let page = NormalizedReviewPage::try_from(page)?;
    let mut connection = database.connect()?;
    let transaction = begin_deferred_read(&mut connection).await?;
    let result = read_in_transaction(&transaction, workspace_id, scope, &page).await;
    match result {
        Ok(capture) => {
            transaction.commit().await?;
            Ok(capture)
        }
        Err(error) => {
            transaction.rollback().await?;
            Err(error)
        }
    }
}

pub(super) async fn read_review_status_in_transaction(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    page: ReviewPageInput,
) -> Result<ReviewStatusCapture, ReviewStatusError> {
    let page = NormalizedReviewPage::try_from(page)?;
    read_in_transaction(transaction, workspace_id, scope, &page).await
}

async fn read_in_transaction(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    page: &NormalizedReviewPage,
) -> Result<ReviewStatusCapture, ReviewStatusError> {
    let review_cursor = read_role_cursor(transaction, workspace_id).await?;
    if let Some(expected) = page.review_cursor
        && expected != review_cursor
    {
        return Err(ReviewStatusError::StaleReviewCursor {
            expected,
            observed: review_cursor,
        });
    }

    let findings = read_finding_rows(transaction, workspace_id, scope, review_cursor).await?;
    validate_item_cursor(page.finding_after.as_ref(), &findings, |row| {
        &row.finding_id
    })?;
    let evidence = read_evidence_rows(transaction, workspace_id, scope, review_cursor).await?;
    validate_item_cursor(page.evidence_after.as_ref(), &evidence, |row| {
        &row.evidence_id
    })?;

    let mut current = findings
        .iter()
        .filter(|row| row.invalidated_sequence.is_none())
        .collect::<Vec<_>>();
    current.sort_by(|left, right| {
        (left.recorded_sequence, left.finding_id.as_str())
            .cmp(&(right.recorded_sequence, right.finding_id.as_str()))
    });
    let finding_count = u64::try_from(current.len())
        .map_err(|_| ReviewStatusError::Corrupt("finding count overflow".to_owned()))?;
    let summary_rows = current.into_iter().take(SUMMARY_LIMIT).collect::<Vec<_>>();
    let summary = read_summary_views(transaction, &summary_rows).await?;

    let finding_page_rows =
        select_page(&findings, page.finding_after.as_ref(), page.limit, |row| {
            &row.finding_id
        });
    let finding_next_after = next_after(&finding_page_rows, page.limit, |row| &row.finding_id);
    let finding_items = read_finding_views(
        transaction,
        &finding_page_rows[..finding_page_rows.len().min(page.limit)],
    )
    .await?;

    let evidence_page_rows =
        select_page(&evidence, page.evidence_after.as_ref(), page.limit, |row| {
            &row.evidence_id
        });
    let evidence_next_after = next_after(&evidence_page_rows, page.limit, |row| &row.evidence_id);
    let evidence_items = evidence_page_rows
        .iter()
        .take(page.limit)
        .map(|row| ReviewEvidenceView {
            evidence_id: row.evidence_id.0.clone(),
            snapshot_id: row.snapshot_id.0.clone(),
            disposition: row.disposition,
            recorded_sequence: row.recorded_sequence,
            state: row.state(),
            matching_finding_ids: row.matching_finding_ids.clone(),
            invalidated_sequence: row.invalidated_sequence,
        })
        .collect();

    let current_clean_evidence_count = evidence
        .iter()
        .filter(|row| {
            row.invalidated_sequence.is_none()
                && row.disposition == PlanningReviewDispositionInput::Clean
        })
        .count();
    let current_changes_requested_evidence_count = evidence
        .iter()
        .filter(|row| {
            row.invalidated_sequence.is_none()
                && row.disposition == PlanningReviewDispositionInput::ChangesRequested
        })
        .count();

    Ok(ReviewStatusCapture {
        findings: summary,
        finding_count,
        findings_truncated: finding_count > SUMMARY_LIMIT as u64,
        current_clean_evidence_count: u64::try_from(current_clean_evidence_count)
            .map_err(|_| ReviewStatusError::Corrupt("clean evidence count overflow".to_owned()))?,
        current_changes_requested_evidence_count: u64::try_from(
            current_changes_requested_evidence_count,
        )
        .map_err(|_| {
            ReviewStatusError::Corrupt("changes-requested evidence count overflow".to_owned())
        })?,
        review_records: ReviewRecordsView {
            review_cursor,
            findings: ReviewFindingPageView {
                items: finding_items,
                total: u64::try_from(findings.len()).map_err(|_| {
                    ReviewStatusError::Corrupt("finding page total overflow".to_owned())
                })?,
                next_after: finding_next_after,
            },
            evidence: ReviewEvidencePageView {
                items: evidence_items,
                total: u64::try_from(evidence.len()).map_err(|_| {
                    ReviewStatusError::Corrupt("evidence page total overflow".to_owned())
                })?,
                next_after: evidence_next_after,
            },
        },
    })
}

fn validate_item_cursor<T>(
    cursor: Option<&CanonicalUuid>,
    rows: &[T],
    identity: impl Fn(&T) -> &CanonicalUuid,
) -> Result<(), ReviewStatusError> {
    if let Some(cursor) = cursor
        && !rows.iter().any(|row| identity(row) == cursor)
    {
        return Err(ReviewStatusError::InvalidInput(
            "item cursor does not identify a record in the selected scope".to_owned(),
        ));
    }
    Ok(())
}

fn select_page<'a, T>(
    rows: &'a [T],
    after: Option<&CanonicalUuid>,
    limit: usize,
    identity: impl Fn(&T) -> &CanonicalUuid,
) -> Vec<&'a T> {
    rows.iter()
        .filter(|row| after.is_none_or(|after| identity(row).as_str() > after.as_str()))
        .take(limit + 1)
        .collect()
}

fn next_after<T>(
    rows: &[&T],
    limit: usize,
    identity: impl Fn(&T) -> &CanonicalUuid,
) -> Option<String> {
    (rows.len() > limit).then(|| identity(rows[limit - 1]).as_str().to_owned())
}

async fn read_role_cursor(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
) -> Result<u64, ReviewStatusError> {
    let mut rows = transaction
        .sql_query(
            "SELECT COALESCE(MAX(last_workspace_sequence), 0)
             FROM coordination_role_projection_metadata WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        ReviewStatusError::Corrupt("role cursor query returned no row".to_owned())
    })?;
    from_i64(row.get::<i64>(0)?, "role cursor")
}

async fn read_finding_rows(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    review_cursor: u64,
) -> Result<Vec<FindingRow>, ReviewStatusError> {
    let mut rows = transaction
        .sql_query(
            "SELECT finding.finding_id, finding.finding_kind,
                    finding.snapshot_id, finding.revision_id, finding.section_id,
                    finding.assignment_id, finding.severity, finding.disposition,
                    finding.recorded_sequence, finding.invalidated_sequence,
                    revision.entity_path, revision.revision_path,
                    assignment.target_path, association.evidence_id,
                    CASE WHEN finding.revision_id IS NULL THEN 0 ELSE EXISTS (
                        SELECT 1 FROM coordination_planning_snapshots snapshot
                        JOIN coordination_snapshot_revisions selection
                          ON selection.snapshot_id = snapshot.snapshot_id
                        WHERE snapshot.workspace_id = finding.workspace_id
                          AND snapshot.snapshot_id = finding.snapshot_id
                          AND selection.revision_id = finding.revision_id
                          AND selection.entity_path = revision.entity_path
                    ) END,
                    CASE WHEN finding.section_id IS NULL THEN 0 ELSE EXISTS (
                        SELECT 1 FROM coordination_revision_sections section
                        JOIN coordination_document_sections mutable
                          ON mutable.workspace_id = revision.workspace_id
                         AND mutable.document_id = revision.document_id
                         AND mutable.section_id = section.section_id
                        WHERE section.revision_id = finding.revision_id
                          AND section.section_id = finding.section_id
                    ) END,
                    revision.revision_id, revision.revision_number,
                    CASE WHEN finding.revision_id IS NULL THEN 0 ELSE EXISTS (
                        SELECT 1 FROM coordination_document_projection document
                        JOIN coordination_entity_projection entity
                          ON entity.workspace_id = document.workspace_id
                         AND entity.entity_id = document.entity_id
                        WHERE document.workspace_id = finding.workspace_id
                          AND document.document_id = revision.document_id
                          AND entity.canonical_path = revision.entity_path
                    ) END
             FROM coordination_findings finding
             LEFT JOIN coordination_document_revisions revision
               ON revision.workspace_id = finding.workspace_id
              AND revision.revision_id = finding.revision_id
             LEFT JOIN coordination_assignments assignment
               ON assignment.workspace_id = finding.workspace_id
              AND assignment.assignment_id = finding.assignment_id
             LEFT JOIN coordination_planning_review_report_findings association
               ON association.workspace_id = finding.workspace_id
              AND association.finding_id = finding.finding_id
             WHERE finding.workspace_id = ?
             ORDER BY finding.finding_id COLLATE BINARY",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await? {
        let finding_id = CanonicalUuid::parse_stored(row.get::<String>(0)?, "finding_id")?;
        let kind = parse_finding_kind(&row.get::<String>(1)?)?;
        let snapshot_id = parse_optional_uuid(row.get::<Option<String>>(2)?, "snapshot_id")?;
        let revision_id = parse_optional_uuid(row.get::<Option<String>>(3)?, "revision_id")?;
        let section_id = parse_optional_uuid(row.get::<Option<String>>(4)?, "section_id")?;
        let assignment_id = parse_optional_uuid(row.get::<Option<String>>(5)?, "assignment_id")?;
        let severity = parse_finding_severity(&row.get::<String>(6)?)?;
        let disposition = parse_finding_disposition(&row.get::<String>(7)?)?;
        let recorded_sequence = from_i64(row.get::<i64>(8)?, "finding recorded_sequence")?;
        let invalidated_sequence = parse_optional_sequence(
            row.get::<Option<i64>>(9)?,
            recorded_sequence,
            review_cursor,
            "finding invalidated_sequence",
        )?;
        validate_recorded_sequence(recorded_sequence, review_cursor, "finding")?;
        let revision_entity_path = row.get::<Option<String>>(10)?;
        let revision_path = row.get::<Option<String>>(11)?;
        let assignment_path = row.get::<Option<String>>(12)?;
        let evidence_id = parse_optional_uuid(row.get::<Option<String>>(13)?, "evidence_id")?;
        let revision_in_snapshot = row.get::<i64>(14)? == 1;
        let section_in_revision = row.get::<i64>(15)? == 1;
        let persisted_revision_id =
            parse_optional_uuid(row.get::<Option<String>>(16)?, "persisted revision_id")?;
        let revision_number = row
            .get::<Option<i64>>(17)?
            .map(|value| from_i64(value, "persisted revision_number"))
            .transpose()?;
        let revision_lineage_valid = row.get::<i64>(18)? == 1;

        let (path, revision_path) = match kind {
            FindingKindInput::Planning => {
                if snapshot_id.is_none()
                    || revision_id.is_none()
                    || section_id.is_none()
                    || revision_entity_path.is_none()
                    || revision_path.is_none()
                    || persisted_revision_id.is_none()
                    || revision_number.is_none()
                    || !revision_in_snapshot
                    || !section_in_revision
                    || !revision_lineage_valid
                {
                    return Err(ReviewStatusError::Corrupt(format!(
                        "planning finding '{}' has invalid snapshot/revision/section bindings",
                        finding_id.as_str()
                    )));
                }
                if assignment_id.is_some() != assignment_path.is_some() {
                    return Err(ReviewStatusError::Corrupt(format!(
                        "planning finding '{}' has an invalid assignment binding",
                        finding_id.as_str()
                    )));
                }
                if revision_id != persisted_revision_id {
                    return Err(ReviewStatusError::Corrupt(format!(
                        "planning finding '{}' has an inconsistent revision identity",
                        finding_id.as_str()
                    )));
                }
                let path = parse_stored_path(
                    &revision_entity_path.expect("validated planning entity path"),
                    "finding revision entity path",
                )?;
                let revision_path = parse_stored_revision_path(
                    &revision_path.expect("validated planning revision path"),
                    "finding revision path",
                )?;
                if revision_path.document() != &path
                    || u64::from(revision_path.revision().get())
                        != revision_number.expect("validated planning revision number")
                {
                    return Err(ReviewStatusError::Corrupt(format!(
                        "planning finding '{}' has an inconsistent revision path",
                        finding_id.as_str()
                    )));
                }
                (path, Some(revision_path))
            }
            FindingKindInput::Implementation => {
                if snapshot_id.is_some()
                    || revision_id.is_some()
                    || section_id.is_some()
                    || revision_entity_path.is_some()
                    || revision_path.is_some()
                    || persisted_revision_id.is_some()
                    || revision_number.is_some()
                    || revision_lineage_valid
                    || assignment_id.is_none()
                    || assignment_path.is_none()
                    || evidence_id.is_some()
                {
                    return Err(ReviewStatusError::Corrupt(format!(
                        "implementation finding '{}' has invalid bindings",
                        finding_id.as_str()
                    )));
                }
                (
                    parse_stored_path(
                        &assignment_path.expect("validated implementation path"),
                        "finding path",
                    )?,
                    None,
                )
            }
        };
        if path != *scope && !path.is_descendant_of(scope) {
            continue;
        }
        result.push(FindingRow {
            finding_id,
            path,
            kind,
            snapshot_id,
            revision_path,
            section_id,
            assignment_id,
            evidence_id,
            severity,
            disposition,
            recorded_sequence,
            invalidated_sequence,
        });
    }
    Ok(result)
}

async fn read_evidence_rows(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    review_cursor: u64,
) -> Result<Vec<EvidenceRow>, ReviewStatusError> {
    let mut rows = transaction
        .sql_query(
            "SELECT evidence.evidence_id, evidence.snapshot_id, snapshot.scope_path,
                    evidence.disposition, evidence.recorded_sequence,
                    evidence.invalidated_sequence,
                    CASE WHEN authored.sequence IS NULL THEN 0 ELSE 1 END
             FROM coordination_planning_review_evidence evidence
             LEFT JOIN coordination_planning_snapshots snapshot
              ON snapshot.workspace_id = evidence.workspace_id
              AND snapshot.snapshot_id = evidence.snapshot_id
             LEFT JOIN coordination_role_events authored
               ON authored.workspace_id = evidence.workspace_id
              AND authored.sequence = evidence.recorded_sequence
              AND authored.command_kind = 'planning_snapshot_accepted_with_review'
             WHERE evidence.workspace_id = ?
             ORDER BY evidence.evidence_id COLLATE BINARY",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut bases = Vec::new();
    while let Some(row) = rows.next().await? {
        let evidence_id = CanonicalUuid::parse_stored(row.get::<String>(0)?, "evidence_id")?;
        let snapshot_id = CanonicalUuid::parse_stored(row.get::<String>(1)?, "snapshot_id")?;
        let snapshot_scope_text = row.get::<Option<String>>(2)?.ok_or_else(|| {
            ReviewStatusError::Corrupt(format!(
                "evidence '{}' references a missing snapshot",
                evidence_id.as_str()
            ))
        })?;
        let snapshot_scope = parse_stored_path(&snapshot_scope_text, "snapshot scope")?;
        let disposition = parse_evidence_disposition(&row.get::<String>(3)?)?;
        let recorded_sequence = from_i64(row.get::<i64>(4)?, "evidence recorded_sequence")?;
        validate_recorded_sequence(recorded_sequence, review_cursor, "evidence")?;
        let invalidated_sequence = parse_optional_sequence(
            row.get::<Option<i64>>(5)?,
            recorded_sequence,
            review_cursor,
            "evidence invalidated_sequence",
        )?;
        let authored_clean = row.get::<i64>(6)? == 1;
        if authored_clean && disposition != PlanningReviewDispositionInput::Clean {
            return Err(ReviewStatusError::Corrupt(format!(
                "evidence '{}' has invalid authored-clean provenance",
                evidence_id.as_str()
            )));
        }
        bases.push(EvidenceBase {
            evidence_id,
            snapshot_id,
            snapshot_scope,
            disposition,
            recorded_sequence,
            invalidated_sequence,
            authored_clean,
        });
    }

    let links = read_report_links(transaction, workspace_id).await?;
    let mut result = Vec::new();
    for base in bases {
        let report_links = links
            .get(base.evidence_id.as_str())
            .map_or(&[][..], Vec::as_slice);
        validate_report_links(&base, report_links)?;
        let matching_finding_ids = report_links
            .iter()
            .filter(|link| {
                link.finding_scope == *scope || link.finding_scope.is_descendant_of(scope)
            })
            .map(|link| link.finding_id.as_str().to_owned())
            .collect::<Vec<_>>();
        let belongs = match base.disposition {
            PlanningReviewDispositionInput::Clean if base.authored_clean => {
                base.snapshot_scope == *scope
                    || (scope.is_descendant_of(&base.snapshot_scope)
                        && snapshot_selects_scope(
                            transaction,
                            workspace_id,
                            base.snapshot_id.as_str(),
                            scope,
                        )
                        .await?)
            }
            PlanningReviewDispositionInput::Clean => base.snapshot_scope == *scope,
            PlanningReviewDispositionInput::ChangesRequested if report_links.is_empty() => {
                base.snapshot_scope == *scope
            }
            PlanningReviewDispositionInput::ChangesRequested => !matching_finding_ids.is_empty(),
        };
        if belongs {
            result.push(EvidenceRow {
                evidence_id: base.evidence_id,
                snapshot_id: base.snapshot_id,
                disposition: base.disposition,
                recorded_sequence: base.recorded_sequence,
                invalidated_sequence: base.invalidated_sequence,
                matching_finding_ids,
            });
        }
    }
    result.sort_by(|left, right| left.evidence_id.as_str().cmp(right.evidence_id.as_str()));
    Ok(result)
}

async fn snapshot_selects_scope(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    snapshot_id: &str,
    scope: &HierarchyPath,
) -> Result<bool, ReviewStatusError> {
    let mut rows = transaction
        .sql_query(
            "SELECT 1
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
             WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?
               AND selection.entity_path = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_owned()),
                Value::Text(scope.to_string()),
            ],
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

async fn read_report_links(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
) -> Result<BTreeMap<String, Vec<ReportLink>>, ReviewStatusError> {
    let mut rows = transaction
        .sql_query(
            "SELECT association.evidence_id, association.finding_id, association.ordinal,
                    evidence.snapshot_id, finding.snapshot_id, finding.finding_kind,
                    revision.entity_path
             FROM coordination_planning_review_report_findings association
             LEFT JOIN coordination_planning_review_evidence evidence
               ON evidence.workspace_id = association.workspace_id
              AND evidence.evidence_id = association.evidence_id
             LEFT JOIN coordination_findings finding
               ON finding.workspace_id = association.workspace_id
              AND finding.finding_id = association.finding_id
             LEFT JOIN coordination_document_revisions revision
               ON revision.workspace_id = finding.workspace_id
              AND revision.revision_id = finding.revision_id
             WHERE association.workspace_id = ?
             ORDER BY association.evidence_id COLLATE BINARY, association.ordinal",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut result = BTreeMap::<String, Vec<ReportLink>>::new();
    while let Some(row) = rows.next().await? {
        let evidence_id = CanonicalUuid::parse_stored(row.get::<String>(0)?, "link evidence_id")?;
        let finding_id = CanonicalUuid::parse_stored(row.get::<String>(1)?, "link finding_id")?;
        let ordinal = from_i64(row.get::<i64>(2)?, "report ordinal")?;
        let evidence_snapshot = row.get::<Option<String>>(3)?;
        let finding_snapshot = row.get::<Option<String>>(4)?;
        let finding_kind = row.get::<Option<String>>(5)?;
        let finding_scope = row.get::<Option<String>>(6)?;
        if evidence_snapshot.is_none()
            || evidence_snapshot != finding_snapshot
            || finding_kind.as_deref() != Some("planning")
            || finding_scope.is_none()
        {
            return Err(ReviewStatusError::Corrupt(format!(
                "report link for evidence '{}' has invalid persistence bindings",
                evidence_id.as_str()
            )));
        }
        result
            .entry(evidence_id.into_string())
            .or_default()
            .push(ReportLink {
                finding_id,
                finding_scope: parse_stored_path(
                    &finding_scope.expect("validated report finding scope"),
                    "report finding scope",
                )?,
                ordinal,
            });
    }
    Ok(result)
}

fn validate_report_links(
    evidence: &EvidenceBase,
    links: &[ReportLink],
) -> Result<(), ReviewStatusError> {
    if evidence.disposition == PlanningReviewDispositionInput::Clean && !links.is_empty() {
        return Err(ReviewStatusError::Corrupt(format!(
            "clean evidence '{}' has report finding links",
            evidence.evidence_id.as_str()
        )));
    }
    if links.len() > 64 {
        return Err(ReviewStatusError::Corrupt(format!(
            "evidence '{}' exceeds the report finding bound",
            evidence.evidence_id.as_str()
        )));
    }
    for (index, link) in links.iter().enumerate() {
        let expected = u64::try_from(index + 1)
            .map_err(|_| ReviewStatusError::Corrupt("report ordinal overflow".to_owned()))?;
        if link.ordinal != expected {
            return Err(ReviewStatusError::Corrupt(format!(
                "evidence '{}' has non-contiguous report ordinals",
                evidence.evidence_id.as_str()
            )));
        }
    }
    Ok(())
}

async fn read_summary_views(
    transaction: &Transaction<'_>,
    rows: &[&FindingRow],
) -> Result<Vec<FindingStatusView>, ReviewStatusError> {
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let (summary, _) = read_authored_finding(transaction, &row.finding_id, false).await?;
        result.push(FindingStatusView {
            finding_id: row.finding_id.as_str().to_owned(),
            path: row.path.to_string(),
            kind: row.kind,
            severity: row.severity,
            summary,
            disposition: row.disposition,
        });
    }
    Ok(result)
}

async fn read_finding_views(
    transaction: &Transaction<'_>,
    rows: &[&FindingRow],
) -> Result<Vec<ReviewFindingView>, ReviewStatusError> {
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let (summary, detail) = read_authored_finding(transaction, &row.finding_id, true).await?;
        result.push(ReviewFindingView {
            finding_id: row.finding_id.as_str().to_owned(),
            path: row.path.to_string(),
            kind: row.kind,
            assignment_id: row.assignment_id.as_ref().map(|id| id.as_str().to_owned()),
            evidence_id: row.evidence_id.as_ref().map(|id| id.as_str().to_owned()),
            severity: row.severity,
            summary,
            detail,
            disposition: row.disposition,
            recorded_sequence: row.recorded_sequence,
            state: row.state(),
            invalidated_sequence: row.invalidated_sequence,
            snapshot_id: row.snapshot_id.as_ref().map(|id| id.as_str().to_owned()),
            revision_path: row.revision_path.as_ref().map(ToString::to_string),
            section_id: row.section_id.as_ref().map(|id| id.as_str().to_owned()),
        });
    }
    Ok(result)
}

async fn read_authored_finding(
    transaction: &Transaction<'_>,
    finding_id: &CanonicalUuid,
    include_detail: bool,
) -> Result<(String, String), ReviewStatusError> {
    let mut rows = transaction
        .sql_query(
            "SELECT summary, detail FROM coordination_findings WHERE finding_id = ? LIMIT 2",
            vec![Value::Text(finding_id.as_str().to_owned())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        ReviewStatusError::Corrupt(format!(
            "bounded finding '{}' disappeared during read",
            finding_id.as_str()
        ))
    })?;
    let summary = row.get::<String>(0)?;
    let detail = if include_detail {
        row.get::<String>(1)?
    } else {
        String::new()
    };
    if rows.next().await?.is_some() {
        return Err(ReviewStatusError::Corrupt(format!(
            "finding identity '{}' is not unique",
            finding_id.as_str()
        )));
    }
    Ok((summary, detail))
}

fn parse_optional_uuid(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<CanonicalUuid>, ReviewStatusError> {
    value
        .map(|value| CanonicalUuid::parse_stored(value, field))
        .transpose()
}

fn parse_stored_path(value: &str, field: &'static str) -> Result<HierarchyPath, ReviewStatusError> {
    HierarchyPath::parse(value)
        .map_err(|error| ReviewStatusError::Corrupt(format!("invalid {field}: {error}")))
}

fn parse_stored_revision_path(
    value: &str,
    field: &'static str,
) -> Result<RevisionPath, ReviewStatusError> {
    RevisionPath::parse(value)
        .map_err(|error| ReviewStatusError::Corrupt(format!("invalid {field}: {error}")))
}

fn validate_recorded_sequence(
    sequence: u64,
    review_cursor: u64,
    record: &'static str,
) -> Result<(), ReviewStatusError> {
    if sequence == 0 || sequence > review_cursor {
        return Err(ReviewStatusError::Corrupt(format!(
            "{record} recorded sequence is outside the current role cursor"
        )));
    }
    Ok(())
}

fn parse_optional_sequence(
    value: Option<i64>,
    recorded: u64,
    review_cursor: u64,
    field: &'static str,
) -> Result<Option<u64>, ReviewStatusError> {
    value
        .map(|value| {
            let sequence = from_i64(value, field)?;
            if sequence < recorded || sequence > review_cursor {
                return Err(ReviewStatusError::Corrupt(format!(
                    "{field} is inconsistent with the record sequence and role cursor"
                )));
            }
            Ok(sequence)
        })
        .transpose()
}

fn from_i64(value: i64, field: &'static str) -> Result<u64, ReviewStatusError> {
    u64::try_from(value).map_err(|_| ReviewStatusError::Corrupt(format!("{field} is negative")))
}

fn parse_finding_kind(value: &str) -> Result<FindingKindInput, ReviewStatusError> {
    match value {
        "planning" => Ok(FindingKindInput::Planning),
        "implementation" => Ok(FindingKindInput::Implementation),
        _ => Err(ReviewStatusError::Corrupt(format!(
            "unknown finding kind '{value}'"
        ))),
    }
}

fn parse_finding_severity(value: &str) -> Result<FindingSeverityInput, ReviewStatusError> {
    match value {
        "low" => Ok(FindingSeverityInput::Low),
        "medium" => Ok(FindingSeverityInput::Medium),
        "high" => Ok(FindingSeverityInput::High),
        "critical" => Ok(FindingSeverityInput::Critical),
        _ => Err(ReviewStatusError::Corrupt(format!(
            "unknown finding severity '{value}'"
        ))),
    }
}

fn parse_finding_disposition(value: &str) -> Result<FindingDispositionInput, ReviewStatusError> {
    match value {
        "open" => Ok(FindingDispositionInput::Open),
        "resolved" => Ok(FindingDispositionInput::Resolved),
        "rejected" => Ok(FindingDispositionInput::Rejected),
        _ => Err(ReviewStatusError::Corrupt(format!(
            "unknown finding disposition '{value}'"
        ))),
    }
}

fn parse_evidence_disposition(
    value: &str,
) -> Result<PlanningReviewDispositionInput, ReviewStatusError> {
    match value {
        "clean" => Ok(PlanningReviewDispositionInput::Clean),
        "changes_requested" => Ok(PlanningReviewDispositionInput::ChangesRequested),
        _ => Err(ReviewStatusError::Corrupt(format!(
            "unknown review evidence disposition '{value}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use turso::Value;

    use super::{NormalizedReviewPage, ReviewStatusError, read_review_status};
    use crate::coordination::{
        domain::WorkspaceId,
        path::HierarchyPath,
        role::{ReviewPageInput, ReviewRecordStateInput},
        store::CoordinationStore,
        transaction_boundary::StoreSql as _,
    };

    struct Fixture {
        store: CoordinationStore,
        workspace_id: WorkspaceId,
        scope: HierarchyPath,
        sibling: HierarchyPath,
        project: HierarchyPath,
        snapshot_id: String,
        child_revision_id: String,
        child_section_id: String,
        sibling_revision_id: String,
        sibling_section_id: String,
        assignment_id: String,
    }

    fn id(value: u64) -> String {
        format!("018f0000-0000-7000-8000-{value:012x}")
    }

    fn page(
        finding_after: Option<String>,
        evidence_after: Option<String>,
        limit: u16,
        review_cursor: Option<u64>,
    ) -> ReviewPageInput {
        ReviewPageInput {
            finding_after,
            evidence_after,
            limit,
            review_cursor,
        }
    }

    async fn fixture() -> Fixture {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("v6 fixture store");
        let workspace_id = WorkspaceId::parse(id(1)).expect("workspace ID");
        let project = HierarchyPath::parse("P01").expect("project path");
        let scope = HierarchyPath::parse("P01/I01").expect("child path");
        let sibling = HierarchyPath::parse("P01/I02").expect("sibling path");
        let snapshot_id = id(2);
        let child_revision_id = id(3);
        let child_section_id = id(4);
        let sibling_revision_id = id(5);
        let sibling_section_id = id(6);
        let assignment_id = id(7);
        let connection = store.database.connect().expect("fixture connection");
        connection
            .sql_execute_batch(
                "INSERT INTO coordination_role_projection_metadata (
                    workspace_id, last_workspace_sequence, last_event_sequence
                 ) VALUES ('018f0000-0000-7000-8000-000000000001', 1024, 1024);
                 INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 ) VALUES (
                    '018f0000-0000-7000-8000-000000000002',
                    '018f0000-0000-7000-8000-000000000001', 'P01',
                    'sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 1
                 );
                 INSERT INTO coordination_entity_projection (
                    entity_id, workspace_id, kind, parent_entity_id, owner_key,
                    canonical_path, numeric_code, title, archived, last_sequence
                 ) VALUES
                    ('018f0000-0000-7000-8000-000000000020',
                     '018f0000-0000-7000-8000-000000000001', 'project', NULL,
                     'workspace', 'P01', 1, 'project', 0, 1),
                    ('018f0000-0000-7000-8000-000000000021',
                     '018f0000-0000-7000-8000-000000000001', 'initiative',
                     '018f0000-0000-7000-8000-000000000020',
                     '018f0000-0000-7000-8000-000000000020',
                     'P01/I01', 1, 'child', 0, 1),
                    ('018f0000-0000-7000-8000-000000000022',
                     '018f0000-0000-7000-8000-000000000001', 'initiative',
                     '018f0000-0000-7000-8000-000000000020',
                     '018f0000-0000-7000-8000-000000000020',
                     'P01/I02', 2, 'sibling', 0, 1);
                 INSERT INTO coordination_document_projection (
                    document_id, workspace_id, entity_id, generation, title, last_sequence
                 ) VALUES
                    ('018f0000-0000-7000-8000-000000000030',
                     '018f0000-0000-7000-8000-000000000001',
                     '018f0000-0000-7000-8000-000000000021', 1, 'child', 1),
                    ('018f0000-0000-7000-8000-000000000050',
                     '018f0000-0000-7000-8000-000000000001',
                     '018f0000-0000-7000-8000-000000000022', 1, 'sibling', 1);
                 INSERT INTO coordination_document_sections (
                    section_id, workspace_id, document_id, parent_section_id,
                    ordinal, heading, body, section_kind, archived, last_sequence
                 ) VALUES
                    ('018f0000-0000-7000-8000-000000000004',
                     '018f0000-0000-7000-8000-000000000001',
                     '018f0000-0000-7000-8000-000000000030', NULL, 1,
                     'child section', 'body', 'narrative', 0, 1),
                    ('018f0000-0000-7000-8000-000000000006',
                     '018f0000-0000-7000-8000-000000000001',
                     '018f0000-0000-7000-8000-000000000050', NULL, 1,
                     'sibling section', 'body', 'narrative', 0, 1);
                 INSERT INTO coordination_document_revisions (
                    revision_id, workspace_id, document_id, revision_number, revision_path,
                    entity_path, title, content_digest, published_sequence
                 ) VALUES
                    ('018f0000-0000-7000-8000-000000000003',
                     '018f0000-0000-7000-8000-000000000001',
                     '018f0000-0000-7000-8000-000000000030', 1, 'P01/I01/V01',
                     'P01/I01', 'child',
                     'sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', 1),
                    ('018f0000-0000-7000-8000-000000000005',
                     '018f0000-0000-7000-8000-000000000001',
                     '018f0000-0000-7000-8000-000000000050', 1, 'P01/I02/V01',
                     'P01/I02', 'sibling',
                     'sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc', 1);
                 INSERT INTO coordination_revision_sections (
                    revision_id, section_id, parent_section_id, ordinal, heading, body,
                    section_kind, archived
                 ) VALUES
                    ('018f0000-0000-7000-8000-000000000003',
                     '018f0000-0000-7000-8000-000000000004', NULL, 1,
                     'child section', 'body', 'requirements', 0),
                    ('018f0000-0000-7000-8000-000000000005',
                     '018f0000-0000-7000-8000-000000000006', NULL, 1,
                     'sibling section', 'body', 'requirements', 0);
                 INSERT INTO coordination_snapshot_revisions (snapshot_id, revision_id, entity_path)
                 VALUES
                    ('018f0000-0000-7000-8000-000000000002',
                     '018f0000-0000-7000-8000-000000000003', 'P01/I01'),
                    ('018f0000-0000-7000-8000-000000000002',
                     '018f0000-0000-7000-8000-000000000005', 'P01/I02');
                 INSERT INTO coordination_assignments (
                    assignment_id, workspace_id, target_path, generation, role, action_kind,
                    state, context_digest, planning_snapshot_id, git_basis_id, last_sequence
                 ) VALUES (
                    '018f0000-0000-7000-8000-000000000007',
                    '018f0000-0000-7000-8000-000000000001', 'P01/I01', 1,
                    'reviewer', 'review', 'completed',
                    'sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd',
                    '018f0000-0000-7000-8000-000000000002',
                    '018f0000-0000-7000-8000-000000000070', 1
                 );",
            )
            .await
            .expect("base review fixture");
        Fixture {
            store,
            workspace_id,
            scope,
            sibling,
            project,
            snapshot_id,
            child_revision_id,
            child_section_id,
            sibling_revision_id,
            sibling_section_id,
            assignment_id,
        }
    }

    async fn insert_implementation_finding(fixture: &Fixture, finding_id: &str, sequence: u64) {
        let connection = fixture
            .store
            .database
            .connect()
            .expect("finding connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high', ?, ?,
                           'open', ?, NULL)",
                vec![
                    Value::Text(finding_id.to_owned()),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(fixture.assignment_id.clone()),
                    Value::Text(format!("summary {sequence}")),
                    Value::Text(format!("detail {sequence}")),
                    Value::Integer(i64::try_from(sequence).expect("fixture sequence")),
                ],
            )
            .await
            .expect("implementation finding");
    }

    async fn insert_planning_finding(
        fixture: &Fixture,
        finding_id: &str,
        sibling: bool,
        assignment_id: Option<&str>,
        sequence: u64,
    ) {
        let (revision_id, section_id) = if sibling {
            (&fixture.sibling_revision_id, &fixture.sibling_section_id)
        } else {
            (&fixture.child_revision_id, &fixture.child_section_id)
        };
        let connection = fixture
            .store
            .database
            .connect()
            .expect("finding connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, 'planning', ?, ?, ?, ?, 'medium', ?, ?, 'open', ?, NULL)",
                vec![
                    Value::Text(finding_id.to_owned()),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(fixture.snapshot_id.clone()),
                    Value::Text(revision_id.clone()),
                    Value::Text(section_id.clone()),
                    assignment_id.map_or(Value::Null, |value| Value::Text(value.to_owned())),
                    Value::Text(format!("summary {sequence}")),
                    Value::Text(format!("detail {sequence}")),
                    Value::Integer(i64::try_from(sequence).expect("fixture sequence")),
                ],
            )
            .await
            .expect("planning finding");
    }

    async fn insert_evidence(
        fixture: &Fixture,
        evidence_id: &str,
        disposition: &str,
        sequence: u64,
    ) {
        insert_evidence_for_snapshot(
            fixture,
            evidence_id,
            disposition,
            sequence,
            &fixture.snapshot_id,
        )
        .await;
    }

    async fn insert_evidence_for_snapshot(
        fixture: &Fixture,
        evidence_id: &str,
        disposition: &str,
        sequence: u64,
        snapshot_id: &str,
    ) {
        let connection = fixture
            .store
            .database
            .connect()
            .expect("evidence connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_review_evidence (
                    evidence_id, workspace_id, snapshot_id, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, ?, ?, ?, NULL)",
                vec![
                    Value::Text(evidence_id.to_owned()),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(snapshot_id.to_owned()),
                    Value::Text(disposition.to_owned()),
                    Value::Integer(i64::try_from(sequence).expect("fixture sequence")),
                ],
            )
            .await
            .expect("review evidence");
    }

    async fn link(fixture: &Fixture, evidence_id: &str, finding_id: &str, ordinal: u64) {
        let connection = fixture.store.database.connect().expect("link connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_review_report_findings (
                    workspace_id, evidence_id, finding_id, ordinal
                 ) VALUES (?, ?, ?, ?)",
                vec![
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(evidence_id.to_owned()),
                    Value::Text(finding_id.to_owned()),
                    Value::Integer(i64::try_from(ordinal).expect("fixture ordinal")),
                ],
            )
            .await
            .expect("report link");
    }

    async fn assert_corrupt_finding_update(update: &str) {
        let fixture = fixture().await;
        insert_implementation_finding(&fixture, &id(500), 1).await;
        fixture
            .store
            .database
            .connect()
            .expect("corrupt update connection")
            .sql_execute_batch(update)
            .await
            .expect("corrupt finding update");
        let error = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            ReviewPageInput::default(),
        )
        .await
        .expect_err("corrupt stored finding");
        assert!(matches!(error, ReviewStatusError::Corrupt(_)));
    }

    #[tokio::test]
    async fn review_status_rejects_invalid_persisted_planning_revision_paths() {
        for revision_path in ["P01/I01/V1", "P01/I03/V01", "P01/I01/V02"] {
            let fixture = fixture().await;
            insert_planning_finding(&fixture, &id(500), false, None, 1).await;
            let connection = fixture
                .store
                .database
                .connect()
                .expect("corrupt revision connection");
            connection
                .sql_execute_batch("DROP TRIGGER coordination_document_revisions_no_update;")
                .await
                .expect("disable revision immutability for corruption fixture");
            connection
                .sql_execute(
                    "UPDATE coordination_document_revisions
                     SET revision_path = ?
                     WHERE revision_id = ?",
                    vec![
                        Value::Text(revision_path.to_owned()),
                        Value::Text(fixture.child_revision_id.clone()),
                    ],
                )
                .await
                .expect("corrupt persisted revision path");

            let error = read_review_status(
                &fixture.store.database,
                &fixture.workspace_id,
                &fixture.scope,
                ReviewPageInput::default(),
            )
            .await
            .expect_err("invalid persisted revision path must fail closed");

            assert!(matches!(error, ReviewStatusError::Corrupt(_)));
        }
    }

    #[tokio::test]
    async fn review_status_rejects_revision_section_outside_mutable_document_lineage() {
        let fixture = fixture().await;
        insert_planning_finding(&fixture, &id(500), false, None, 1).await;
        let changed = fixture
            .store
            .database
            .connect()
            .expect("corruption connection")
            .sql_execute(
                "UPDATE coordination_document_sections
                 SET document_id = ?
                 WHERE workspace_id = ? AND section_id = ?",
                vec![
                    Value::Text(id(999)),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(fixture.child_section_id.clone()),
                ],
            )
            .await
            .expect("rebound mutable section source");
        assert_eq!(changed, 1);

        let error = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            ReviewPageInput::default(),
        )
        .await
        .expect_err("review status must reject rebound planning section lineage");
        assert!(matches!(error, ReviewStatusError::Corrupt(_)));
    }

    #[tokio::test]
    async fn review_status_pages_are_independent_complete_and_canonical() {
        let fixture = fixture().await;
        let empty = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            ReviewPageInput::default(),
        )
        .await
        .expect("empty review capture");
        assert_eq!(empty.finding_count, 0);
        assert_eq!(empty.review_records.findings.total, 0);
        assert!(empty.review_records.findings.items.is_empty());
        assert_eq!(empty.review_records.findings.next_after, None);
        assert_eq!(empty.review_records.evidence.total, 0);
        assert!(empty.review_records.evidence.items.is_empty());
        assert_eq!(empty.review_records.evidence.next_after, None);

        insert_implementation_finding(&fixture, &id(1_000), 1).await;
        insert_evidence(&fixture, &id(2_000), "clean", 1).await;
        let single = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            ReviewPageInput::default(),
        )
        .await
        .expect("single-record pages");
        assert_eq!(single.review_records.findings.total, 1);
        assert_eq!(single.review_records.findings.items.len(), 1);
        assert_eq!(single.review_records.findings.next_after, None);
        assert_eq!(single.review_records.evidence.total, 1);
        assert_eq!(single.review_records.evidence.items.len(), 1);
        assert_eq!(single.review_records.evidence.next_after, None);

        for offset in 1..128_u64 {
            insert_implementation_finding(&fixture, &id(1_000 + offset), offset + 1).await;
            insert_evidence(&fixture, &id(2_000 + offset), "clean", offset + 1).await;
        }

        let exact_page = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            ReviewPageInput::default(),
        )
        .await
        .expect("exactly full pages");
        assert_eq!(exact_page.finding_count, 128);
        assert_eq!(exact_page.findings.len(), 128);
        assert!(!exact_page.findings_truncated);
        assert_eq!(exact_page.review_records.findings.total, 128);
        assert_eq!(exact_page.review_records.findings.items.len(), 128);
        assert_eq!(exact_page.review_records.findings.next_after, None);
        assert_eq!(exact_page.review_records.evidence.total, 128);
        assert_eq!(exact_page.review_records.evidence.items.len(), 128);
        assert_eq!(exact_page.review_records.evidence.next_after, None);
        assert_eq!(exact_page.current_clean_evidence_count, 128);

        insert_implementation_finding(&fixture, &id(1_128), 129).await;
        insert_evidence(&fixture, &id(2_128), "clean", 129).await;

        let first = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            ReviewPageInput::default(),
        )
        .await
        .expect("first bounded pages");
        assert_eq!(first.review_records.review_cursor, 1024);
        assert_eq!(first.finding_count, 129);
        assert_eq!(first.findings.len(), 128);
        assert!(first.findings_truncated);
        assert_eq!(first.review_records.findings.total, 129);
        assert_eq!(first.review_records.findings.items.len(), 128);
        assert_eq!(first.review_records.findings.next_after, Some(id(1_127)));
        assert_eq!(first.review_records.evidence.total, 129);
        assert_eq!(first.review_records.evidence.items.len(), 128);
        assert_eq!(first.review_records.evidence.next_after, Some(id(2_127)));
        assert_eq!(first.current_clean_evidence_count, 129);
        assert_eq!(first.current_changes_requested_evidence_count, 0);

        let finding_tail = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            page(Some(id(1_127)), None, 128, Some(1024)),
        )
        .await
        .expect("independent finding tail");
        assert_eq!(finding_tail.review_records.findings.total, 129);
        assert_eq!(finding_tail.review_records.findings.items.len(), 1);
        assert_eq!(finding_tail.review_records.findings.next_after, None);
        assert_eq!(finding_tail.review_records.evidence.items.len(), 128);
        assert_eq!(
            finding_tail.review_records.evidence.next_after,
            Some(id(2_127))
        );

        let evidence_tail = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            page(None, Some(id(2_127)), 1, Some(1024)),
        )
        .await
        .expect("independent evidence tail");
        assert_eq!(evidence_tail.review_records.findings.items.len(), 1);
        assert_eq!(
            evidence_tail.review_records.findings.next_after,
            Some(id(1_000))
        );
        assert_eq!(evidence_tail.review_records.evidence.total, 129);
        assert_eq!(evidence_tail.review_records.evidence.items.len(), 1);
        assert_eq!(evidence_tail.review_records.evidence.next_after, None);

        let walked_finding_ids = first
            .review_records
            .findings
            .items
            .iter()
            .chain(&finding_tail.review_records.findings.items)
            .map(|finding| finding.finding_id.clone())
            .collect::<Vec<_>>();
        let expected_finding_ids = (0..129_u64)
            .map(|offset| id(1_000 + offset))
            .collect::<BTreeSet<_>>();
        assert_eq!(walked_finding_ids.len(), expected_finding_ids.len());
        assert_eq!(
            walked_finding_ids.into_iter().collect::<BTreeSet<_>>(),
            expected_finding_ids
        );

        let walked_evidence_ids = first
            .review_records
            .evidence
            .items
            .iter()
            .chain(&evidence_tail.review_records.evidence.items)
            .map(|evidence| evidence.evidence_id.clone())
            .collect::<Vec<_>>();
        let expected_evidence_ids = (0..129_u64)
            .map(|offset| id(2_000 + offset))
            .collect::<BTreeSet<_>>();
        assert_eq!(walked_evidence_ids.len(), expected_evidence_ids.len());
        assert_eq!(
            walked_evidence_ids.into_iter().collect::<BTreeSet<_>>(),
            expected_evidence_ids
        );
    }

    #[tokio::test]
    async fn authored_clean_evidence_covers_selected_descendants_only() {
        let fixture = fixture().await;
        let legacy = id(210);
        let authored = id(211);
        insert_evidence(&fixture, &legacy, "clean", 5).await;
        insert_evidence(&fixture, &authored, "clean", 6).await;
        fixture
            .store
            .database
            .connect()
            .expect("authored provenance connection")
            .sql_execute(
                "INSERT INTO coordination_role_events (
                    sequence, event_id, workspace_sequence, workspace_id,
                    historical_allocation_cursor, historical_allocation_source,
                    historical_allocation_event_sequence, command_digest, command_kind,
                    subject_path, command_json, payload_json
                 ) VALUES (6, ?, 6, ?, 0, 'core', 1, 'sha256:provenance-test',
                    'planning_snapshot_accepted_with_review', 'P01', '{}', '{}')",
                vec![
                    Value::Text(id(9_000)),
                    Value::Text(fixture.workspace_id.to_string()),
                ],
            )
            .await
            .expect("authored provenance role event");

        let child = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            ReviewPageInput::default(),
        )
        .await
        .expect("selected child review status");
        assert_eq!(
            child
                .review_records
                .evidence
                .items
                .iter()
                .map(|row| row.evidence_id.as_str())
                .collect::<Vec<_>>(),
            [authored.as_str()]
        );
        let sibling = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.sibling,
            ReviewPageInput::default(),
        )
        .await
        .expect("selected sibling review status");
        assert_eq!(sibling.review_records.evidence.items.len(), 1);
        assert_eq!(
            sibling.review_records.evidence.items[0].evidence_id,
            authored
        );

        let unselected = HierarchyPath::parse("P01/I03").expect("unselected descendant scope");
        assert!(
            read_review_status(
                &fixture.store.database,
                &fixture.workspace_id,
                &unselected,
                ReviewPageInput::default(),
            )
            .await
            .expect("unselected descendant review status")
            .review_records
            .evidence
            .items
            .is_empty()
        );

        let project = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            ReviewPageInput::default(),
        )
        .await
        .expect("exact project review status");
        assert_eq!(project.review_records.evidence.items.len(), 2);
        assert!(
            project
                .review_records
                .evidence
                .items
                .iter()
                .all(|row| row.state == ReviewRecordStateInput::Current)
        );
    }

    #[tokio::test]
    async fn review_status_scopes_report_links_without_sibling_leakage() {
        let fixture = fixture().await;
        let child_finding = id(100);
        let sibling_finding = id(101);
        let sibling_only_finding = id(102);
        insert_planning_finding(
            &fixture,
            &child_finding,
            false,
            Some(&fixture.assignment_id),
            1,
        )
        .await;
        insert_planning_finding(
            &fixture,
            &sibling_finding,
            true,
            Some(&fixture.assignment_id),
            2,
        )
        .await;
        insert_planning_finding(
            &fixture,
            &sibling_only_finding,
            true,
            Some(&fixture.assignment_id),
            3,
        )
        .await;
        let mixed = id(200);
        let sibling_only = id(201);
        let clean_ancestor = id(202);
        let unlinked_changes_ancestor = id(203);
        insert_evidence(&fixture, &mixed, "changes_requested", 4).await;
        insert_evidence(&fixture, &sibling_only, "changes_requested", 5).await;
        insert_evidence(&fixture, &clean_ancestor, "clean", 6).await;
        insert_evidence(&fixture, &unlinked_changes_ancestor, "changes_requested", 7).await;
        link(&fixture, &mixed, &sibling_finding, 1).await;
        link(&fixture, &mixed, &child_finding, 2).await;
        link(&fixture, &sibling_only, &sibling_only_finding, 1).await;
        let connection = fixture
            .store
            .database
            .connect()
            .expect("isolation connection");
        connection
            .sql_execute_batch(
                "INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 ) VALUES
                    ('018f0000-0000-7000-8000-000000000203',
                     '018f0000-0000-7000-8000-000000000001', 'P02',
                     'sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff', 1),
                    ('018f0000-0000-7000-8000-000000000204',
                     '018f0000-0000-7000-8000-000000000205', 'P01',
                     'sha256:abababababababababababababababababababababababababababababababab', 1);
                 INSERT INTO coordination_planning_review_evidence (
                    evidence_id, workspace_id, snapshot_id, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES
                    ('018f0000-0000-7000-8000-000000000206',
                     '018f0000-0000-7000-8000-000000000001',
                     '018f0000-0000-7000-8000-000000000203', 'clean', 7, NULL),
                    ('018f0000-0000-7000-8000-000000000207',
                     '018f0000-0000-7000-8000-000000000205',
                     '018f0000-0000-7000-8000-000000000204', 'clean', 7, NULL);",
            )
            .await
            .expect("project and workspace isolation rows");

        let capture = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            ReviewPageInput::default(),
        )
        .await
        .expect("child-scoped review capture");
        assert_eq!(
            capture
                .review_records
                .findings
                .items
                .iter()
                .map(|item| item.finding_id.as_str())
                .collect::<Vec<_>>(),
            [child_finding.as_str()]
        );
        assert_eq!(
            capture
                .review_records
                .evidence
                .items
                .iter()
                .map(|item| (
                    item.evidence_id.as_str(),
                    item.matching_finding_ids.as_slice()
                ))
                .collect::<Vec<_>>(),
            [(mixed.as_str(), [child_finding.clone()].as_slice())]
        );
        assert!(
            capture
                .review_records
                .evidence
                .items
                .iter()
                .all(|item| item.evidence_id != sibling_only)
        );

        let exact_capture = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.project,
            ReviewPageInput::default(),
        )
        .await
        .expect("exact ancestor-scoped review capture");
        assert_eq!(
            exact_capture
                .review_records
                .evidence
                .items
                .iter()
                .filter(|item| {
                    item.evidence_id == clean_ancestor
                        || item.evidence_id == unlinked_changes_ancestor
                })
                .map(|item| (
                    item.evidence_id.as_str(),
                    item.matching_finding_ids.as_slice()
                ))
                .collect::<Vec<_>>(),
            [
                (clean_ancestor.as_str(), [].as_slice()),
                (unlinked_changes_ancestor.as_str(), [].as_slice()),
            ]
        );
    }

    #[tokio::test]
    async fn review_status_preserves_repeated_and_legacy_attribution() {
        let fixture = fixture().await;
        let legacy_snapshot_id = id(8);
        let connection = fixture
            .store
            .database
            .connect()
            .expect("snapshot connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 ) VALUES (?, ?, 'P01/I01',
                    'sha256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee', 1)",
                vec![
                    Value::Text(legacy_snapshot_id.clone()),
                    Value::Text(fixture.workspace_id.to_string()),
                ],
            )
            .await
            .expect("exact-scope legacy snapshot");
        let first_finding = id(300);
        let second_finding = id(301);
        let legacy_finding = id(302);
        insert_planning_finding(
            &fixture,
            &first_finding,
            false,
            Some(&fixture.assignment_id),
            1,
        )
        .await;
        insert_planning_finding(
            &fixture,
            &second_finding,
            false,
            Some(&fixture.assignment_id),
            2,
        )
        .await;
        insert_planning_finding(&fixture, &legacy_finding, false, None, 3).await;
        let first_evidence = id(400);
        let second_evidence = id(401);
        let legacy_evidence = id(402);
        insert_evidence(&fixture, &first_evidence, "changes_requested", 4).await;
        insert_evidence(&fixture, &second_evidence, "changes_requested", 5).await;
        insert_evidence_for_snapshot(
            &fixture,
            &legacy_evidence,
            "changes_requested",
            6,
            &legacy_snapshot_id,
        )
        .await;
        link(&fixture, &first_evidence, &first_finding, 1).await;
        link(&fixture, &second_evidence, &second_finding, 1).await;

        let capture = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            ReviewPageInput::default(),
        )
        .await
        .expect("repeated and legacy capture");
        let evidence = &capture.review_records.evidence.items;
        assert_eq!(evidence.len(), 3);
        assert_eq!(
            evidence[0].matching_finding_ids,
            std::slice::from_ref(&first_finding)
        );
        assert_eq!(
            evidence[1].matching_finding_ids,
            std::slice::from_ref(&second_finding)
        );
        assert!(evidence[2].matching_finding_ids.is_empty());
        let findings = &capture.review_records.findings.items;
        assert_eq!(
            findings[0].evidence_id.as_deref(),
            Some(first_evidence.as_str())
        );
        assert_eq!(
            findings[1].evidence_id.as_deref(),
            Some(second_evidence.as_str())
        );
        assert_eq!(findings[2].assignment_id, None);
        assert_eq!(findings[2].evidence_id, None);
        assert!(
            findings
                .iter()
                .all(|finding| finding.state == ReviewRecordStateInput::Current)
        );
    }

    #[tokio::test]
    async fn review_status_rejects_invalid_and_stale_cursors() {
        let fixture = fixture().await;
        let in_scope = id(500);
        insert_implementation_finding(&fixture, &in_scope, 1).await;
        for invalid in [
            page(Some(in_scope.to_uppercase()), None, 1, Some(1024)),
            page(Some(in_scope.clone()), None, 1, None),
            page(Some(id(999)), None, 1, Some(1024)),
            page(None, None, 0, None),
            page(None, None, 129, None),
        ] {
            let error = read_review_status(
                &fixture.store.database,
                &fixture.workspace_id,
                &fixture.scope,
                invalid,
            )
            .await
            .expect_err("invalid review page");
            assert!(matches!(error, ReviewStatusError::InvalidInput(_)));
        }

        let stale = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            page(None, None, 1, Some(1023)),
        )
        .await
        .expect_err("stale review cursor");
        assert!(matches!(
            stale,
            ReviewStatusError::StaleReviewCursor {
                expected: 1023,
                observed: 1024
            }
        ));
        read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            page(None, None, 1, Some(1024)),
        )
        .await
        .expect("current cursor restart");

        let normalized = NormalizedReviewPage::try_from(ReviewPageInput::default())
            .expect("default normalized page");
        assert_eq!(normalized.limit(), 128);

        let connection = fixture.store.database.connect().expect("corrupt fixture");
        connection
            .sql_execute(
                "UPDATE coordination_findings SET finding_id = 'not-a-uuid' WHERE finding_id = ?",
                vec![Value::Text(in_scope)],
            )
            .await
            .expect("corrupt stored identity");
        let corrupt = read_review_status(
            &fixture.store.database,
            &fixture.workspace_id,
            &fixture.scope,
            ReviewPageInput::default(),
        )
        .await
        .expect_err("stored identity drift");
        assert!(matches!(corrupt, ReviewStatusError::Corrupt(_)));

        assert_corrupt_finding_update(
            "UPDATE coordination_assignments SET target_path = 'P01/I001'
             WHERE assignment_id = '018f0000-0000-7000-8000-000000000007';",
        )
        .await;
        assert_corrupt_finding_update(
            "UPDATE coordination_findings SET recorded_sequence = -1
             WHERE finding_id = '018f0000-0000-7000-8000-0000000001f4';",
        )
        .await;
        assert_corrupt_finding_update(
            "UPDATE coordination_findings
             SET snapshot_id = '018f0000-0000-7000-8000-000000000002'
             WHERE finding_id = '018f0000-0000-7000-8000-0000000001f4';",
        )
        .await;
        assert_corrupt_finding_update(
            "PRAGMA ignore_check_constraints = ON;
             UPDATE coordination_findings SET severity = 'urgent'
             WHERE finding_id = '018f0000-0000-7000-8000-0000000001f4';",
        )
        .await;

        assert!(fixture.sibling.is_descendant_of(&fixture.project));
    }
}
