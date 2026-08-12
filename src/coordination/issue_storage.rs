use std::collections::{BTreeMap, BTreeSet};

use turso::{Connection, Error as TursoError, Value};

use super::{
    domain::{
        CanonicalRepositoryRoot, EntityId, EventId, WorkspaceId, WorkspaceIncarnationId,
        WorkspaceProvenanceKey,
    },
    issue_mutation::{
        IssueAttachment, IssueCreateBatchEvent, IssueCreateRowEvent, IssueMutationEvent,
        IssueUpdateBatchEvent, IssueUpdateRowEvent,
    },
    issues::{
        FinalIssueContent, IssueActivityProjection, IssueCommentCount, IssueContent, IssueCurrent,
        IssueCurrentStorage, IssueCursor, IssueDetail, IssueHistoryEntry, IssueHistoryOperation,
        IssueId, IssueModelError, IssueMutationReceipt, IssueOperation, IssuePersistedEvent,
        IssuePriority, IssueRequestKey, IssueRevision, IssueSequence, IssueState, IssueTitle,
        NormalizedIssueCreate, NormalizedIssueUpdate,
    },
    lifecycle::LifecycleError,
    path::{EntityKind, HierarchyPath},
    role::issue_contract::{
        IssueCreateRequest, IssueCreateResult, IssueUpdateRequest, IssueUpdateResult,
    },
    store::CoordinationStoreError,
    transaction_boundary::StoreSql as _,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoredIssue {
    pub(super) issue_id: IssueId,
    pub(super) workspace_id: WorkspaceId,
    pub(super) attachment: IssueAttachment,
    pub(super) content: IssueContent,
    pub(super) state: IssueState,
    pub(super) revision: IssueRevision,
    pub(super) comment_count: IssueCommentCount,
    pub(super) created_sequence: IssueSequence,
    pub(super) updated_sequence: IssueSequence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoredFinalIssue {
    pub(super) workspace_id: WorkspaceId,
    pub(super) attachment: IssueAttachment,
    pub(super) current: IssueCurrent,
    pub(super) created_sequence: IssueSequence,
    pub(super) updated_sequence: IssueSequence,
}

pub(super) struct StoredFinalIssueActivityPage {
    pub(super) entries: Vec<IssueActivityProjection>,
    pub(super) has_more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum StoredIssueSearchSourceKind {
    Title,
    Body,
    Comment,
    Label,
    Attribute,
}

impl StoredIssueSearchSourceKind {
    pub(super) const fn relevance_rank(self, exact_title: bool) -> u8 {
        match (self, exact_title) {
            (Self::Title, true) => 0,
            (Self::Title, false) => 1,
            (Self::Body, _) => 2,
            (Self::Comment, _) => 3,
            (Self::Label, _) => 4,
            (Self::Attribute, _) => 5,
        }
    }

    fn parse(value: &str) -> Result<Self, LifecycleError> {
        match value {
            "title" => Ok(Self::Title),
            "body" => Ok(Self::Body),
            "comment" => Ok(Self::Comment),
            "label" => Ok(Self::Label),
            "attribute" => Ok(Self::Attribute),
            _ => Err(LifecycleError::Corrupt(format!(
                "unsupported issue search source kind '{value}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoredIssueSearchSource {
    pub(super) kind: StoredIssueSearchSourceKind,
    pub(super) ordinal: u64,
    pub(super) key: String,
    pub(super) value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoredIssueSearchCandidate {
    pub(super) current: IssueCurrent,
    pub(super) created_sequence: IssueSequence,
    pub(super) updated_sequence: IssueSequence,
    pub(super) sources: Vec<StoredIssueSearchSource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoredIssueSummary {
    pub(super) issue_id: IssueId,
    pub(super) path: HierarchyPath,
    pub(super) title: IssueTitle,
    pub(super) priority: IssuePriority,
    pub(super) state: IssueState,
    pub(super) revision: IssueRevision,
    pub(super) comment_count: IssueCommentCount,
    pub(super) created_sequence: IssueSequence,
    pub(super) updated_sequence: IssueSequence,
}

#[derive(Debug)]
pub(super) struct StoredIssueListPage {
    pub(super) items: Vec<StoredIssueSummary>,
    pub(super) total: u64,
    pub(super) next_issue_id: Option<IssueId>,
}

#[derive(Debug)]
pub(super) struct StoredIssueHistoryPage {
    pub(super) entries: Vec<IssueHistoryEntry>,
    pub(super) next_revision: Option<IssueRevision>,
}

pub(super) struct IssueListSelection<'a> {
    pub(super) workspace_id: &'a WorkspaceId,
    pub(super) scope: &'a HierarchyPath,
    pub(super) include_descendants: bool,
    pub(super) states: Option<&'a BTreeSet<IssueState>>,
    pub(super) priorities: Option<&'a BTreeSet<IssuePriority>>,
    pub(super) after: Option<&'a IssueId>,
    pub(super) limit: usize,
}

#[cfg(test)]
pub(super) async fn projection_bytes(connection: &Connection) -> Result<Vec<u8>, LifecycleError> {
    let metadata = collect_rows(
        connection,
        "SELECT workspace_id, issue_cursor FROM coordination_issue_metadata
         ORDER BY workspace_id",
        2,
    )
    .await?;
    let events = collect_rows(
        connection,
        "SELECT event_id, activity_id, workspace_id, workspace_incarnation, issue_id,
                canonical_path, revision, issue_cursor, role_event_sequence,
                role_workspace_sequence, actor_workspace_id, actor_incarnation,
                batch_ordinal, action_ordinal, action_kind, event_json
         FROM coordination_issue_events ORDER BY role_event_sequence, batch_ordinal, action_ordinal",
        16,
    )
    .await?;
    let current = collect_rows(
        connection,
        "SELECT issue_id, workspace_id, entity_id, canonical_path, entity_kind, title,
                body, priority, state, labels_json, attributes_json, references_json,
                revision, comment_count, created_sequence, updated_sequence
         FROM coordination_issue_current ORDER BY issue_id",
        16,
    )
    .await?;
    let activity = collect_rows(
        connection,
        "SELECT activity_id, event_id, issue_id, revision, workspace_id, canonical_path,
                action_kind, actor_workspace_id, actor_incarnation, role_event_sequence,
                role_workspace_sequence, payload_json
         FROM coordination_issue_activity ORDER BY issue_id, revision",
        12,
    )
    .await?;
    let labels = collect_rows(
        connection,
        "SELECT workspace_id, issue_id, label
         FROM coordination_issue_labels ORDER BY issue_id, label",
        3,
    )
    .await?;
    let attributes = collect_rows(
        connection,
        "SELECT workspace_id, issue_id, attribute_key, value_ordinal, value_kind, value_json
         FROM coordination_issue_attribute_values
         ORDER BY issue_id, attribute_key, value_ordinal",
        6,
    )
    .await?;
    let references = collect_rows(
        connection,
        "SELECT workspace_id, issue_id, ordinal, reference_kind, reference_json
         FROM coordination_issue_references ORDER BY issue_id, ordinal",
        5,
    )
    .await?;
    let search = collect_rows(
        connection,
        "SELECT workspace_id, issue_id, source_kind, source_ordinal, source_key, value_text
         FROM coordination_issue_search_projection
         ORDER BY issue_id, source_kind, source_ordinal, source_key",
        6,
    )
    .await?;
    let receipts = collect_rows(
        connection,
        "SELECT receipt_id, actor_workspace_id, actor_incarnation, request_key,
                workspace_id, incarnation, operation, expected_issue_cursor,
                result_issue_cursor, request_json, result_json
         FROM coordination_issue_receipts
         ORDER BY actor_workspace_id, actor_incarnation, request_key",
        11,
    )
    .await?;
    serde_json::to_vec(&serde_json::json!({
        "metadata": metadata,
        "events": events,
        "current": current,
        "activity": activity,
        "labels": labels,
        "attributes": attributes,
        "references": references,
        "search": search,
        "receipts": receipts,
    }))
    .map_err(LifecycleError::Serialize)
}

#[cfg(test)]
async fn collect_rows(
    connection: &Connection,
    sql: &str,
    columns: usize,
) -> Result<Vec<Vec<serde_json::Value>>, LifecycleError> {
    let mut rows = connection.sql_query(sql, ()).await?;
    let mut collected = Vec::new();
    while let Some(row) = rows.next().await? {
        let mut values = Vec::with_capacity(columns);
        for index in 0..columns {
            let value = row.get_value(index)?;
            values.push(match value {
                Value::Null => serde_json::Value::Null,
                Value::Integer(value) => serde_json::json!(value),
                Value::Real(value) => serde_json::json!(value),
                Value::Text(value) => serde_json::Value::String(value),
                Value::Blob(value) => serde_json::json!(value),
            });
        }
        collected.push(values);
    }
    Ok(collected)
}

pub(super) async fn read_receipt(
    connection: &Connection,
    actor_workspace_id: &WorkspaceId,
    actor_incarnation: &WorkspaceIncarnationId,
    request_key: &IssueRequestKey,
) -> Result<Option<IssueMutationReceipt>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT receipt_id, workspace_id, incarnation, operation,
                    expected_issue_cursor, result_issue_cursor, request_json, result_json
             FROM coordination_issue_receipts
             WHERE actor_workspace_id = ? AND actor_incarnation = ? AND request_key = ?
             LIMIT 2",
            vec![
                Value::Text(actor_workspace_id.to_string()),
                Value::Text(actor_incarnation.to_string()),
                Value::Text(request_key.as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let _receipt_id = EventId::parse(row.get::<String>(0)?)?;
    let workspace_id = WorkspaceId::parse(row.get::<String>(1)?)?;
    let incarnation = WorkspaceIncarnationId::parse(row.get::<String>(2)?)?;
    let stored_operation = row.get::<String>(3)?;
    let expected_cursor = IssueCursor::new(from_i64(row.get::<i64>(4)?)?)?;
    let result_cursor = IssueCursor::new(from_i64(row.get::<i64>(5)?)?)?;
    let command_json = row.get::<String>(6)?;
    let result_json = row.get::<String>(7)?;
    let command = serde_json::from_str::<super::issues::IssueMutationCommand>(&command_json)?;
    let receipt = serde_json::from_str::<IssueMutationReceipt>(&result_json)?;
    if rows.next().await?.is_some()
        || workspace_id != *actor_workspace_id
        || incarnation != *actor_incarnation
        || IssueRequestKey::for_command(&command) != *request_key
        || command.expected_cursor() != expected_cursor
        || expected_cursor.advance()? != result_cursor
        || receipt.path() != command.path()
        || receipt.operation() != command.operation()
        || receipt.issue_cursor() != result_cursor
        || stored_operation != receipt_storage_operation(command.operation())
        || serde_json::to_string(&command)? != command_json
        || serde_json::to_string(&receipt)? != result_json
    {
        return Err(LifecycleError::Corrupt(
            "issue receipt identity or result is inconsistent".into(),
        ));
    }
    Ok(Some(receipt))
}

pub(super) async fn read_create_receipt(
    connection: &Connection,
    actor_workspace_id: &WorkspaceId,
    actor_incarnation: &WorkspaceIncarnationId,
    request_key: &IssueRequestKey,
) -> Result<Option<IssueCreateResult>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT receipt_id, workspace_id, incarnation, operation,
                    expected_issue_cursor, result_issue_cursor, request_json, result_json
             FROM coordination_issue_receipts
             WHERE actor_workspace_id = ? AND actor_incarnation = ? AND request_key = ?
             LIMIT 2",
            vec![
                Value::Text(actor_workspace_id.to_string()),
                Value::Text(actor_incarnation.to_string()),
                Value::Text(request_key.as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let _receipt_id = EventId::parse(row.get::<String>(0)?)?;
    let workspace_id = WorkspaceId::parse(row.get::<String>(1)?)?;
    let incarnation = WorkspaceIncarnationId::parse(row.get::<String>(2)?)?;
    let operation = row.get::<String>(3)?;
    let expected_cursor = IssueCursor::new(from_i64(row.get::<i64>(4)?)?)?;
    let result_cursor = IssueCursor::new(from_i64(row.get::<i64>(5)?)?)?;
    let request_json = row.get::<String>(6)?;
    let result_json = row.get::<String>(7)?;
    let normalized = NormalizedIssueCreate::try_from(serde_json::from_str::<IssueCreateRequest>(
        &request_json,
    )?)?;
    let result = serde_json::from_str::<IssueCreateResult>(&result_json)?;
    if rows.next().await?.is_some()
        || workspace_id != *actor_workspace_id
        || incarnation != *actor_incarnation
        || operation != "create"
        || normalized.expected_cursor() != expected_cursor
        || normalized.canonical_json() != request_json
        || IssueRequestKey::for_create_request(&request_json) != *request_key
        || expected_cursor.advance()? != result_cursor
        || result.issue_cursor != result_cursor.get()
        || result.items.len() != normalized.rows().len()
        || serde_json::to_string(&result)? != result_json
    {
        return Err(LifecycleError::Corrupt(
            "issue create receipt identity or result is inconsistent".into(),
        ));
    }
    Ok(Some(result))
}

pub(super) async fn read_update_receipt(
    connection: &Connection,
    actor_workspace_id: &WorkspaceId,
    actor_incarnation: &WorkspaceIncarnationId,
    request_key: &IssueRequestKey,
) -> Result<Option<IssueUpdateResult>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT receipt_id, workspace_id, incarnation, operation,
                    expected_issue_cursor, result_issue_cursor, request_json, result_json
             FROM coordination_issue_receipts
             WHERE actor_workspace_id = ? AND actor_incarnation = ? AND request_key = ?
             LIMIT 2",
            vec![
                Value::Text(actor_workspace_id.to_string()),
                Value::Text(actor_incarnation.to_string()),
                Value::Text(request_key.as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let _receipt_id = EventId::parse(row.get::<String>(0)?)?;
    let workspace_id = WorkspaceId::parse(row.get::<String>(1)?)?;
    let incarnation = WorkspaceIncarnationId::parse(row.get::<String>(2)?)?;
    let operation = row.get::<String>(3)?;
    let expected_cursor = IssueCursor::new(from_i64(row.get::<i64>(4)?)?)?;
    let result_cursor = IssueCursor::new(from_i64(row.get::<i64>(5)?)?)?;
    let request_json = row.get::<String>(6)?;
    let result_json = row.get::<String>(7)?;
    let normalized = NormalizedIssueUpdate::try_from(serde_json::from_str::<IssueUpdateRequest>(
        &request_json,
    )?)?;
    let result = serde_json::from_str::<IssueUpdateResult>(&result_json)?;
    if rows.next().await?.is_some()
        || workspace_id != *actor_workspace_id
        || incarnation != *actor_incarnation
        || operation != "update"
        || normalized.expected_cursor() != expected_cursor
        || normalized.canonical_json() != request_json
        || IssueRequestKey::for_update_request(&request_json) != *request_key
        || expected_cursor.advance()? != result_cursor
        || result.issue_cursor != result_cursor.get()
        || result.items.len() != normalized.rows().len()
        || serde_json::to_string(&result)? != result_json
    {
        return Err(LifecycleError::Corrupt(
            "issue update receipt identity or result is inconsistent".into(),
        ));
    }
    Ok(Some(result))
}

pub(super) async fn require_live_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    incarnation: &WorkspaceIncarnationId,
    provenance: &WorkspaceProvenanceKey,
    repository: &CanonicalRepositoryRoot,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT incarnation, provenance_key, canonical_repository
             FROM coordination_workspace_runtime
             WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Err(LifecycleError::AuthorizationDenied(
            "issue workspace is not active".into(),
        ));
    };
    let stored_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(0)?)?;
    let stored_provenance = WorkspaceProvenanceKey::parse(row.get::<String>(1)?)?;
    let stored_repository = CanonicalRepositoryRoot::normalize(row.get::<String>(2)?)?;
    if rows.next().await?.is_some()
        || stored_incarnation != *incarnation
        || stored_provenance != *provenance
        || stored_repository != *repository
        || stored_provenance != WorkspaceProvenanceKey::for_repository(&stored_repository)
    {
        return Err(LifecycleError::AuthorizationDenied(
            "issue workspace identity is stale or ambiguous".into(),
        ));
    }
    Ok(())
}

async fn update_legacy_search_projection(
    connection: &Connection,
    event: &IssueMutationEvent,
    workspace_id: &str,
    issue_id: &str,
) -> Result<(), LifecycleError> {
    match &event.history {
        IssueHistoryOperation::Created { content } | IssueHistoryOperation::Edited { content } => {
            connection
                .sql_execute(
                    "DELETE FROM coordination_issue_search_projection
                     WHERE issue_id = ? AND workspace_id = ?
                       AND source_kind IN ('title', 'body')",
                    vec![
                        Value::Text(issue_id.to_owned()),
                        Value::Text(workspace_id.to_owned()),
                    ],
                )
                .await?;
            for (source_kind, value_text) in [
                ("title", content.title().as_str()),
                ("body", content.detail().as_str()),
            ] {
                let changed = connection
                    .sql_execute(
                        "INSERT INTO coordination_issue_search_projection (
                            workspace_id, issue_id, source_kind, source_ordinal,
                            source_key, value_text
                         ) VALUES (?, ?, ?, 0, '', ?)",
                        vec![
                            Value::Text(workspace_id.to_owned()),
                            Value::Text(issue_id.to_owned()),
                            Value::Text(source_kind.to_owned()),
                            Value::Text(value_text.to_owned()),
                        ],
                    )
                    .await?;
                if changed != 1 {
                    return Err(LifecycleError::Corrupt(
                        "issue search projection insert did not affect exactly one row".into(),
                    ));
                }
            }
        }
        IssueHistoryOperation::Commented { body } => {
            let changed = connection
                .sql_execute(
                    "INSERT INTO coordination_issue_search_projection (
                        workspace_id, issue_id, source_kind, source_ordinal,
                        source_key, value_text
                     ) VALUES (?, ?, 'comment', ?, '', ?)",
                    vec![
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(issue_id.to_owned()),
                        Value::Integer(to_i64(event.result_revision.get())?),
                        Value::Text(body.as_str().to_owned()),
                    ],
                )
                .await?;
            if changed != 1 {
                return Err(LifecycleError::Corrupt(
                    "issue comment search insert did not affect exactly one row".into(),
                ));
            }
        }
        IssueHistoryOperation::StateChanged { .. } => {}
    }
    Ok(())
}

pub(super) async fn require_workspace_incarnation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    incarnation: &WorkspaceIncarnationId,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT incarnation FROM coordination_workspace_runtime
             WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("issue event workspace is missing".into()))?;
    if WorkspaceIncarnationId::parse(row.get::<String>(0)?)? != *incarnation
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "issue event workspace incarnation is inconsistent".into(),
        ));
    }
    Ok(())
}

pub(super) async fn resolve_attachment(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<IssueAttachment, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, canonical_path, kind
             FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ?
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Err(LifecycleError::UnknownScope(path.clone()));
    };
    let attachment = IssueAttachment {
        entity_id: EntityId::parse(row.get::<String>(0)?)?,
        canonical_path: HierarchyPath::parse(&row.get::<String>(1)?)?,
        entity_kind: parse_entity_kind(&row.get::<String>(2)?)?,
    };
    if rows.next().await?.is_some()
        || attachment.canonical_path != *path
        || attachment.entity_kind != path.kind()
    {
        return Err(LifecycleError::Corrupt(
            "issue attachment entity projection is ambiguous or inconsistent".into(),
        ));
    }
    Ok(attachment)
}

pub(super) async fn read_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<IssueCursor, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT issue_cursor FROM coordination_issue_metadata
             WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("workspace has no issue cursor".into()))?;
    let cursor = IssueCursor::new(from_i64(row.get::<i64>(0)?)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "workspace has ambiguous issue metadata".into(),
        ));
    }
    Ok(cursor)
}

