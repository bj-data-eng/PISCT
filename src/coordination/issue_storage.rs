use std::collections::BTreeSet;

use turso::{Connection, Error as TursoError, Value};

use super::{
    domain::{
        CanonicalRepositoryRoot, EntityId, EventId, WorkspaceId, WorkspaceIncarnationId,
        WorkspaceProvenanceKey,
    },
    issue_mutation::{IssueAttachment, IssueMutationEvent},
    issues::{
        IssueCommentCount, IssueContent, IssueCursor, IssueDetail, IssueHistoryEntry,
        IssueHistoryOperation, IssueId, IssueModelError, IssueMutationReceipt, IssueOperation,
        IssuePriority, IssueRequestKey, IssueRevision, IssueSequence, IssueState, IssueTitle,
    },
    lifecycle::LifecycleError,
    path::{EntityKind, HierarchyPath},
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
            "SELECT workspace_id, incarnation, event_id, issue_id, operation, result_json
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
    let workspace_id = WorkspaceId::parse(row.get::<String>(0)?)?;
    let incarnation = WorkspaceIncarnationId::parse(row.get::<String>(1)?)?;
    let _event_id = EventId::parse(row.get::<String>(2)?)?;
    let issue_id = IssueId::parse(row.get::<String>(3)?)?;
    let operation = parse_operation(&row.get::<String>(4)?)?;
    let receipt = serde_json::from_str::<IssueMutationReceipt>(&row.get::<String>(5)?)?;
    if rows.next().await?.is_some()
        || workspace_id != *actor_workspace_id
        || incarnation != *actor_incarnation
        || receipt.issue_id() != &issue_id
        || receipt.operation() != operation
    {
        return Err(LifecycleError::Corrupt(
            "issue receipt identity or result is inconsistent".into(),
        ));
    }
    Ok(Some(receipt))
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
                    issue.entity_kind, issue.title, issue.detail, issue.priority, issue.state,
                    issue.revision, issue.comment_count, issue.created_sequence,
                    issue.updated_sequence,
                    (SELECT COUNT(*) FROM coordination_entity_projection entity
                     WHERE entity.entity_id = issue.entity_id
                       AND entity.workspace_id = issue.workspace_id
                       AND entity.canonical_path = issue.canonical_path
                       AND entity.kind = issue.entity_kind)
             FROM coordination_issues issue WHERE issue.issue_id = ? LIMIT 2",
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
             FROM coordination_issues issue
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
                    history.operation, runtime.provenance_key, history.event_sequence,
                    history.workspace_sequence, history.payload_json,
                    history.resulting_priority, history.resulting_state,
                    history.actor_incarnation
             FROM coordination_issue_history history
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
    while let Some(row) = rows.next().await? {
        let issue_id = IssueId::parse(row.get::<String>(0)?)?;
        let revision = IssueRevision::new(from_i64(row.get::<i64>(1)?)?)?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(2)?)?;
        let operation_text = row.get::<String>(3)?;
        let provenance = row.get::<Option<String>>(4)?.ok_or_else(|| {
            LifecycleError::Corrupt("issue history actor workspace is missing".into())
        })?;
        let _actor_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(10)?)?;
        let operation = serde_json::from_str::<IssueHistoryOperation>(&row.get::<String>(7)?)?;
        if issue_id != issue.issue_id
            || workspace_id != issue.workspace_id
            || revision.get() != expected_revision
            || operation_text != history_operation_text(&operation)
        {
            return Err(LifecycleError::Corrupt(
                "stored issue history row is inconsistent".into(),
            ));
        }
        expected_revision = expected_revision
            .checked_add(1)
            .ok_or(IssueModelError::RevisionExhausted)?;
        let entry = IssueHistoryEntry::new(
            issue_id,
            revision,
            WorkspaceProvenanceKey::parse(provenance)?,
            IssueSequence::new(from_i64(row.get::<i64>(5)?)?)?,
            IssueSequence::new(from_i64(row.get::<i64>(6)?)?)?,
            operation,
            parse_priority(&row.get::<String>(8)?)?,
            parse_state(&row.get::<String>(9)?)?,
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
    let values = vec![
        Value::Text(event.issue_id.as_str().to_owned()),
        Value::Text(event.workspace_id.to_string()),
        Value::Text(event.attachment.entity_id.to_string()),
        Value::Text(event.attachment.canonical_path.to_string()),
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
                    "INSERT INTO coordination_issues (
                        issue_id, workspace_id, entity_id, canonical_path, entity_kind,
                        title, detail, priority, state, revision, comment_count,
                        created_sequence, updated_sequence
                     ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
                    "UPDATE coordination_issues SET
                        title = ?, detail = ?, priority = ?, state = ?, revision = ?,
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
            "INSERT INTO coordination_issue_history (
                issue_id, revision, workspace_id, operation, actor_workspace_id,
                actor_incarnation, event_id, event_sequence, workspace_sequence,
                payload_json, resulting_priority, resulting_state
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(event.issue_id.as_str().to_owned()),
                Value::Integer(to_i64(event.result_revision.get())?),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(history_operation_text(&event.history).to_owned()),
                Value::Text(event.actor_workspace_id.to_string()),
                Value::Text(event.actor_incarnation.to_string()),
                Value::Text(event_id.to_string()),
                Value::Integer(event_sequence),
                Value::Integer(workspace_sequence),
                Value::Text(serde_json::to_string(&event.history)?),
                Value::Text(event.resulting_content.priority().as_str().to_owned()),
                Value::Text(event.resulting_state.as_str().to_owned()),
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
                actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, event_id, issue_id, operation, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(event.actor_workspace_id.to_string()),
                Value::Text(event.actor_incarnation.to_string()),
                Value::Text(event.request_key.as_str().to_owned()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.workspace_incarnation.to_string()),
                Value::Text(event_id.to_string()),
                Value::Text(event.issue_id.as_str().to_owned()),
                Value::Text(operation_text(event.operation()).to_owned()),
                Value::Text(serde_json::to_string(&event.receipt)?),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "issue receipt insert did not affect exactly one row".into(),
        ));
    }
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

fn parse_operation(value: &str) -> Result<IssueOperation, LifecycleError> {
    match value {
        "create" => Ok(IssueOperation::Create),
        "edit" => Ok(IssueOperation::Edit),
        "comment" => Ok(IssueOperation::Comment),
        "transition" => Ok(IssueOperation::Transition),
        _ => Err(LifecycleError::Corrupt(
            "stored issue receipt operation is invalid".into(),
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

const fn history_operation_text(operation: &IssueHistoryOperation) -> &'static str {
    match operation {
        IssueHistoryOperation::Created { .. } => "created",
        IssueHistoryOperation::Edited { .. } => "edited",
        IssueHistoryOperation::Commented { .. } => "commented",
        IssueHistoryOperation::StateChanged { .. } => "state_changed",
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