pub(super) async fn read_bound_issue(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    issue_id: &IssueId,
    expected_attachment: &IssueAttachment,
) -> Result<StoredIssue, LifecycleError> {
    let issue = read_issue(connection, issue_id)
        .await?
        .ok_or_else(|| LifecycleError::UnknownIssue(issue_id.clone()))?;
    if issue.workspace_id != *workspace_id {
        return Err(LifecycleError::UnknownIssue(issue_id.clone()));
    }
    if issue.attachment != *expected_attachment {
        return Err(LifecycleError::IssueAttachmentMismatch {
            issue_id: issue_id.clone(),
            requested: expected_attachment.canonical_path.clone(),
        });
    }
    Ok(issue)
}

pub(super) async fn read_issue(
    connection: &Connection,
    issue_id: &IssueId,
) -> Result<Option<StoredIssue>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT issue.workspace_id, issue.entity_id, issue.canonical_path,
                    issue.entity_kind, issue.title, issue.body, issue.priority, issue.state,
                    issue.revision, issue.comment_count, issue.created_sequence,
                    issue.updated_sequence,
                    (SELECT COUNT(*) FROM coordination_entity_projection entity
                     WHERE entity.entity_id = issue.entity_id
                       AND entity.workspace_id = issue.workspace_id
                       AND entity.canonical_path = issue.canonical_path
                       AND entity.kind = issue.entity_kind)
             FROM coordination_issue_current issue WHERE issue.issue_id = ? LIMIT 2",
            vec![Value::Text(issue_id.as_str().to_owned())],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let stored = StoredIssue {
        issue_id: issue_id.clone(),
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)?,
        attachment: IssueAttachment {
            entity_id: EntityId::parse(row.get::<String>(1)?)?,
            canonical_path: HierarchyPath::parse(&row.get::<String>(2)?)?,
            entity_kind: parse_entity_kind(&row.get::<String>(3)?)?,
        },
        content: IssueContent::new(
            parse_normalized_title(row.get::<String>(4)?)?,
            parse_normalized_detail(row.get::<String>(5)?)?,
            parse_priority(&row.get::<String>(6)?)?,
        ),
        state: parse_state(&row.get::<String>(7)?)?,
        revision: IssueRevision::new(from_i64(row.get::<i64>(8)?)?)?,
        comment_count: IssueCommentCount::new(from_i64(row.get::<i64>(9)?)?)?,
        created_sequence: IssueSequence::new(from_i64(row.get::<i64>(10)?)?)?,
        updated_sequence: IssueSequence::new(from_i64(row.get::<i64>(11)?)?)?,
    };
    if rows.next().await?.is_some()
        || stored.attachment.canonical_path.kind() != stored.attachment.entity_kind
        || row.get::<i64>(12)? != 1
        || stored.updated_sequence < stored.created_sequence
    {
        return Err(LifecycleError::Corrupt(
            "stored issue identity or attachment is inconsistent".into(),
        ));
    }
    Ok(Some(stored))
}

pub(super) async fn read_final_issue(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    issue_id: &IssueId,
) -> Result<StoredFinalIssue, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT issue.workspace_id, issue.entity_id, issue.canonical_path,
                    issue.entity_kind, issue.title, issue.body, issue.priority, issue.state,
                    issue.labels_json, issue.attributes_json, issue.references_json,
                    issue.revision, issue.comment_count, issue.created_sequence,
                    issue.updated_sequence,
                    (SELECT COUNT(*) FROM coordination_entity_projection entity
                     WHERE entity.entity_id = issue.entity_id
                       AND entity.workspace_id = issue.workspace_id
                       AND entity.canonical_path = issue.canonical_path
                       AND entity.kind = issue.entity_kind)
             FROM coordination_issue_current issue
             WHERE issue.issue_id = ? AND issue.workspace_id = ? LIMIT 2",
            vec![
                Value::Text(issue_id.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Err(LifecycleError::UnknownIssue(issue_id.clone()));
    };
    let stored_workspace = WorkspaceId::parse(row.get::<String>(0)?)?;
    let attachment = IssueAttachment {
        entity_id: EntityId::parse(row.get::<String>(1)?)?,
        canonical_path: HierarchyPath::parse(&row.get::<String>(2)?)?,
        entity_kind: parse_entity_kind(&row.get::<String>(3)?)?,
    };
    let current = IssueCurrent::from_storage(IssueCurrentStorage {
        issue_id: issue_id.clone(),
        path: attachment.canonical_path.clone(),
        title: row.get::<String>(4)?,
        body: row.get::<String>(5)?,
        priority: parse_priority(&row.get::<String>(6)?)?,
        state: parse_state(&row.get::<String>(7)?)?,
        labels_json: row.get::<String>(8)?,
        attributes_json: row.get::<String>(9)?,
        references_json: row.get::<String>(10)?,
        revision: IssueRevision::new(from_i64(row.get::<i64>(11)?)?)?,
        comment_count: IssueCommentCount::new(from_i64(row.get::<i64>(12)?)?)?,
    })?;
    let stored = StoredFinalIssue {
        workspace_id: stored_workspace,
        attachment,
        current,
        created_sequence: IssueSequence::new(from_i64(row.get::<i64>(13)?)?)?,
        updated_sequence: IssueSequence::new(from_i64(row.get::<i64>(14)?)?)?,
    };
    if rows.next().await?.is_some()
        || stored.workspace_id != *workspace_id
        || stored.attachment.canonical_path.kind() != stored.attachment.entity_kind
        || row.get::<i64>(15)? != 1
        || stored.updated_sequence < stored.created_sequence
    {
        return Err(LifecycleError::Corrupt(
            "stored final issue identity or attachment is inconsistent".into(),
        ));
    }
    Ok(stored)
}

pub(super) async fn read_final_issue_activity(
    connection: &Connection,
    issue: &StoredFinalIssue,
    after: Option<IssueRevision>,
    limit: usize,
) -> Result<StoredFinalIssueActivityPage, LifecycleError> {
    if after.is_some_and(|revision| revision >= issue.current.revision()) {
        return Err(IssueModelError::InvalidContinuation {
            field: "activity_after",
        }
        .into());
    }
    let mut rows = connection
        .sql_query(
            "SELECT activity.activity_id, activity.event_id, activity.issue_id,
                    activity.revision, activity.workspace_id,
                    activity.canonical_path, activity.action_kind,
                    activity.actor_workspace_id, activity.actor_incarnation,
                    activity.role_event_sequence, activity.role_workspace_sequence,
                    activity.payload_json,
                    (SELECT COUNT(*) FROM coordination_issue_events event
                      WHERE event.event_id = activity.event_id
                        AND event.activity_id = activity.activity_id
                        AND event.issue_id = activity.issue_id
                        AND event.revision = activity.revision
                        AND event.workspace_id = activity.workspace_id
                        AND event.canonical_path = activity.canonical_path
                        AND event.action_kind = activity.action_kind
                        AND event.actor_workspace_id = activity.actor_workspace_id
                        AND event.actor_incarnation = activity.actor_incarnation
                        AND event.role_event_sequence = activity.role_event_sequence
                        AND event.role_workspace_sequence = activity.role_workspace_sequence
                        AND json(activity.payload_json) = json(json_extract(
                            event.event_json,
                            '$.mutation.events[' || event.action_ordinal || ']'
                        )))
             FROM coordination_issue_activity activity
             WHERE activity.workspace_id = ? AND activity.issue_id = ?
             ORDER BY activity.revision",
            vec![
                Value::Text(issue.workspace_id.to_string()),
                Value::Text(issue.current.issue_id().as_str().to_owned()),
            ],
        )
        .await?;
    let mut activity = Vec::new();
    let mut has_more = false;
    let mut replayed = None;
    while let Some(row) = rows.next().await? {
        let _activity_id = EventId::parse(row.get::<String>(0)?)?;
        let _event_id = EventId::parse(row.get::<String>(1)?)?;
        let stored_issue_id = IssueId::parse(row.get::<String>(2)?)?;
        let revision = IssueRevision::new(from_i64(row.get::<i64>(3)?)?)?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(4)?)?;
        let path = HierarchyPath::parse(&row.get::<String>(5)?)?;
        let action_kind = row.get::<String>(6)?;
        let _actor_workspace = WorkspaceId::parse(row.get::<String>(7)?)?;
        let _actor_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(8)?)?;
        let _role_event_sequence = IssueSequence::new(from_i64(row.get::<i64>(9)?)?)?;
        let _role_workspace_sequence = IssueSequence::new(from_i64(row.get::<i64>(10)?)?)?;
        let payload_json = row.get::<String>(11)?;
        let event = serde_json::from_str::<IssuePersistedEvent>(&payload_json)?;
        if serde_json::to_string(&event).ok().as_deref() != Some(payload_json.as_str())
            || stored_issue_id != *issue.current.issue_id()
            || event.issue_id() != issue.current.issue_id()
            || workspace_id != issue.workspace_id
            || path != *issue.current.path()
            || event.path() != issue.current.path()
            || revision != event.revision()
            || action_kind != persisted_action_kind(event.action())
            || row.get::<i64>(12)? != 1
        {
            return Err(LifecycleError::Corrupt(
                "stored final issue activity row is inconsistent".into(),
            ));
        }
        match replayed.as_mut() {
            None => replayed = Some(IssueCurrent::from_creation_event(&event)?),
            Some(current) => current.apply_persisted_event(&event)?,
        }
        if after.is_none_or(|after| revision > after) {
            if activity.len() < limit {
                activity.push(event.into());
            } else {
                has_more = true;
            }
        }
    }
    if replayed.as_ref() != Some(&issue.current) {
        return Err(LifecycleError::Corrupt(
            "immutable issue activity does not reproduce the current projection".into(),
        ));
    }
    Ok(StoredFinalIssueActivityPage {
        entries: activity,
        has_more,
    })
}

pub(super) async fn read_issue_search_candidates(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<Vec<StoredIssueSearchCandidate>, LifecycleError> {
    let mut issue_rows = connection
        .sql_query(
            "SELECT issue_id FROM coordination_issue_current
             WHERE workspace_id = ? ORDER BY issue_id",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut issue_ids = Vec::new();
    while let Some(row) = issue_rows.next().await? {
        issue_ids.push(IssueId::parse(row.get::<String>(0)?)?);
    }
    drop(issue_rows);

    let mut candidates = Vec::with_capacity(issue_ids.len());
    for issue_id in issue_ids {
        let stored = read_final_issue(connection, workspace_id, &issue_id).await?;
        let mut expected = BTreeSet::<(String, u64, String, String)>::new();
        expected.insert((
            "title".into(),
            0,
            String::new(),
            stored.current.content().title().as_str().to_owned(),
        ));
        expected.insert((
            "body".into(),
            0,
            String::new(),
            stored.current.content().body().as_str().to_owned(),
        ));
        for (ordinal, label) in stored
            .current
            .content()
            .labels()
            .as_strings()
            .into_iter()
            .enumerate()
        {
            expected.insert((
                "label".into(),
                ordinal as u64,
                String::new(),
                label.to_owned(),
            ));
        }
        let mut attribute_strings = Vec::new();
        for (key, value) in stored.current.content().attributes().as_map() {
            collect_attribute_strings(key, value, &mut attribute_strings);
        }
        for (ordinal, (key, value)) in attribute_strings.into_iter().enumerate() {
            if !value.is_empty() {
                expected.insert(("attribute".into(), ordinal as u64, key, value));
            }
        }

        let mut comment_rows = connection
            .sql_query(
                "SELECT revision, payload_json FROM coordination_issue_activity
                 WHERE workspace_id = ? AND issue_id = ? AND action_kind = 'comment'
                 ORDER BY revision",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(issue_id.as_str().to_owned()),
                ],
            )
            .await?;
        while let Some(row) = comment_rows.next().await? {
            let revision = from_i64(row.get::<i64>(0)?)?;
            let event =
                serde_json::from_str::<super::issues::IssuePersistedEvent>(&row.get::<String>(1)?)?;
            let super::issues::IssuePersistedAction::Commented { body } = event.action() else {
                return Err(LifecycleError::Corrupt(
                    "issue comment search source has a non-comment event".into(),
                ));
            };
            if event.issue_id() != &issue_id || event.revision().get() != revision {
                return Err(LifecycleError::Corrupt(
                    "issue comment search source has inconsistent identity".into(),
                ));
            }
            expected.insert((
                "comment".into(),
                revision,
                String::new(),
                body.as_str().to_owned(),
            ));
        }
        drop(comment_rows);

        let mut actual = BTreeSet::<(String, u64, String, String)>::new();
        let mut source_rows = connection
            .sql_query(
                "SELECT source_kind, source_ordinal, source_key, value_text
                 FROM coordination_issue_search_projection
                 WHERE workspace_id = ? AND issue_id = ?
                 ORDER BY source_kind, source_ordinal, source_key",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(issue_id.as_str().to_owned()),
                ],
            )
            .await?;
        while let Some(row) = source_rows.next().await? {
            let kind = row.get::<String>(0)?;
            StoredIssueSearchSourceKind::parse(&kind)?;
            actual.insert((
                kind,
                from_i64(row.get::<i64>(1)?)?,
                row.get::<String>(2)?,
                row.get::<String>(3)?,
            ));
        }
        if actual != expected {
            return Err(LifecycleError::Corrupt(
                "issue search projection differs from complete current issue meaning".into(),
            ));
        }
        let mut sources = actual
            .into_iter()
            .map(|(kind, ordinal, key, value)| {
                Ok(StoredIssueSearchSource {
                    kind: StoredIssueSearchSourceKind::parse(&kind)?,
                    ordinal,
                    key,
                    value,
                })
            })
            .collect::<Result<Vec<_>, LifecycleError>>()?;
        sources.sort_by(|left, right| {
            (left.kind, left.ordinal, &left.key, &left.value).cmp(&(
                right.kind,
                right.ordinal,
                &right.key,
                &right.value,
            ))
        });
        candidates.push(StoredIssueSearchCandidate {
            current: stored.current,
            created_sequence: stored.created_sequence,
            updated_sequence: stored.updated_sequence,
            sources,
        });
    }
    Ok(candidates)
}

pub(super) async fn read_issue_list_page(
    connection: &Connection,
    selection: IssueListSelection<'_>,
) -> Result<StoredIssueListPage, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT issue.issue_id, issue.workspace_id, issue.entity_id,
                    issue.canonical_path, issue.entity_kind, issue.title, issue.priority,
                    issue.state, issue.revision, issue.comment_count, issue.created_sequence,
                    issue.updated_sequence,
                    (SELECT COUNT(*) FROM coordination_entity_projection entity
                     WHERE entity.entity_id = issue.entity_id
                       AND entity.workspace_id = issue.workspace_id
                       AND entity.canonical_path = issue.canonical_path
                       AND entity.kind = issue.entity_kind)
             FROM coordination_issue_current issue
             WHERE issue.workspace_id = ?
             ORDER BY issue.issue_id",
            vec![Value::Text(selection.workspace_id.to_string())],
        )
        .await?;
    let mut items = Vec::with_capacity(selection.limit);
    let mut total = 0_u64;
    let mut after_found = selection.after.is_none();
    let mut has_more = false;
    while let Some(row) = rows.next().await? {
        let issue_id = IssueId::parse(row.get::<String>(0)?)?;
        let stored_workspace = WorkspaceId::parse(row.get::<String>(1)?)?;
        let _stored_entity = EntityId::parse(row.get::<String>(2)?)?;
        let path = HierarchyPath::parse(&row.get::<String>(3)?)?;
        let kind = parse_entity_kind(&row.get::<String>(4)?)?;
        let stored = StoredIssueSummary {
            issue_id: issue_id.clone(),
            path,
            title: parse_normalized_title(row.get::<String>(5)?)?,
            priority: parse_priority(&row.get::<String>(6)?)?,
            state: parse_state(&row.get::<String>(7)?)?,
            revision: IssueRevision::new(from_i64(row.get::<i64>(8)?)?)?,
            comment_count: IssueCommentCount::new(from_i64(row.get::<i64>(9)?)?)?,
            created_sequence: IssueSequence::new(from_i64(row.get::<i64>(10)?)?)?,
            updated_sequence: IssueSequence::new(from_i64(row.get::<i64>(11)?)?)?,
        };
        if stored_workspace != *selection.workspace_id
            || stored.path.kind() != kind
            || row.get::<i64>(12)? != 1
            || stored.updated_sequence < stored.created_sequence
        {
            return Err(LifecycleError::Corrupt(
                "stored issue list row is inconsistent".into(),
            ));
        }
        let in_scope = stored.path == *selection.scope
            || (selection.include_descendants && stored.path.is_descendant_of(selection.scope));
        let selected = in_scope
            && selection
                .states
                .is_none_or(|values| values.contains(&stored.state))
            && selection
                .priorities
                .is_none_or(|values| values.contains(&stored.priority));
        if !selected {
            continue;
        }
        total = total
            .checked_add(1)
            .ok_or(IssueModelError::TotalCountExhausted)?;
        if selection.after.is_some_and(|after| after == &issue_id) {
            after_found = true;
            continue;
        }
        if !after_found {
            continue;
        }
        if items.len() < selection.limit {
            items.push(stored);
        } else {
            has_more = true;
        }
    }
    if !after_found {
        return Err(IssueModelError::InvalidContinuation { field: "after" }.into());
    }
    let next_issue_id = has_more.then(|| {
        items
            .last()
            .expect("a full issue page has a final item")
            .issue_id
            .clone()
    });
    Ok(StoredIssueListPage {
        items,
        total,
        next_issue_id,
    })
}

pub(super) async fn read_issue_history_page(
    connection: &Connection,
    issue: &StoredIssue,
    after: Option<IssueRevision>,
    limit: usize,
) -> Result<StoredIssueHistoryPage, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT history.issue_id, history.revision, history.workspace_id,
                    history.action_kind, runtime.provenance_key, history.role_event_sequence,
                    history.role_workspace_sequence, history.payload_json,
                    history.actor_incarnation
             FROM coordination_issue_activity history
             LEFT JOIN coordination_workspace_runtime runtime
               ON runtime.workspace_id = history.actor_workspace_id
              AND runtime.incarnation = history.actor_incarnation
             WHERE history.issue_id = ? AND history.workspace_id = ?
             ORDER BY history.revision",
            vec![
                Value::Text(issue.issue_id.as_str().to_owned()),
                Value::Text(issue.workspace_id.to_string()),
            ],
        )
        .await?;
    let mut entries = Vec::with_capacity(limit);
    let mut after_found = after.is_none();
    let mut has_more = false;
    let mut expected_revision = 1_u64;
    let mut resulting_priority = None;
    let mut resulting_state = None;
    while let Some(row) = rows.next().await? {
        let issue_id = IssueId::parse(row.get::<String>(0)?)?;
        let revision = IssueRevision::new(from_i64(row.get::<i64>(1)?)?)?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(2)?)?;
        let action_kind = row.get::<String>(3)?;
        let provenance = row.get::<Option<String>>(4)?.ok_or_else(|| {
            LifecycleError::Corrupt("issue history actor workspace is missing".into())
        })?;
        let _actor_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(8)?)?;
        let operation = serde_json::from_str::<IssueHistoryOperation>(&row.get::<String>(7)?)?;
        if issue_id != issue.issue_id
            || workspace_id != issue.workspace_id
            || revision.get() != expected_revision
            || action_kind != operation_text(history_operation(&operation))
        {
            return Err(LifecycleError::Corrupt(
                "stored issue history row is inconsistent".into(),
            ));
        }
        expected_revision = expected_revision
            .checked_add(1)
            .ok_or(IssueModelError::RevisionExhausted)?;
        match &operation {
            IssueHistoryOperation::Created { content }
                if revision.get() == 1
                    && resulting_priority.is_none()
                    && resulting_state.is_none() =>
            {
                resulting_priority = Some(content.priority());
                resulting_state = Some(IssueState::Open);
            }
            IssueHistoryOperation::Edited { content }
                if resulting_priority.is_some() && resulting_state.is_some() =>
            {
                resulting_priority = Some(content.priority());
            }
            IssueHistoryOperation::Commented { .. }
                if resulting_priority.is_some() && resulting_state.is_some() => {}
            IssueHistoryOperation::StateChanged { from, to, .. }
                if resulting_priority.is_some() && resulting_state == Some(*from) =>
            {
                from.ensure_transition(*to)?;
                resulting_state = Some(*to);
            }
            _ => {
                return Err(LifecycleError::Corrupt(
                    "stored issue history transition is inconsistent".into(),
                ));
            }
        }
        let entry = IssueHistoryEntry::new(
            issue_id,
            revision,
            WorkspaceProvenanceKey::parse(provenance)?,
            IssueSequence::new(from_i64(row.get::<i64>(5)?)?)?,
            IssueSequence::new(from_i64(row.get::<i64>(6)?)?)?,
            operation,
            resulting_priority.expect("validated issue priority"),
            resulting_state.expect("validated issue state"),
        );
        if after.is_some_and(|after| after == revision) {
            after_found = true;
            continue;
        }
        if !after_found {
            continue;
        }
        if entries.len() < limit {
            entries.push(entry);
        } else {
            has_more = true;
        }
    }
    if expected_revision
        != issue
            .revision
            .get()
            .checked_add(1)
            .ok_or(IssueModelError::RevisionExhausted)?
    {
        return Err(LifecycleError::Corrupt(
            "issue history does not cover the current revision".into(),
        ));
    }
    if resulting_priority != Some(issue.content.priority()) || resulting_state != Some(issue.state)
    {
        return Err(LifecycleError::Corrupt(
            "issue history does not produce the current issue state".into(),
        ));
    }
    if !after_found {
        return Err(IssueModelError::InvalidContinuation {
            field: "history_after_revision",
        }
        .into());
    }
    let next_revision = has_more.then(|| {
        entries
            .last()
            .expect("a full history page has a final entry")
            .revision()
    });
    Ok(StoredIssueHistoryPage {
        entries,
        next_revision,
    })
}

pub(super) async fn persist_event(
    connection: &Connection,
    event: &IssueMutationEvent,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let event_sequence = to_i64(event_sequence)?;
    let workspace_sequence = to_i64(workspace_sequence)?;
    let event_identity = event_id.to_string();
    let issue_identity = event.issue_id.as_str().to_owned();
    let workspace_identity = event.workspace_id.to_string();
    let path = event.attachment.canonical_path.to_string();
    let action_kind = operation_text(event.operation()).to_owned();
    let event_json = serde_json::to_string(event)?;
    let history_json = serde_json::to_string(&event.history)?;
    let command_json = serde_json::to_string(&event.command)?;
    let receipt_json = serde_json::to_string(&event.receipt)?;
    let changed = connection
        .sql_execute(
            "INSERT INTO coordination_issue_events (
                event_id, activity_id, workspace_id, workspace_incarnation, issue_id,
                canonical_path, revision, issue_cursor, role_event_sequence,
                role_workspace_sequence, actor_workspace_id, actor_incarnation,
                batch_ordinal, action_ordinal, action_kind, event_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0, ?, ?)",
            vec![
                Value::Text(event_identity.clone()),
                Value::Text(event_identity.clone()),
                Value::Text(workspace_identity.clone()),
                Value::Text(event.workspace_incarnation.to_string()),
                Value::Text(issue_identity.clone()),
                Value::Text(path.clone()),
                Value::Integer(to_i64(event.result_revision.get())?),
                Value::Integer(to_i64(event.result_cursor.get())?),
                Value::Integer(event_sequence),
                Value::Integer(workspace_sequence),
                Value::Text(event.actor_workspace_id.to_string()),
                Value::Text(event.actor_incarnation.to_string()),
                Value::Text(action_kind.clone()),
                Value::Text(event_json),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "issue event insert did not affect exactly one row".into(),
        ));
    }
    let values = vec![
        Value::Text(issue_identity.clone()),
        Value::Text(workspace_identity.clone()),
        Value::Text(event.attachment.entity_id.to_string()),
        Value::Text(path.clone()),
        Value::Text(entity_kind_text(event.attachment.entity_kind).to_owned()),
        Value::Text(event.resulting_content.title().as_str().to_owned()),
        Value::Text(event.resulting_content.detail().as_str().to_owned()),
        Value::Text(event.resulting_content.priority().as_str().to_owned()),
        Value::Text(event.resulting_state.as_str().to_owned()),
        Value::Integer(to_i64(event.result_revision.get())?),
        Value::Integer(to_i64(event.resulting_comment_count.get())?),
        Value::Integer(event_sequence),
    ];
    match event.operation() {
        IssueOperation::Create => {
            let mut insert = values;
            insert.push(Value::Integer(event_sequence));
            let changed = connection
                .sql_execute(
                    "INSERT INTO coordination_issue_current (
                        issue_id, workspace_id, entity_id, canonical_path, entity_kind,
                        title, body, priority, state, labels_json, attributes_json,
                        references_json, revision, comment_count, created_sequence,
                        updated_sequence
                     ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, '[]', '{}', '[]', ?, ?, ?, ?)",
                    insert,
                )
                .await?;
            if changed != 1 {
                return Err(LifecycleError::Corrupt(
                    "issue insert did not affect exactly one current row".into(),
                ));
            }
        }
        IssueOperation::Edit | IssueOperation::Comment | IssueOperation::Transition => {
            let changed = connection
                .sql_execute(
                    "UPDATE coordination_issue_current SET
                        title = ?, body = ?, priority = ?, state = ?, revision = ?,
                        comment_count = ?, updated_sequence = ?
                     WHERE issue_id = ? AND workspace_id = ?",
                    vec![
                        values[5].clone(),
                        values[6].clone(),
                        values[7].clone(),
                        values[8].clone(),
                        values[9].clone(),
                        values[10].clone(),
                        Value::Integer(event_sequence),
                        values[0].clone(),
                        values[1].clone(),
                    ],
                )
                .await?;
            if changed != 1 {
                return Err(LifecycleError::Corrupt(
                    "issue update did not affect exactly one current row".into(),
                ));
            }
        }
    }
    let changed = connection
        .sql_execute(
            "INSERT INTO coordination_issue_activity (
                activity_id, event_id, issue_id, revision, workspace_id, canonical_path,
                action_kind, actor_workspace_id, actor_incarnation, role_event_sequence,
                role_workspace_sequence, payload_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(event_identity.clone()),
                Value::Text(event_identity.clone()),
                Value::Text(issue_identity.clone()),
                Value::Integer(to_i64(event.result_revision.get())?),
                Value::Text(workspace_identity.clone()),
                Value::Text(path),
                Value::Text(action_kind),
                Value::Text(event.actor_workspace_id.to_string()),
                Value::Text(event.actor_incarnation.to_string()),
                Value::Integer(event_sequence),
                Value::Integer(workspace_sequence),
                Value::Text(history_json),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "issue history insert did not affect exactly one row".into(),
        ));
    }
    let changed = connection
        .sql_execute(
            "INSERT INTO coordination_issue_receipts (
                receipt_id, actor_workspace_id, actor_incarnation, request_key,
                workspace_id, incarnation, operation, expected_issue_cursor,
                result_issue_cursor, request_json, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(event_identity),
                Value::Text(event.actor_workspace_id.to_string()),
                Value::Text(event.actor_incarnation.to_string()),
                Value::Text(event.request_key.as_str().to_owned()),
                Value::Text(workspace_identity.clone()),
                Value::Text(event.workspace_incarnation.to_string()),
                Value::Text(receipt_storage_operation(event.operation()).to_owned()),
                Value::Integer(to_i64(event.command.expected_cursor().get())?),
                Value::Integer(to_i64(event.result_cursor.get())?),
                Value::Text(command_json),
                Value::Text(receipt_json),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "issue receipt insert did not affect exactly one row".into(),
        ));
    }
    update_legacy_search_projection(connection, event, &workspace_identity, &issue_identity)
        .await?;
    let changed = connection
        .sql_execute(
            "UPDATE coordination_issue_metadata SET issue_cursor = ? WHERE workspace_id = ?",
            vec![
                Value::Integer(to_i64(event.result_cursor.get())?),
                Value::Text(event.workspace_id.to_string()),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "issue cursor update did not affect exactly one metadata row".into(),
        ));
    }
    Ok(())
}

pub(super) async fn persist_create_batch(
    connection: &Connection,
    batch: &IssueCreateBatchEvent,
    role_event_sequence: u64,
    role_workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let role_event_sequence = to_i64(role_event_sequence)?;
    let role_workspace_sequence = to_i64(role_workspace_sequence)?;
    for row in &batch.rows {
        persist_create_row(
            connection,
            batch,
            row,
            role_event_sequence,
            role_workspace_sequence,
        )
        .await?;
    }
    execute_exactly_one(
        connection,
        "INSERT INTO coordination_issue_receipts (
            receipt_id, actor_workspace_id, actor_incarnation, request_key,
            workspace_id, incarnation, operation, expected_issue_cursor,
            result_issue_cursor, request_json, result_json
         ) VALUES (?, ?, ?, ?, ?, ?, 'create', ?, ?, ?, ?)",
        vec![
            Value::Text(batch.receipt_id.to_string()),
            Value::Text(batch.actor_workspace_id.to_string()),
            Value::Text(batch.actor_incarnation.to_string()),
            Value::Text(batch.request_key.as_str().to_owned()),
            Value::Text(batch.workspace_id.to_string()),
            Value::Text(batch.workspace_incarnation.to_string()),
            Value::Integer(to_i64(batch.expected_cursor.get())?),
            Value::Integer(to_i64(batch.result_cursor.get())?),
            Value::Text(batch.request_json.clone()),
            Value::Text(batch.result_json.clone()),
        ],
        "issue create receipt insert",
    )
    .await?;
    execute_exactly_one(
        connection,
        "UPDATE coordination_issue_metadata SET issue_cursor = ?
         WHERE workspace_id = ? AND issue_cursor = ?",
        vec![
            Value::Integer(to_i64(batch.result_cursor.get())?),
            Value::Text(batch.workspace_id.to_string()),
            Value::Integer(to_i64(batch.expected_cursor.get())?),
        ],
        "issue create cursor update",
    )
    .await
}

pub(super) async fn persist_update_batch(
    connection: &Connection,
    batch: &IssueUpdateBatchEvent,
    role_event_sequence: u64,
    role_workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let role_event_sequence = to_i64(role_event_sequence)?;
    let role_workspace_sequence = to_i64(role_workspace_sequence)?;
    for row in &batch.rows {
        persist_update_row(
            connection,
            batch,
            row,
            role_event_sequence,
            role_workspace_sequence,
        )
        .await?;
    }
    execute_exactly_one(
        connection,
        "INSERT INTO coordination_issue_receipts (
            receipt_id, actor_workspace_id, actor_incarnation, request_key,
            workspace_id, incarnation, operation, expected_issue_cursor,
            result_issue_cursor, request_json, result_json
         ) VALUES (?, ?, ?, ?, ?, ?, 'update', ?, ?, ?, ?)",
        vec![
            Value::Text(batch.receipt_id.to_string()),
            Value::Text(batch.actor_workspace_id.to_string()),
            Value::Text(batch.actor_incarnation.to_string()),
            Value::Text(batch.request_key.as_str().to_owned()),
            Value::Text(batch.workspace_id.to_string()),
            Value::Text(batch.workspace_incarnation.to_string()),
            Value::Integer(to_i64(batch.expected_cursor.get())?),
            Value::Integer(to_i64(batch.result_cursor.get())?),
            Value::Text(batch.request_json.clone()),
            Value::Text(batch.result_json.clone()),
        ],
        "issue update receipt insert",
    )
    .await?;
    execute_exactly_one(
        connection,
        "UPDATE coordination_issue_metadata SET issue_cursor = ?
         WHERE workspace_id = ? AND issue_cursor = ?",
        vec![
            Value::Integer(to_i64(batch.result_cursor.get())?),
            Value::Text(batch.workspace_id.to_string()),
            Value::Integer(to_i64(batch.expected_cursor.get())?),
        ],
        "issue update cursor update",
    )
    .await
}

async fn persist_update_row(
    connection: &Connection,
    batch: &IssueUpdateBatchEvent,
    row: &IssueUpdateRowEvent,
    role_event_sequence: i64,
    role_workspace_sequence: i64,
) -> Result<(), LifecycleError> {
    let current = row.mutation.current();
    let issue_id = current.issue_id().as_str().to_owned();
    let workspace_id = batch.workspace_id.to_string();
    let path = current.path().to_string();
    let row_json = serde_json::to_string(row)?;
    for (action_ordinal, (persisted, identity)) in row
        .mutation
        .events()
        .iter()
        .zip(&row.action_identities)
        .enumerate()
    {
        let action_kind = persisted_action_kind(persisted.action());
        execute_exactly_one(
            connection,
            "INSERT INTO coordination_issue_events (
                event_id, activity_id, workspace_id, workspace_incarnation, issue_id,
                canonical_path, revision, issue_cursor, role_event_sequence,
                role_workspace_sequence, actor_workspace_id, actor_incarnation,
                batch_ordinal, action_ordinal, action_kind, event_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(identity.event_id.to_string()),
                Value::Text(identity.activity_id.to_string()),
                Value::Text(workspace_id.clone()),
                Value::Text(batch.workspace_incarnation.to_string()),
                Value::Text(issue_id.clone()),
                Value::Text(path.clone()),
                Value::Integer(to_i64(persisted.revision().get())?),
                Value::Integer(to_i64(batch.result_cursor.get())?),
                Value::Integer(role_event_sequence),
                Value::Integer(role_workspace_sequence),
                Value::Text(batch.actor_workspace_id.to_string()),
                Value::Text(batch.actor_incarnation.to_string()),
                Value::Integer(i64::from(row.batch_ordinal)),
                Value::Integer(to_i64(action_ordinal as u64)?),
                Value::Text(action_kind.to_owned()),
                Value::Text(row_json.clone()),
            ],
            "issue update event insert",
        )
        .await?;
        execute_exactly_one(
            connection,
            "INSERT INTO coordination_issue_activity (
                activity_id, event_id, issue_id, revision, workspace_id, canonical_path,
                action_kind, actor_workspace_id, actor_incarnation, role_event_sequence,
                role_workspace_sequence, payload_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(identity.activity_id.to_string()),
                Value::Text(identity.event_id.to_string()),
                Value::Text(issue_id.clone()),
                Value::Integer(to_i64(persisted.revision().get())?),
                Value::Text(workspace_id.clone()),
                Value::Text(path.clone()),
                Value::Text(action_kind.to_owned()),
                Value::Text(batch.actor_workspace_id.to_string()),
                Value::Text(batch.actor_incarnation.to_string()),
                Value::Integer(role_event_sequence),
                Value::Integer(role_workspace_sequence),
                Value::Text(serde_json::to_string(persisted)?),
            ],
            "issue update activity insert",
        )
        .await?;
        if let super::issues::IssuePersistedAction::Commented { body } = persisted.action() {
            insert_search_value(
                connection,
                &workspace_id,
                &issue_id,
                "comment",
                persisted.revision().get(),
                "",
                body.as_str(),
            )
            .await?;
        }
    }

    let content = current.content();
    execute_exactly_one(
        connection,
        "UPDATE coordination_issue_current SET
            title = ?, body = ?, priority = ?, state = ?, labels_json = ?,
            attributes_json = ?, references_json = ?, revision = ?, comment_count = ?,
            updated_sequence = ?
         WHERE issue_id = ? AND workspace_id = ?",
        vec![
            Value::Text(content.title().as_str().to_owned()),
            Value::Text(content.body().as_str().to_owned()),
            Value::Text(content.priority().as_str().to_owned()),
            Value::Text(current.state().as_str().to_owned()),
            Value::Text(serde_json::to_string(&content.labels().as_strings())?),
            Value::Text(content.attributes().canonical_json()),
            Value::Text(content.references().canonical_json()),
            Value::Integer(to_i64(current.revision().get())?),
            Value::Integer(to_i64(current.comment_count().get())?),
            Value::Integer(role_event_sequence),
            Value::Text(issue_id.clone()),
            Value::Text(workspace_id.clone()),
        ],
        "issue update current projection",
    )
    .await?;
    for table in [
        "coordination_issue_labels",
        "coordination_issue_attribute_values",
        "coordination_issue_references",
    ] {
        connection
            .sql_execute(
                format!("DELETE FROM {table} WHERE workspace_id = ? AND issue_id = ?"),
                vec![
                    Value::Text(workspace_id.clone()),
                    Value::Text(issue_id.clone()),
                ],
            )
            .await?;
    }
    connection
        .sql_execute(
            "DELETE FROM coordination_issue_search_projection
             WHERE workspace_id = ? AND issue_id = ? AND source_kind <> 'comment'",
            vec![
                Value::Text(workspace_id.clone()),
                Value::Text(issue_id.clone()),
            ],
        )
        .await?;
    persist_create_classification(connection, &workspace_id, &issue_id, content).await?;
    persist_create_search(connection, &workspace_id, &issue_id, content).await
}

async fn persist_create_row(
    connection: &Connection,
    batch: &IssueCreateBatchEvent,
    row: &IssueCreateRowEvent,
    role_event_sequence: i64,
    role_workspace_sequence: i64,
) -> Result<(), LifecycleError> {
    let current = row.mutation.current();
    let persisted = row
        .mutation
        .events()
        .first()
        .ok_or_else(|| LifecycleError::Corrupt("issue create row has no event".into()))?;
    let issue_id = current.issue_id().as_str().to_owned();
    let workspace_id = batch.workspace_id.to_string();
    let path = current.path().to_string();
    let content = current.content();
    let labels_json = serde_json::to_string(&content.labels().as_strings())?;
    let attributes_json = content.attributes().canonical_json();
    let references_json = content.references().canonical_json();
    execute_exactly_one(
        connection,
        "INSERT INTO coordination_issue_events (
            event_id, activity_id, workspace_id, workspace_incarnation, issue_id,
            canonical_path, revision, issue_cursor, role_event_sequence,
            role_workspace_sequence, actor_workspace_id, actor_incarnation,
            batch_ordinal, action_ordinal, action_kind, event_json
         ) VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?, ?, ?, ?, ?, 0, 'create', ?)",
        vec![
            Value::Text(row.event_id.to_string()),
            Value::Text(row.activity_id.to_string()),
            Value::Text(workspace_id.clone()),
            Value::Text(batch.workspace_incarnation.to_string()),
            Value::Text(issue_id.clone()),
            Value::Text(path.clone()),
            Value::Integer(to_i64(batch.result_cursor.get())?),
            Value::Integer(role_event_sequence),
            Value::Integer(role_workspace_sequence),
            Value::Text(batch.actor_workspace_id.to_string()),
            Value::Text(batch.actor_incarnation.to_string()),
            Value::Integer(i64::from(row.batch_ordinal)),
            Value::Text(serde_json::to_string(row)?),
        ],
        "issue create event insert",
    )
    .await?;
    execute_exactly_one(
        connection,
        "INSERT INTO coordination_issue_current (
            issue_id, workspace_id, entity_id, canonical_path, entity_kind,
            title, body, priority, state, labels_json, attributes_json,
            references_json, revision, comment_count, created_sequence,
            updated_sequence
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'open', ?, ?, ?, 1, 0, ?, ?)",
        vec![
            Value::Text(issue_id.clone()),
            Value::Text(workspace_id.clone()),
            Value::Text(row.attachment.entity_id.to_string()),
            Value::Text(path.clone()),
            Value::Text(entity_kind_text(row.attachment.entity_kind).to_owned()),
            Value::Text(content.title().as_str().to_owned()),
            Value::Text(content.body().as_str().to_owned()),
            Value::Text(content.priority().as_str().to_owned()),
            Value::Text(labels_json),
            Value::Text(attributes_json),
            Value::Text(references_json),
            Value::Integer(role_event_sequence),
            Value::Integer(role_event_sequence),
        ],
        "issue create current insert",
    )
    .await?;
    execute_exactly_one(
        connection,
        "INSERT INTO coordination_issue_activity (
            activity_id, event_id, issue_id, revision, workspace_id, canonical_path,
            action_kind, actor_workspace_id, actor_incarnation, role_event_sequence,
            role_workspace_sequence, payload_json
         ) VALUES (?, ?, ?, 1, ?, ?, 'create', ?, ?, ?, ?, ?)",
        vec![
            Value::Text(row.activity_id.to_string()),
            Value::Text(row.event_id.to_string()),
            Value::Text(issue_id.clone()),
            Value::Text(workspace_id.clone()),
            Value::Text(path),
            Value::Text(batch.actor_workspace_id.to_string()),
            Value::Text(batch.actor_incarnation.to_string()),
            Value::Integer(role_event_sequence),
            Value::Integer(role_workspace_sequence),
            Value::Text(serde_json::to_string(persisted)?),
        ],
        "issue create activity insert",
    )
    .await?;
    persist_create_classification(connection, &workspace_id, &issue_id, content).await?;
    persist_create_search(connection, &workspace_id, &issue_id, content).await
}

async fn persist_create_classification(
    connection: &Connection,
    workspace_id: &str,
    issue_id: &str,
    content: &FinalIssueContent,
) -> Result<(), LifecycleError> {
    for label in content.labels().as_strings() {
        execute_exactly_one(
            connection,
            "INSERT INTO coordination_issue_labels (workspace_id, issue_id, label)
             VALUES (?, ?, ?)",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(issue_id.to_owned()),
                Value::Text(label.to_owned()),
            ],
            "issue label insert",
        )
        .await?;
    }
    for (key, value) in content.attributes().as_map() {
        match value {
            serde_json::Value::Array(values) => {
                if values.iter().all(|value| scalar_attribute(value).is_some()) {
                    for (ordinal, value) in values.iter().enumerate() {
                        let (kind, json) = scalar_attribute(value)
                            .expect("a validated scalar array contains only scalar values");
                        execute_exactly_one(
                            connection,
                            "INSERT INTO coordination_issue_attribute_values (
                                workspace_id, issue_id, attribute_key, value_ordinal,
                                value_kind, value_json
                             ) VALUES (?, ?, ?, ?, ?, ?)",
                            vec![
                                Value::Text(workspace_id.to_owned()),
                                Value::Text(issue_id.to_owned()),
                                Value::Text(key.clone()),
                                Value::Integer(to_i64(ordinal as u64)?),
                                Value::Text(kind.to_owned()),
                                Value::Text(json),
                            ],
                            "issue attribute value insert",
                        )
                        .await?;
                    }
                }
            }
            value => {
                if let Some((kind, json)) = scalar_attribute(value) {
                    execute_exactly_one(
                        connection,
                        "INSERT INTO coordination_issue_attribute_values (
                            workspace_id, issue_id, attribute_key, value_ordinal,
                            value_kind, value_json
                         ) VALUES (?, ?, ?, -1, ?, ?)",
                        vec![
                            Value::Text(workspace_id.to_owned()),
                            Value::Text(issue_id.to_owned()),
                            Value::Text(key.clone()),
                            Value::Text(kind.to_owned()),
                            Value::Text(json),
                        ],
                        "issue attribute value insert",
                    )
                    .await?;
                }
            }
        }
    }
    for (ordinal, reference) in content.references().iter().enumerate() {
        let kind = match reference {
            super::issues::IssueReference::File { .. } => "file",
            super::issues::IssueReference::Commit { .. } => "commit",
            super::issues::IssueReference::Issue { .. } => "issue",
            super::issues::IssueReference::Hierarchy { .. } => "hierarchy",
            super::issues::IssueReference::Url { .. } => "url",
        };
        execute_exactly_one(
            connection,
            "INSERT INTO coordination_issue_references (
                workspace_id, issue_id, ordinal, reference_kind, reference_json
             ) VALUES (?, ?, ?, ?, ?)",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(issue_id.to_owned()),
                Value::Integer(to_i64(ordinal as u64)?),
                Value::Text(kind.to_owned()),
                Value::Text(serde_json::to_string(reference)?),
            ],
            "issue reference insert",
        )
        .await?;
    }
    Ok(())
}

async fn persist_create_search(
    connection: &Connection,
    workspace_id: &str,
    issue_id: &str,
    content: &FinalIssueContent,
) -> Result<(), LifecycleError> {
    for (kind, ordinal, key, value) in [
        ("title", 0_u64, "", content.title().as_str()),
        ("body", 0_u64, "", content.body().as_str()),
    ] {
        insert_search_value(
            connection,
            workspace_id,
            issue_id,
            kind,
            ordinal,
            key,
            value,
        )
        .await?;
    }
    for (ordinal, label) in content.labels().as_strings().into_iter().enumerate() {
        insert_search_value(
            connection,
            workspace_id,
            issue_id,
            "label",
            ordinal as u64,
            "",
            label,
        )
        .await?;
    }
    let mut strings = Vec::new();
    for (key, value) in content.attributes().as_map() {
        collect_attribute_strings(key, value, &mut strings);
    }
    for (ordinal, (key, value)) in strings.into_iter().enumerate() {
        if !value.is_empty() {
            insert_search_value(
                connection,
                workspace_id,
                issue_id,
                "attribute",
                ordinal as u64,
                &key,
                &value,
            )
            .await?;
        }
    }
    Ok(())
}

async fn insert_search_value(
    connection: &Connection,
    workspace_id: &str,
    issue_id: &str,
    kind: &str,
    ordinal: u64,
    key: &str,
    value: &str,
) -> Result<(), LifecycleError> {
    execute_exactly_one(
        connection,
        "INSERT INTO coordination_issue_search_projection (
            workspace_id, issue_id, source_kind, source_ordinal, source_key, value_text
         ) VALUES (?, ?, ?, ?, ?, ?)",
        vec![
            Value::Text(workspace_id.to_owned()),
            Value::Text(issue_id.to_owned()),
            Value::Text(kind.to_owned()),
            Value::Integer(to_i64(ordinal)?),
            Value::Text(key.to_owned()),
            Value::Text(value.to_owned()),
        ],
        "issue search value insert",
    )
    .await
}

fn collect_attribute_strings(
    key: &str,
    value: &serde_json::Value,
    output: &mut Vec<(String, String)>,
) {
    match value {
        serde_json::Value::String(value) => output.push((key.to_owned(), value.clone())),
        serde_json::Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                collect_attribute_strings(&format!("{key}[{index}]"), value, output);
            }
        }
        serde_json::Value::Object(values) => {
            for (child, value) in values {
                collect_attribute_strings(&format!("{key}.{child}"), value, output);
            }
        }
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {}
    }
}

fn scalar_attribute(value: &serde_json::Value) -> Option<(&'static str, String)> {
    let kind = match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => return None,
    };
    Some((
        kind,
        serde_json::to_string(value).expect("normalized scalar JSON is serializable"),
    ))
}

async fn execute_exactly_one(
    connection: &Connection,
    sql: &str,
    values: Vec<Value>,
    operation: &str,
) -> Result<(), LifecycleError> {
    if connection.sql_execute(sql, values).await? != 1 {
        return Err(LifecycleError::Corrupt(format!(
            "{operation} did not affect exactly one row"
        )));
    }
    Ok(())
}

fn parse_normalized_title(value: String) -> Result<IssueTitle, LifecycleError> {
    let normalized = IssueTitle::normalize(value.clone())?;
    if normalized.as_str() != value {
        return Err(LifecycleError::Corrupt(
            "stored issue title is not normalized".into(),
        ));
    }
    Ok(normalized)
}

fn parse_normalized_detail(value: String) -> Result<IssueDetail, LifecycleError> {
    let normalized = IssueDetail::normalize(value.clone())?;
    if normalized.as_str() != value {
        return Err(LifecycleError::Corrupt(
            "stored issue detail is not normalized".into(),
        ));
    }
    Ok(normalized)
}

fn parse_priority(value: &str) -> Result<IssuePriority, LifecycleError> {
    match value {
        "low" => Ok(IssuePriority::Low),
        "normal" => Ok(IssuePriority::Normal),
        "high" => Ok(IssuePriority::High),
        "critical" => Ok(IssuePriority::Critical),
        _ => Err(LifecycleError::Corrupt(
            "stored issue priority is invalid".into(),
        )),
    }
}

fn parse_state(value: &str) -> Result<IssueState, LifecycleError> {
    match value {
        "open" => Ok(IssueState::Open),
        "in_progress" => Ok(IssueState::InProgress),
        "blocked" => Ok(IssueState::Blocked),
        "resolved" => Ok(IssueState::Resolved),
        "closed" => Ok(IssueState::Closed),
        _ => Err(LifecycleError::Corrupt(
            "stored issue state is invalid".into(),
        )),
    }
}

const fn operation_text(operation: IssueOperation) -> &'static str {
    match operation {
        IssueOperation::Create => "create",
        IssueOperation::Edit => "edit",
        IssueOperation::Comment => "comment",
        IssueOperation::Transition => "transition",
    }
}

const fn history_operation(operation: &IssueHistoryOperation) -> IssueOperation {
    match operation {
        IssueHistoryOperation::Created { .. } => IssueOperation::Create,
        IssueHistoryOperation::Edited { .. } => IssueOperation::Edit,
        IssueHistoryOperation::Commented { .. } => IssueOperation::Comment,
        IssueHistoryOperation::StateChanged { .. } => IssueOperation::Transition,
    }
}

const fn persisted_action_kind(action: &super::issues::IssuePersistedAction) -> &'static str {
    match action {
        super::issues::IssuePersistedAction::Created { .. } => "create",
        super::issues::IssuePersistedAction::Edited { .. } => "edit",
        super::issues::IssuePersistedAction::Commented { .. } => "comment",
        super::issues::IssuePersistedAction::Transitioned { .. } => "transition",
    }
}

const fn receipt_storage_operation(operation: IssueOperation) -> &'static str {
    match operation {
        IssueOperation::Create => "create",
        IssueOperation::Edit | IssueOperation::Comment | IssueOperation::Transition => "update",
    }
}

fn parse_entity_kind(value: &str) -> Result<EntityKind, LifecycleError> {
    match value {
        "project" => Ok(EntityKind::Project),
        "initiative" => Ok(EntityKind::Initiative),
        "sequence" => Ok(EntityKind::Sequence),
        "cycle" => Ok(EntityKind::Cycle),
        "task" => Ok(EntityKind::Task),
        _ => Err(LifecycleError::Corrupt(
            "stored issue entity kind is invalid".into(),
        )),
    }
}

const fn entity_kind_text(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "project",
        EntityKind::Initiative => "initiative",
        EntityKind::Sequence => "sequence",
        EntityKind::Cycle => "cycle",
        EntityKind::Task => "task",
    }
}

pub(super) async fn validate_issue_ledger_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut final_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_role_events
             WHERE command_kind = 'issue_created'
               AND json_extract(payload_json, '$.event') = 'issue_batch_created'",
            Vec::<Value>::new(),
        )
        .await?;
    if final_rows
        .next()
        .await?
        .is_some_and(|row| row.get::<i64>(0).ok().is_some_and(|count| count > 0))
    {
        return validate_final_issue_create_ledger_read_only(connection).await;
    }
    for (reason, query) in [
        (
            "issue current projection has no authoritative event",
            "SELECT current.updated_sequence
             FROM coordination_issue_current current
             LEFT JOIN coordination_issue_events event
               ON event.workspace_id = current.workspace_id
              AND event.issue_id = current.issue_id
             WHERE event.event_id IS NULL LIMIT 1",
        ),
        (
            "issue event has no current projection",
            "SELECT event.role_event_sequence
             FROM coordination_issue_events event
             LEFT JOIN coordination_issue_current current
               ON current.workspace_id = event.workspace_id
              AND current.issue_id = event.issue_id
             WHERE current.issue_id IS NULL LIMIT 1",
        ),
        (
            "issue metadata does not cover every workspace exactly",
            "SELECT 0
             FROM coordination_workspace_projection workspace
             LEFT JOIN coordination_issue_metadata metadata
               ON metadata.workspace_id = workspace.workspace_id
             WHERE metadata.workspace_id IS NULL
             UNION ALL
             SELECT 0
             FROM coordination_issue_metadata metadata
             LEFT JOIN coordination_workspace_projection workspace
               ON workspace.workspace_id = metadata.workspace_id
             WHERE workspace.workspace_id IS NULL
             LIMIT 1",
        ),
        (
            "issue cursor does not match its single-operation ledger",
            "SELECT 0
             FROM coordination_issue_metadata metadata
             WHERE metadata.issue_cursor <> (
                 SELECT COUNT(*) FROM coordination_issue_events event
                 WHERE event.workspace_id = metadata.workspace_id
             )
                OR metadata.issue_cursor <> COALESCE((
                    SELECT MAX(event.issue_cursor)
                    FROM coordination_issue_events event
                    WHERE event.workspace_id = metadata.workspace_id
                ), 0)
             LIMIT 1",
        ),
        (
            "issue event does not match its role ledger envelope",
            "SELECT event.role_event_sequence
             FROM coordination_issue_events event
             LEFT JOIN coordination_role_events role
               ON role.sequence = event.role_event_sequence
              AND role.workspace_sequence = event.role_workspace_sequence
              AND role.event_id = event.event_id
              AND role.workspace_id = event.workspace_id
             WHERE role.event_id IS NULL
                OR role.command_kind <> CASE event.action_kind
                    WHEN 'create' THEN 'issue_created'
                    WHEN 'edit' THEN 'issue_edited'
                    WHEN 'comment' THEN 'issue_commented'
                    WHEN 'transition' THEN 'issue_state_changed'
                END
                OR role.subject_path <> event.canonical_path
                OR json(role.payload_json) <> json(role.command_json)
                OR json_extract(role.payload_json, '$.mutation') IS NULL
                OR json(event.event_json) <> json(json_extract(role.payload_json, '$.mutation'))
             LIMIT 1",
        ),
        (
            "issue event sequence or projection fields are inconsistent",
            "SELECT event.role_event_sequence
             FROM coordination_issue_events event
             WHERE event.batch_ordinal <> 0 OR event.action_ordinal <> 0
                OR event.activity_id <> event.event_id
                OR event.revision <> (
                    SELECT COUNT(*) FROM coordination_issue_events preceding
                    WHERE preceding.workspace_id = event.workspace_id
                      AND preceding.issue_id = event.issue_id
                      AND preceding.revision <= event.revision
                )
                OR event.issue_cursor <> (
                    SELECT COUNT(*) FROM coordination_issue_events preceding
                    WHERE preceding.workspace_id = event.workspace_id
                      AND preceding.issue_cursor <= event.issue_cursor
                )
                OR (event.revision = 1) <> (event.action_kind = 'create')
                OR json_extract(event.event_json, '$.workspace_id') <> event.workspace_id
                OR json_extract(event.event_json, '$.workspace_incarnation')
                     <> event.workspace_incarnation
                OR json_extract(event.event_json, '$.issue_id') <> event.issue_id
                OR json_extract(event.event_json, '$.attachment.canonical_path')
                     <> event.canonical_path
                OR json_extract(event.event_json, '$.result_revision') <> event.revision
                OR json_extract(event.event_json, '$.result_cursor') <> event.issue_cursor
                OR json_extract(event.event_json, '$.actor_workspace_id')
                     <> event.actor_workspace_id
                OR json_extract(event.event_json, '$.actor_incarnation')
                     <> event.actor_incarnation
             LIMIT 1",
        ),
        (
            "issue activity does not match its authoritative event",
            "SELECT COALESCE(activity.role_event_sequence, event.role_event_sequence, 0)
             FROM coordination_issue_events event
             LEFT JOIN coordination_issue_activity activity
               ON activity.event_id = event.event_id
             WHERE activity.event_id IS NULL
                OR activity.activity_id <> event.activity_id
                OR activity.issue_id <> event.issue_id
                OR activity.revision <> event.revision
                OR activity.workspace_id <> event.workspace_id
                OR activity.canonical_path <> event.canonical_path
                OR activity.action_kind <> event.action_kind
                OR activity.actor_workspace_id <> event.actor_workspace_id
                OR activity.actor_incarnation <> event.actor_incarnation
                OR activity.role_event_sequence <> event.role_event_sequence
                OR activity.role_workspace_sequence <> event.role_workspace_sequence
                OR json(activity.payload_json) <> json(json_extract(event.event_json, '$.history'))
             UNION ALL
             SELECT activity.role_event_sequence
             FROM coordination_issue_activity activity
             LEFT JOIN coordination_issue_events event ON event.event_id = activity.event_id
             WHERE event.event_id IS NULL
             LIMIT 1",
        ),
        (
            "issue current projection does not match its latest event",
            "SELECT current.updated_sequence
             FROM coordination_issue_current current
             JOIN coordination_issue_events latest
               ON latest.workspace_id = current.workspace_id
              AND latest.issue_id = current.issue_id
              AND latest.revision = current.revision
             WHERE current.entity_id <> json_extract(latest.event_json, '$.attachment.entity_id')
                OR current.canonical_path <> latest.canonical_path
                OR current.entity_kind <> json_extract(latest.event_json, '$.attachment.entity_kind')
                OR current.title <> json_extract(latest.event_json, '$.resulting_content.title')
                OR current.body <> json_extract(latest.event_json, '$.resulting_content.detail')
                OR current.priority <> json_extract(latest.event_json, '$.resulting_content.priority')
                OR current.state <> json_extract(latest.event_json, '$.resulting_state')
                OR current.comment_count
                     <> json_extract(latest.event_json, '$.resulting_comment_count')
                OR current.created_sequence <> (
                    SELECT MIN(event.role_event_sequence)
                    FROM coordination_issue_events event
                    WHERE event.workspace_id = current.workspace_id
                      AND event.issue_id = current.issue_id
                )
                OR current.updated_sequence <> latest.role_event_sequence
                OR current.labels_json <> '[]'
                OR current.attributes_json <> '{}'
                OR current.references_json <> '[]'
             LIMIT 1",
        ),
        (
            "legacy issue projection unexpectedly owns final classification rows",
            "SELECT 0 FROM coordination_issue_labels
             UNION ALL SELECT 0 FROM coordination_issue_attribute_values
             UNION ALL SELECT 0 FROM coordination_issue_references
             LIMIT 1",
        ),
        (
            "issue search projection is orphaned or inconsistent",
            "SELECT 0
             FROM coordination_issue_search_projection search
             LEFT JOIN coordination_issue_current current
               ON current.workspace_id = search.workspace_id
              AND current.issue_id = search.issue_id
             LEFT JOIN coordination_issue_activity activity
               ON activity.workspace_id = search.workspace_id
              AND activity.issue_id = search.issue_id
              AND activity.revision = search.source_ordinal
              AND activity.action_kind = 'comment'
             WHERE current.issue_id IS NULL OR search.source_key <> ''
                OR (search.source_kind = 'title'
                    AND (search.source_ordinal <> 0 OR search.value_text <> current.title))
                OR (search.source_kind = 'body'
                    AND (search.source_ordinal <> 0 OR search.value_text <> current.body))
                OR (search.source_kind = 'comment'
                    AND (activity.activity_id IS NULL
                         OR search.value_text <> json_extract(activity.payload_json, '$.body')))
                OR search.source_kind NOT IN ('title', 'body', 'comment')
             LIMIT 1",
        ),
        (
            "issue search projection does not exactly cover current text and comments",
            "SELECT current.updated_sequence
             FROM coordination_issue_current current
             WHERE 1 <> (SELECT COUNT(*) FROM coordination_issue_search_projection search
                          WHERE search.workspace_id = current.workspace_id
                            AND search.issue_id = current.issue_id
                            AND search.source_kind = 'title')
                OR 1 <> (SELECT COUNT(*) FROM coordination_issue_search_projection search
                          WHERE search.workspace_id = current.workspace_id
                            AND search.issue_id = current.issue_id
                            AND search.source_kind = 'body')
                OR (SELECT COUNT(*) FROM coordination_issue_search_projection search
                    WHERE search.workspace_id = current.workspace_id
                      AND search.issue_id = current.issue_id
                      AND search.source_kind = 'comment')
                   <> (SELECT COUNT(*) FROM coordination_issue_activity activity
                       WHERE activity.workspace_id = current.workspace_id
                         AND activity.issue_id = current.issue_id
                         AND activity.action_kind = 'comment')
             LIMIT 1",
        ),
        (
            "issue receipt does not match its single authoritative event",
            "SELECT COALESCE(event.role_event_sequence, 0)
             FROM coordination_issue_receipts receipt
             LEFT JOIN coordination_issue_events event
               ON event.workspace_id = receipt.workspace_id
              AND event.issue_cursor = receipt.result_issue_cursor
             WHERE event.event_id IS NULL
                OR receipt.receipt_id <> event.event_id
                OR receipt.actor_workspace_id <> event.actor_workspace_id
                OR receipt.actor_incarnation <> event.actor_incarnation
                OR receipt.incarnation <> event.workspace_incarnation
                OR receipt.expected_issue_cursor + 1 <> receipt.result_issue_cursor
                OR receipt.operation <> CASE event.action_kind
                    WHEN 'create' THEN 'create' ELSE 'update' END
                OR receipt.request_key <> json_extract(event.event_json, '$.request_key')
                OR json(receipt.request_json) <> json(json_extract(event.event_json, '$.command'))
                OR json(receipt.result_json) <> json(json_extract(event.event_json, '$.receipt'))
             UNION ALL
             SELECT event.role_event_sequence
             FROM coordination_issue_events event
             LEFT JOIN coordination_issue_receipts receipt
               ON receipt.workspace_id = event.workspace_id
              AND receipt.result_issue_cursor = event.issue_cursor
             WHERE receipt.receipt_id IS NULL
             LIMIT 1",
        ),
    ] {
        let mut rows = connection.sql_query(query, Vec::<Value>::new()).await?;
        if let Some(row) = rows.next().await? {
            let sequence = row
                .get::<i64>(0)
                .ok()
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or(0);
            return Err(issue_corrupt(sequence, reason));
        }
    }

    validate_typed_issue_events(connection).await
}

async fn validate_final_issue_create_ledger_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    for (reason, query) in [
        (
            "issue cursor does not match its batch ledger",
            "SELECT 0 FROM coordination_issue_metadata metadata
             WHERE metadata.issue_cursor <> COALESCE((
                 SELECT COUNT(DISTINCT event.issue_cursor)
                 FROM coordination_issue_events event
                 WHERE event.workspace_id = metadata.workspace_id
             ), 0)
                OR metadata.issue_cursor <> COALESCE((
                 SELECT MAX(event.issue_cursor)
                 FROM coordination_issue_events event
                 WHERE event.workspace_id = metadata.workspace_id
             ), 0)
             LIMIT 1",
        ),
        (
            "issue event does not match its batch role envelope",
            "SELECT event.role_event_sequence
             FROM coordination_issue_events event
             LEFT JOIN coordination_role_events role
               ON role.sequence = event.role_event_sequence
              AND role.workspace_sequence = event.role_workspace_sequence
              AND role.workspace_id = event.workspace_id
             WHERE role.event_id IS NULL
                OR role.command_kind <> CASE json_extract(role.payload_json, '$.event')
                    WHEN 'issue_batch_created' THEN 'issue_created'
                    WHEN 'issue_batch_updated' THEN 'issue_updated'
                    ELSE ''
                END
                OR json(role.command_json) <> json(role.payload_json)
                OR role.event_id <> json_extract(role.payload_json, '$.mutation.role_event_id')
                OR role.subject_path <>
                   json_extract(role.payload_json, '$.mutation.rows[0].mutation.current.path')
                OR event.workspace_incarnation <>
                   json_extract(role.payload_json, '$.mutation.workspace_incarnation')
                OR event.actor_workspace_id <>
                   json_extract(role.payload_json, '$.mutation.actor_workspace_id')
                OR event.actor_incarnation <>
                   json_extract(role.payload_json, '$.mutation.actor_incarnation')
                OR event.issue_cursor <>
                   json_extract(role.payload_json, '$.mutation.result_cursor')
                OR event.issue_cursor < 1
                OR json(event.event_json) <> json(json_extract(
                    role.payload_json,
                    '$.mutation.rows[' || event.batch_ordinal || ']'
                ))
                OR event.issue_id <> json_extract(
                    event.event_json,
                    '$.mutation.events[' || event.action_ordinal || '].issue_id'
                )
                OR event.canonical_path <> json_extract(
                    event.event_json,
                    '$.mutation.events[' || event.action_ordinal || '].path'
                )
                OR event.revision <> json_extract(
                    event.event_json,
                    '$.mutation.events[' || event.action_ordinal || '].revision'
                )
                OR event.action_kind <> CASE json_extract(
                    event.event_json,
                    '$.mutation.events[' || event.action_ordinal || '].action.action'
                )
                    WHEN 'created' THEN 'create'
                    WHEN 'edited' THEN 'edit'
                    WHEN 'commented' THEN 'comment'
                    WHEN 'transitioned' THEN 'transition'
                    ELSE ''
                END
                OR event.event_id <> CASE json_extract(role.payload_json, '$.event')
                    WHEN 'issue_batch_created' THEN json_extract(
                        role.payload_json,
                        '$.mutation.rows[' || event.batch_ordinal || '].event_id'
                    )
                    WHEN 'issue_batch_updated' THEN json_extract(
                        role.payload_json,
                        '$.mutation.rows[' || event.batch_ordinal ||
                        '].action_identities[' || event.action_ordinal || '].event_id'
                    )
                END
                OR event.activity_id <> CASE json_extract(role.payload_json, '$.event')
                    WHEN 'issue_batch_created' THEN json_extract(
                        role.payload_json,
                        '$.mutation.rows[' || event.batch_ordinal || '].activity_id'
                    )
                    WHEN 'issue_batch_updated' THEN json_extract(
                        role.payload_json,
                        '$.mutation.rows[' || event.batch_ordinal ||
                        '].action_identities[' || event.action_ordinal || '].activity_id'
                    )
                END
             LIMIT 1",
        ),
        (
            "issue batch ordinals are not contiguous and complete",
            "SELECT role_event_sequence FROM coordination_issue_events
             GROUP BY role_event_sequence
             HAVING MIN(batch_ordinal) <> 0
                 OR MAX(batch_ordinal) + 1 <> COUNT(DISTINCT batch_ordinal)
             UNION ALL
             SELECT role_event_sequence FROM coordination_issue_events
             GROUP BY role_event_sequence, batch_ordinal
             HAVING MIN(action_ordinal) <> 0
                 OR MAX(action_ordinal) + 1 <> COUNT(*)
                 OR COUNT(DISTINCT action_ordinal) <> COUNT(*)
             LIMIT 1",
        ),
        (
            "issue current projection differs from its latest event",
            "SELECT current.updated_sequence
             FROM coordination_issue_current current
             LEFT JOIN coordination_issue_events event
               ON event.workspace_id = current.workspace_id
              AND event.issue_id = current.issue_id
              AND event.revision = current.revision
             WHERE event.event_id IS NULL
                OR current.entity_id <> json_extract(event.event_json, '$.attachment.entity_id')
                OR current.canonical_path <> json_extract(
                    event.event_json, '$.mutation.current.path'
                )
                OR current.title <> json_extract(
                    event.event_json, '$.mutation.current.content.title'
                )
                OR current.body <> json_extract(
                    event.event_json, '$.mutation.current.content.body'
                )
                OR current.priority <> json_extract(
                    event.event_json, '$.mutation.current.content.priority'
                )
                OR current.state <> json_extract(
                    event.event_json, '$.mutation.current.state'
                )
                OR current.revision <> json_extract(
                    event.event_json, '$.mutation.current.revision'
                )
                OR current.comment_count <> json_extract(
                    event.event_json, '$.mutation.current.comment_count'
                )
                OR current.labels_json <> json_extract(
                    event.event_json, '$.mutation.current.content.labels'
                )
                OR current.attributes_json <> json_extract(
                    event.event_json, '$.mutation.current.content.attributes'
                )
                OR current.references_json <> json_extract(
                    event.event_json, '$.mutation.current.content.references'
                )
                OR current.created_sequence <> (
                    SELECT MIN(created.role_event_sequence)
                    FROM coordination_issue_events created
                    WHERE created.workspace_id = current.workspace_id
                      AND created.issue_id = current.issue_id
                )
                OR current.updated_sequence <> event.role_event_sequence
             UNION ALL
             SELECT event.role_event_sequence
             FROM coordination_issue_events event
             LEFT JOIN coordination_issue_current current
               ON current.workspace_id = event.workspace_id
              AND current.issue_id = event.issue_id
             WHERE current.issue_id IS NULL
             LIMIT 1",
        ),
        (
            "issue activity projection differs from its event",
            "SELECT event.role_event_sequence
             FROM coordination_issue_events event
             LEFT JOIN coordination_issue_activity activity
               ON activity.event_id = event.event_id
             WHERE activity.activity_id IS NULL
                OR activity.activity_id <> event.activity_id
                OR activity.issue_id <> event.issue_id
                OR activity.revision <> event.revision
                OR activity.workspace_id <> event.workspace_id
                OR activity.canonical_path <> event.canonical_path
                OR activity.action_kind <> event.action_kind
                OR activity.actor_workspace_id <> event.actor_workspace_id
                OR activity.actor_incarnation <> event.actor_incarnation
                OR activity.role_event_sequence <> event.role_event_sequence
                OR activity.role_workspace_sequence <> event.role_workspace_sequence
                OR json(activity.payload_json) <> json(json_extract(
                    event.event_json,
                    '$.mutation.events[' || event.action_ordinal || ']'
                ))
             UNION ALL
             SELECT activity.role_event_sequence
             FROM coordination_issue_activity activity
             LEFT JOIN coordination_issue_events event ON event.event_id = activity.event_id
             WHERE event.event_id IS NULL
             LIMIT 1",
        ),
        (
            "issue labels do not exactly cover normalized current labels",
            "SELECT current.updated_sequence
             FROM coordination_issue_current current
             WHERE (SELECT COUNT(*) FROM coordination_issue_labels label
                    WHERE label.issue_id = current.issue_id
                      AND label.workspace_id = current.workspace_id)
                   <> json_array_length(current.labels_json)
                OR EXISTS (
                    SELECT 1 FROM coordination_issue_labels label
                    WHERE label.issue_id = current.issue_id
                      AND label.workspace_id = current.workspace_id
                      AND NOT EXISTS (
                          SELECT 1 FROM json_each(current.labels_json) value
                          WHERE value.value = label.label
                      )
                )
             LIMIT 1",
        ),
        (
            "issue references do not exactly cover normalized current references",
            "SELECT current.updated_sequence
             FROM coordination_issue_current current
             WHERE (SELECT COUNT(*) FROM coordination_issue_references reference
                    WHERE reference.issue_id = current.issue_id
                      AND reference.workspace_id = current.workspace_id)
                   <> json_array_length(current.references_json)
                OR EXISTS (
                    SELECT 1 FROM coordination_issue_references reference
                    WHERE reference.issue_id = current.issue_id
                      AND reference.workspace_id = current.workspace_id
                      AND json(reference.reference_json) <> json_extract(
                          current.references_json, '$[' || reference.ordinal || ']'
                      )
                )
             LIMIT 1",
        ),
        (
            "issue create search projection is incomplete or orphaned",
            "SELECT current.updated_sequence
             FROM coordination_issue_current current
             WHERE 1 <> (SELECT COUNT(*) FROM coordination_issue_search_projection search
                          WHERE search.issue_id = current.issue_id
                            AND search.workspace_id = current.workspace_id
                            AND search.source_kind = 'title'
                            AND search.source_ordinal = 0
                            AND search.source_key = ''
                            AND search.value_text = current.title)
                OR 1 <> (SELECT COUNT(*) FROM coordination_issue_search_projection search
                          WHERE search.issue_id = current.issue_id
                            AND search.workspace_id = current.workspace_id
                            AND search.source_kind = 'body'
                            AND search.source_ordinal = 0
                            AND search.source_key = ''
                            AND search.value_text = current.body)
             UNION ALL
             SELECT 0 FROM coordination_issue_search_projection search
             LEFT JOIN coordination_issue_current current
               ON current.workspace_id = search.workspace_id
              AND current.issue_id = search.issue_id
             WHERE current.issue_id IS NULL
             LIMIT 1",
        ),
        (
            "issue receipt does not match its batch role envelope",
            "SELECT COALESCE(role.sequence, 0)
             FROM coordination_issue_receipts receipt
             LEFT JOIN coordination_role_events role
               ON role.workspace_id = receipt.workspace_id
              AND json_extract(role.payload_json, '$.event') IN (
                    'issue_batch_created', 'issue_batch_updated'
              )
              AND json_extract(role.payload_json, '$.mutation.result_cursor')
                    = receipt.result_issue_cursor
             WHERE role.event_id IS NULL
                OR receipt.receipt_id <>
                   json_extract(role.payload_json, '$.mutation.receipt_id')
                OR receipt.request_key <>
                   json_extract(role.payload_json, '$.mutation.request_key')
                OR receipt.actor_workspace_id <>
                   json_extract(role.payload_json, '$.mutation.actor_workspace_id')
                OR receipt.actor_incarnation <>
                   json_extract(role.payload_json, '$.mutation.actor_incarnation')
                OR receipt.incarnation <>
                   json_extract(role.payload_json, '$.mutation.workspace_incarnation')
                OR receipt.operation <> CASE json_extract(role.payload_json, '$.event')
                    WHEN 'issue_batch_created' THEN 'create'
                    WHEN 'issue_batch_updated' THEN 'update'
                END
                OR receipt.expected_issue_cursor + 1 <> receipt.result_issue_cursor
                OR receipt.request_json <>
                   json_extract(role.payload_json, '$.mutation.request_json')
                OR receipt.result_json <>
                   json_extract(role.payload_json, '$.mutation.result_json')
             UNION ALL
             SELECT role.sequence FROM coordination_role_events role
             LEFT JOIN coordination_issue_receipts receipt
               ON receipt.workspace_id = role.workspace_id
              AND receipt.result_issue_cursor =
                  json_extract(role.payload_json, '$.mutation.result_cursor')
             WHERE role.command_kind IN ('issue_created', 'issue_updated')
               AND json_extract(role.payload_json, '$.event') IN (
                    'issue_batch_created', 'issue_batch_updated'
               )
               AND receipt.receipt_id IS NULL
             LIMIT 1",
        ),
    ] {
        let mut rows = connection.sql_query(query, Vec::<Value>::new()).await?;
        if let Some(row) = rows.next().await? {
            let sequence = row
                .get::<i64>(0)
                .ok()
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or(0);
            return Err(issue_corrupt(sequence, reason));
        }
    }

    validate_final_search_projection(connection).await?;

    let mut batches = connection
        .sql_query(
            "SELECT sequence, event_id, workspace_id, subject_path, command_json, payload_json
             FROM coordination_role_events
             WHERE command_kind = 'issue_created'
               AND json_extract(payload_json, '$.event') = 'issue_batch_created'
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = batches.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?)
            .map_err(|_| issue_corrupt(0, "issue batch role sequence is negative"))?;
        let role_event_id = EventId::parse(row.get::<String>(1)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(2)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let subject = HierarchyPath::parse(&row.get::<String>(3)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let command_json = row.get::<String>(4)?;
        let payload_json = row.get::<String>(5)?;
        let payload = serde_json::from_str::<serde_json::Value>(&payload_json)?;
        let batch = serde_json::from_value::<IssueCreateBatchEvent>(payload["mutation"].clone())?;
        if command_json != payload_json
            || batch.role_event_id != role_event_id
            || batch.workspace_id != workspace_id
            || batch.subject_path() != &subject
            || read_create_receipt(
                connection,
                &batch.actor_workspace_id,
                &batch.actor_incarnation,
                &batch.request_key,
            )
            .await
            .map_err(|error| issue_corrupt(sequence, error))?
            .is_none()
        {
            return Err(issue_corrupt(
                sequence,
                "issue create batch typed envelope is inconsistent",
            ));
        }
    }
    let mut batches = connection
        .sql_query(
            "SELECT sequence, event_id, workspace_id, subject_path, command_json, payload_json
             FROM coordination_role_events
             WHERE command_kind = 'issue_updated'
               AND json_extract(payload_json, '$.event') = 'issue_batch_updated'
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = batches.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?)
            .map_err(|_| issue_corrupt(0, "issue update role sequence is negative"))?;
        let role_event_id = EventId::parse(row.get::<String>(1)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(2)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let subject = HierarchyPath::parse(&row.get::<String>(3)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let command_json = row.get::<String>(4)?;
        let payload_json = row.get::<String>(5)?;
        let payload = serde_json::from_str::<serde_json::Value>(&payload_json)?;
        let batch = serde_json::from_value::<IssueUpdateBatchEvent>(payload["mutation"].clone())?;
        if command_json != payload_json
            || batch.role_event_id != role_event_id
            || batch.workspace_id != workspace_id
            || batch.subject_path() != &subject
            || read_update_receipt(
                connection,
                &batch.actor_workspace_id,
                &batch.actor_incarnation,
                &batch.request_key,
            )
            .await
            .map_err(|error| issue_corrupt(sequence, error))?
            .is_none()
        {
            return Err(issue_corrupt(
                sequence,
                "issue update batch typed envelope is inconsistent",
            ));
        }
    }
    Ok(())
}

async fn validate_final_search_projection(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut current_rows = connection
        .sql_query(
            "SELECT workspace_id, issue_id, updated_sequence
             FROM coordination_issue_current ORDER BY workspace_id, issue_id",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = current_rows.next().await? {
        let sequence = u64::try_from(row.get::<i64>(2)?).unwrap_or(0);
        let workspace_id = WorkspaceId::parse(row.get::<String>(0)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let issue_id = IssueId::parse(row.get::<String>(1)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored = read_final_issue(connection, &workspace_id, &issue_id)
            .await
            .map_err(|error| issue_corrupt(sequence, error))?;
        let content = stored.current.content();
        let mut expected_attributes = BTreeSet::<(String, i64, String, String)>::new();
        for (key, value) in content.attributes().as_map() {
            match value {
                serde_json::Value::Array(values)
                    if values.iter().all(|value| scalar_attribute(value).is_some()) =>
                {
                    for (ordinal, value) in values.iter().enumerate() {
                        let (kind, json) = scalar_attribute(value)
                            .expect("validated scalar array contains scalar values");
                        expected_attributes.insert((
                            key.clone(),
                            i64::try_from(ordinal).expect("attribute node maximum fits i64"),
                            kind.into(),
                            json,
                        ));
                    }
                }
                serde_json::Value::Array(_) => {}
                value => {
                    if let Some((kind, json)) = scalar_attribute(value) {
                        expected_attributes.insert((key.clone(), -1, kind.into(), json));
                    }
                }
            }
        }
        let mut actual_attributes = BTreeSet::new();
        let mut attribute_rows = connection
            .sql_query(
                "SELECT attribute_key, value_ordinal, value_kind, value_json
                 FROM coordination_issue_attribute_values
                 WHERE workspace_id = ? AND issue_id = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(issue_id.as_str().to_owned()),
                ],
            )
            .await?;
        while let Some(attribute) = attribute_rows.next().await? {
            actual_attributes.insert((
                attribute.get::<String>(0)?,
                attribute.get::<i64>(1)?,
                attribute.get::<String>(2)?,
                attribute.get::<String>(3)?,
            ));
        }
        if actual_attributes != expected_attributes {
            return Err(issue_corrupt(
                sequence,
                "issue attribute projection differs from current attributes",
            ));
        }
        let mut expected = BTreeSet::<(String, u64, String, String)>::new();
        expected.insert((
            "title".into(),
            0,
            String::new(),
            content.title().as_str().to_owned(),
        ));
        expected.insert((
            "body".into(),
            0,
            String::new(),
            content.body().as_str().to_owned(),
        ));
        for (ordinal, label) in content.labels().as_strings().into_iter().enumerate() {
            expected.insert((
                "label".into(),
                ordinal as u64,
                String::new(),
                label.to_owned(),
            ));
        }
        let mut strings = Vec::new();
        for (key, value) in content.attributes().as_map() {
            collect_attribute_strings(key, value, &mut strings);
        }
        for (ordinal, (key, value)) in strings.into_iter().enumerate() {
            if !value.is_empty() {
                expected.insert(("attribute".into(), ordinal as u64, key, value));
            }
        }
        let mut activities = connection
            .sql_query(
                "SELECT revision, payload_json FROM coordination_issue_activity
                 WHERE workspace_id = ? AND issue_id = ? AND action_kind = 'comment'
                 ORDER BY revision",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(issue_id.as_str().to_owned()),
                ],
            )
            .await?;
        while let Some(activity) = activities.next().await? {
            let revision = from_i64(activity.get::<i64>(0)?)
                .map_err(|error| issue_corrupt(sequence, error))?;
            let event = serde_json::from_str::<super::issues::IssuePersistedEvent>(
                &activity.get::<String>(1)?,
            )
            .map_err(|error| issue_corrupt(sequence, error))?;
            let super::issues::IssuePersistedAction::Commented { body } = event.action() else {
                return Err(issue_corrupt(
                    sequence,
                    "issue comment activity has a non-comment payload",
                ));
            };
            expected.insert((
                "comment".into(),
                revision,
                String::new(),
                body.as_str().to_owned(),
            ));
        }
        let mut actual = BTreeSet::new();
        let mut search_rows = connection
            .sql_query(
                "SELECT source_kind, source_ordinal, source_key, value_text
                 FROM coordination_issue_search_projection
                 WHERE workspace_id = ? AND issue_id = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(issue_id.as_str().to_owned()),
                ],
            )
            .await?;
        while let Some(search) = search_rows.next().await? {
            actual.insert((
                search.get::<String>(0)?,
                from_i64(search.get::<i64>(1)?).map_err(|error| issue_corrupt(sequence, error))?,
                search.get::<String>(2)?,
                search.get::<String>(3)?,
            ));
        }
        if actual != expected {
            return Err(issue_corrupt(
                sequence,
                "issue search projection differs from current content and immutable activity",
            ));
        }
    }
    Ok(())
}

async fn validate_typed_issue_events(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT role_event_sequence, role_workspace_sequence, event_id, activity_id,
                    workspace_id, workspace_incarnation, issue_id, canonical_path,
                    revision, issue_cursor, actor_workspace_id, actor_incarnation,
                    action_kind, event_json
             FROM coordination_issue_events
             ORDER BY role_event_sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut expected_current = BTreeMap::<String, StoredIssue>::new();
    let mut workspace_cursors = BTreeMap::<String, IssueCursor>::new();
    while let Some(row) = rows.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?)
            .map_err(|_| issue_corrupt(0, "issue role event sequence is negative"))?;
        let workspace_sequence = u64::try_from(row.get::<i64>(1)?)
            .map_err(|_| issue_corrupt(sequence, "issue workspace sequence is negative"))?;
        let stored_event_id = EventId::parse(row.get::<String>(2)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_activity_id = EventId::parse(row.get::<String>(3)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_workspace = WorkspaceId::parse(row.get::<String>(4)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(5)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_issue = IssueId::parse(row.get::<String>(6)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_path = HierarchyPath::parse(&row.get::<String>(7)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_revision = IssueRevision::new(
            u64::try_from(row.get::<i64>(8)?)
                .map_err(|_| issue_corrupt(sequence, "issue revision is negative"))?,
        )
        .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_cursor = IssueCursor::new(
            u64::try_from(row.get::<i64>(9)?)
                .map_err(|_| issue_corrupt(sequence, "issue cursor is negative"))?,
        )
        .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_actor = WorkspaceId::parse(row.get::<String>(10)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_actor_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(11)?)
            .map_err(|error| issue_corrupt(sequence, error))?;
        let stored_action = row.get::<String>(12)?;
        let event_json = row.get::<String>(13)?;
        let event = serde_json::from_str::<IssueMutationEvent>(&event_json)
            .map_err(|error| issue_corrupt(sequence, format!("invalid issue event: {error}")))?;
        let workspace_key = stored_workspace.to_string();
        let issue_key = stored_issue.as_str().to_owned();
        let expected_cursor = workspace_cursors
            .get(&workspace_key)
            .copied()
            .unwrap_or(IssueCursor::new(0).map_err(|error| issue_corrupt(sequence, error))?);
        let prior = expected_current.get(&issue_key);
        let semantic_ok = stored_event_id == stored_activity_id
            && event.workspace_id == stored_workspace
            && event.workspace_incarnation == stored_incarnation
            && event.actor_workspace_id == stored_actor
            && event.actor_incarnation == stored_actor_incarnation
            && event.issue_id == stored_issue
            && event.attachment.canonical_path == stored_path
            && event.result_revision == stored_revision
            && event.result_cursor == stored_cursor
            && event.command.expected_cursor() == expected_cursor
            && expected_cursor.advance().ok() == Some(stored_cursor)
            && event.command.path() == &stored_path
            && event.request_key == IssueRequestKey::for_command(&event.command)
            && event.receipt.issue_id() == &stored_issue
            && event.receipt.path() == &stored_path
            && event.receipt.operation() == event.operation()
            && event.receipt.revision() == stored_revision
            && event.receipt.issue_cursor() == stored_cursor
            && event.receipt.state() == event.resulting_state
            && event.receipt.priority() == event.resulting_content.priority()
            && stored_action == operation_text(event.operation())
            && serde_json::to_string(&event).ok().as_deref() == Some(event_json.as_str());
        if !semantic_ok {
            return Err(issue_corrupt(
                sequence,
                "issue event envelope, cursor, or receipt is inconsistent",
            ));
        }
        let (created_sequence, expected_comment_count) = match (&event.command, prior) {
            (super::issues::IssueMutationCommand::Create(command), None)
                if stored_revision.get() == 1
                    && event.resulting_content == *command.content()
                    && event.resulting_state == IssueState::Open
                    && event.resulting_comment_count.get() == 0
                    && event.history
                        == IssueHistoryOperation::Created {
                            content: command.content().clone(),
                        } =>
            {
                (
                    IssueSequence::new(sequence).map_err(|error| issue_corrupt(sequence, error))?,
                    0,
                )
            }
            (super::issues::IssueMutationCommand::Edit(command), Some(current))
                if command.issue_id() == &stored_issue
                    && command.expected_revision() == current.revision
                    && current.revision.advance().ok() == Some(stored_revision)
                    && command.ensure_not_noop(&current.content).is_ok()
                    && event.resulting_content == *command.content()
                    && event.resulting_state == current.state
                    && event.resulting_comment_count == current.comment_count
                    && event.history
                        == IssueHistoryOperation::Edited {
                            content: command.content().clone(),
                        } =>
            {
                (current.created_sequence, current.comment_count.get())
            }
            (super::issues::IssueMutationCommand::Comment(command), Some(current))
                if command.issue_id() == &stored_issue
                    && command.expected_revision() == current.revision
                    && current.revision.advance().ok() == Some(stored_revision)
                    && event.resulting_content == current.content
                    && event.resulting_state == current.state
                    && current.comment_count.advance().ok()
                        == Some(event.resulting_comment_count)
                    && event.history
                        == IssueHistoryOperation::Commented {
                            body: command.body().clone(),
                        } =>
            {
                (
                    current.created_sequence,
                    event.resulting_comment_count.get(),
                )
            }
            (super::issues::IssueMutationCommand::Transition(command), Some(current))
                if command.issue_id() == &stored_issue
                    && command.expected_revision() == current.revision
                    && current.revision.advance().ok() == Some(stored_revision)
                    && command.ensure_transition_from(current.state).is_ok()
                    && event.resulting_content == current.content
                    && event.resulting_state == command.state()
                    && event.resulting_comment_count == current.comment_count
                    && event.history
                        == IssueHistoryOperation::StateChanged {
                            from: current.state,
                            to: command.state(),
                            reason: command.reason().clone(),
                        } =>
            {
                (current.created_sequence, current.comment_count.get())
            }
            _ => {
                return Err(issue_corrupt(
                    sequence,
                    "issue event does not apply to its prior semantic state",
                ));
            }
        };
        expected_current.insert(
            issue_key,
            StoredIssue {
                issue_id: stored_issue,
                workspace_id: stored_workspace,
                attachment: event.attachment,
                content: event.resulting_content,
                state: event.resulting_state,
                revision: stored_revision,
                comment_count: IssueCommentCount::new(expected_comment_count)
                    .map_err(|error| issue_corrupt(sequence, error))?,
                created_sequence,
                updated_sequence: IssueSequence::new(sequence)
                    .map_err(|error| issue_corrupt(sequence, error))?,
            },
        );
        workspace_cursors.insert(workspace_key, stored_cursor);
        let _ = workspace_sequence;
    }

    let mut count_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_issue_current",
            Vec::<Value>::new(),
        )
        .await?;
    let observed = count_rows
        .next()
        .await?
        .ok_or_else(|| issue_corrupt(0, "issue current count is missing"))?
        .get::<i64>(0)?;
    if usize::try_from(observed).ok() != Some(expected_current.len()) {
        return Err(issue_corrupt(
            0,
            "issue current projection count disagrees with its ledger",
        ));
    }
    for expected in expected_current.values() {
        let actual = read_issue(connection, &expected.issue_id)
            .await
            .map_err(|error| issue_corrupt(expected.updated_sequence.get(), error))?;
        if actual.as_ref() != Some(expected) {
            return Err(issue_corrupt(
                expected.updated_sequence.get(),
                "issue current projection differs from its semantic ledger result",
            ));
        }
    }

    let mut receipt_rows = connection
        .sql_query(
            "SELECT actor_workspace_id, actor_incarnation, request_key,
                    result_issue_cursor
             FROM coordination_issue_receipts ORDER BY result_issue_cursor",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = receipt_rows.next().await? {
        let cursor = u64::try_from(row.get::<i64>(3)?).unwrap_or(0);
        let actor = WorkspaceId::parse(row.get::<String>(0)?)
            .map_err(|error| issue_corrupt(cursor, error))?;
        let incarnation = WorkspaceIncarnationId::parse(row.get::<String>(1)?)
            .map_err(|error| issue_corrupt(cursor, error))?;
        let request_key = IssueRequestKey::parse(row.get::<String>(2)?)
            .map_err(|error| issue_corrupt(cursor, error))?;
        if read_receipt(connection, &actor, &incarnation, &request_key)
            .await
            .map_err(|error| issue_corrupt(cursor, error))?
            .is_none()
        {
            return Err(issue_corrupt(
                cursor,
                "issue receipt disappeared during validation",
            ));
        }
    }
    Ok(())
}

fn issue_corrupt(sequence: u64, reason: impl std::fmt::Display) -> CoordinationStoreError {
    CoordinationStoreError::CorruptLedger {
        sequence,
        reason: format!("issue ledger is corrupt: {reason}"),
    }
}

fn from_i64(value: i64) -> Result<u64, LifecycleError> {
    u64::try_from(value).map_err(|_| LifecycleError::Corrupt("negative issue value".into()))
}

fn to_i64(value: u64) -> Result<i64, LifecycleError> {
    i64::try_from(value).map_err(|_| LifecycleError::Corrupt("issue value overflow".into()))
}

pub(super) async fn initialize_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), TursoError> {
    #[cfg(test)]
    {
        let mut tables = connection
            .sql_query(
                "SELECT 1 FROM sqlite_schema
                 WHERE type = 'table' AND name = 'coordination_issue_metadata'
                 LIMIT 1",
                Vec::<Value>::new(),
            )
            .await?;
        if tables.next().await?.is_none() {
            return Ok(());
        }
    }
    connection
        .sql_execute(
            "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
             VALUES (?, 0)",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
pub(super) async fn clear_for_rebuild(connection: &Connection) -> Result<(), TursoError> {
    connection
        .sql_execute_batch(
            "DELETE FROM coordination_issue_activity;
             DELETE FROM coordination_issue_events;
             DELETE FROM coordination_issue_receipts;
             DELETE FROM coordination_issue_search_projection;
             DELETE FROM coordination_issue_references;
             DELETE FROM coordination_issue_attribute_values;
             DELETE FROM coordination_issue_labels;
             DELETE FROM coordination_issue_current;
             DELETE FROM coordination_issue_metadata;",
        )
        .await
}

#[cfg(test)]
pub(super) async fn seed_rebuilt_workspaces(connection: &Connection) -> Result<(), TursoError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
             SELECT workspace_id, 0
             FROM coordination_workspace_projection",
            Vec::<Value>::new(),
        )
        .await?;
    Ok(())
}

pub(super) async fn purge_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), TursoError> {
    let workspace = Value::Text(workspace_id.to_string());
    for table in [
        "coordination_issue_activity",
        "coordination_issue_events",
        "coordination_issue_receipts",
        "coordination_issue_search_projection",
        "coordination_issue_references",
        "coordination_issue_attribute_values",
        "coordination_issue_labels",
        "coordination_issue_current",
        "coordination_issue_metadata",
    ] {
        connection
            .sql_execute(
                format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![workspace.clone()],
            )
            .await?;
    }
    Ok(())
}
