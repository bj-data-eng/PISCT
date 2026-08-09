use serde::{Deserialize, Serialize};

use super::{
    domain::{EntityId, WorkspaceId, WorkspaceIncarnationId},
    issue_storage::{self, StoredIssue},
    issues::{
        IssueCommentCount, IssueContent, IssueCursor, IssueHistoryOperation, IssueId,
        IssueMutationCommand, IssueMutationReceipt, IssueOperation, IssueRequestKey, IssueRevision,
        IssueState, NormalizedIssueMutation,
    },
    lifecycle::{LifecycleError, WorkspaceRuntime},
    path::{EntityKind, HierarchyPath},
    store::CoordinationStore,
    transaction_boundary::{MutationClassification, MutationProcedure},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueAttachment {
    pub(super) entity_id: EntityId,
    pub(super) canonical_path: HierarchyPath,
    pub(super) entity_kind: EntityKind,
}

#[cfg(test)]
impl CoordinationStore {
    pub(super) async fn issue_projection_bytes(&self) -> Result<Vec<u8>, LifecycleError> {
        let connection = self.database.connect()?;
        let metadata = collect_rows(
            &connection,
            "SELECT workspace_id, issue_cursor FROM coordination_issue_metadata
             ORDER BY workspace_id",
            2,
        )
        .await?;
        let current = collect_rows(
            &connection,
            "SELECT issue_id, workspace_id, entity_id, canonical_path, entity_kind, title,
                    detail, priority, state, revision, comment_count, created_sequence,
                    updated_sequence
             FROM coordination_issues ORDER BY issue_id",
            13,
        )
        .await?;
        let history = collect_rows(
            &connection,
            "SELECT issue_id, revision, workspace_id, operation, actor_workspace_id,
                    actor_incarnation, event_id, event_sequence, workspace_sequence,
                    payload_json, resulting_priority, resulting_state
             FROM coordination_issue_history ORDER BY issue_id, revision",
            12,
        )
        .await?;
        let receipts = collect_rows(
            &connection,
            "SELECT actor_workspace_id, actor_incarnation, request_key, workspace_id,
                    incarnation, event_id, issue_id, operation, result_json
             FROM coordination_issue_receipts
             ORDER BY actor_workspace_id, actor_incarnation, request_key",
            9,
        )
        .await?;
        serde_json::to_vec(&serde_json::json!({
            "metadata": metadata,
            "current": current,
            "history": history,
            "receipts": receipts,
        }))
        .map_err(LifecycleError::Serialize)
    }

    pub(super) async fn corrupt_latest_issue_event_for_test(&self) -> Result<(), LifecycleError> {
        use super::transaction_boundary::StoreSql as _;
        use turso::Value;

        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT sequence, payload_json FROM coordination_role_events
                 WHERE command_kind LIKE 'issue_%' ORDER BY sequence DESC LIMIT 1",
                Vec::<Value>::new(),
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| LifecycleError::Corrupt("test fixture has no issue event".into()))?;
        let sequence = row.get::<i64>(0)?;
        let mut payload = serde_json::from_str::<serde_json::Value>(&row.get::<String>(1)?)?;
        let cursor = payload["mutation"]["result_cursor"]
            .as_u64()
            .ok_or_else(|| LifecycleError::Corrupt("test issue cursor is missing".into()))?;
        payload["mutation"]["result_cursor"] = serde_json::json!(cursor + 1);
        let payload_json = serde_json::to_string(&payload)?;
        let command_digest = super::sha256::digest_hex(payload_json.as_bytes());
        connection
            .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
            .await?;
        connection
            .sql_execute(
                "UPDATE coordination_role_events
                 SET command_json = ?, payload_json = ?, command_digest = ?
                 WHERE sequence = ?",
                vec![
                    Value::Text(payload_json.clone()),
                    Value::Text(payload_json),
                    Value::Text(command_digest),
                    Value::Integer(sequence),
                ],
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
async fn collect_rows(
    connection: &turso::Connection,
    sql: &str,
    columns: usize,
) -> Result<Vec<Vec<serde_json::Value>>, LifecycleError> {
    use super::transaction_boundary::StoreSql as _;

    let mut rows = connection.sql_query(sql, ()).await?;
    let mut collected = Vec::new();
    while let Some(row) = rows.next().await? {
        let mut values = Vec::with_capacity(columns);
        for index in 0..columns {
            let value = row.get_value(index)?;
            values.push(match value {
                turso::Value::Null => serde_json::Value::Null,
                turso::Value::Integer(value) => serde_json::json!(value),
                turso::Value::Real(value) => serde_json::json!(value),
                turso::Value::Text(value) => serde_json::Value::String(value),
                turso::Value::Blob(value) => serde_json::json!(value),
            });
        }
        collected.push(values);
    }
    Ok(collected)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueMutationEvent {
    pub(super) request_key: IssueRequestKey,
    pub(super) command: IssueMutationCommand,
    pub(super) actor_workspace_id: WorkspaceId,
    pub(super) actor_incarnation: WorkspaceIncarnationId,
    pub(super) workspace_id: WorkspaceId,
    pub(super) workspace_incarnation: WorkspaceIncarnationId,
    pub(super) attachment: IssueAttachment,
    pub(super) issue_id: IssueId,
    pub(super) result_cursor: IssueCursor,
    pub(super) result_revision: IssueRevision,
    pub(super) resulting_content: IssueContent,
    pub(super) resulting_state: IssueState,
    pub(super) resulting_comment_count: IssueCommentCount,
    pub(super) history: IssueHistoryOperation,
    pub(super) receipt: IssueMutationReceipt,
}

impl IssueMutationEvent {
    pub(super) const fn operation(&self) -> IssueOperation {
        self.command.operation()
    }
}

impl CoordinationStore {
    pub(super) async fn mutate_issue(
        &self,
        actor: &WorkspaceRuntime,
        mutation: NormalizedIssueMutation,
    ) -> Result<IssueMutationReceipt, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::MutateIssue,
            MutationClassification::LifecycleIssueMutation,
        )
        .await?;
        let (request_key, command) = mutation.into_parts();

        if let Some(receipt) = issue_storage::read_receipt(
            &transaction,
            actor.workspace_id(),
            actor.incarnation_id(),
            &request_key,
        )
        .await?
        {
            transaction.commit().await?;
            return Ok(receipt);
        }

        issue_storage::require_live_workspace(
            &transaction,
            actor.workspace_id(),
            actor.incarnation_id(),
            actor.provenance_key(),
            actor.canonical_repository(),
        )
        .await?;
        let attachment =
            issue_storage::resolve_attachment(&transaction, actor.workspace_id(), command.path())
                .await?;
        let current = match &command {
            IssueMutationCommand::Create(_) => None,
            IssueMutationCommand::Edit(command) => Some(
                issue_storage::read_bound_issue(
                    &transaction,
                    actor.workspace_id(),
                    command.issue_id(),
                    &attachment,
                )
                .await?,
            ),
            IssueMutationCommand::Comment(command) => Some(
                issue_storage::read_bound_issue(
                    &transaction,
                    actor.workspace_id(),
                    command.issue_id(),
                    &attachment,
                )
                .await?,
            ),
            IssueMutationCommand::Transition(command) => Some(
                issue_storage::read_bound_issue(
                    &transaction,
                    actor.workspace_id(),
                    command.issue_id(),
                    &attachment,
                )
                .await?,
            ),
        };

        let cursor = issue_storage::read_cursor(&transaction, actor.workspace_id()).await?;
        if command.expected_cursor() != cursor {
            return Err(LifecycleError::StaleIssueCursor {
                expected: cursor.get(),
                observed: command.expected_cursor().get(),
            });
        }
        let result_cursor = cursor.advance()?;
        let event = build_event(
            request_key,
            command,
            actor,
            attachment,
            current.as_ref(),
            result_cursor,
        )?;
        let receipt = event.receipt.clone();
        super::lifecycle::append_issue_event_in_transaction(&transaction, &event).await?;
        transaction.commit().await?;
        Ok(receipt)
    }
}

fn build_event(
    request_key: IssueRequestKey,
    command: IssueMutationCommand,
    actor: &WorkspaceRuntime,
    attachment: IssueAttachment,
    current: Option<&StoredIssue>,
    result_cursor: IssueCursor,
) -> Result<IssueMutationEvent, LifecycleError> {
    let (issue_id, result_revision, resulting_content, resulting_state, comment_count, history) =
        match &command {
            IssueMutationCommand::Create(command) => (
                IssueId::generate(),
                IssueRevision::new(1)?,
                command.content().clone(),
                IssueState::Open,
                IssueCommentCount::new(0)?,
                IssueHistoryOperation::Created {
                    content: command.content().clone(),
                },
            ),
            IssueMutationCommand::Edit(command) => {
                let current = require_revision(current, command.expected_revision())?;
                command.ensure_not_noop(&current.content)?;
                (
                    current.issue_id.clone(),
                    current.revision.advance()?,
                    command.content().clone(),
                    current.state,
                    current.comment_count,
                    IssueHistoryOperation::Edited {
                        content: command.content().clone(),
                    },
                )
            }
            IssueMutationCommand::Comment(command) => {
                let current = require_revision(current, command.expected_revision())?;
                (
                    current.issue_id.clone(),
                    current.revision.advance()?,
                    current.content.clone(),
                    current.state,
                    current.comment_count.advance()?,
                    IssueHistoryOperation::Commented {
                        body: command.body().clone(),
                    },
                )
            }
            IssueMutationCommand::Transition(command) => {
                let current = require_revision(current, command.expected_revision())?;
                command.ensure_transition_from(current.state)?;
                (
                    current.issue_id.clone(),
                    current.revision.advance()?,
                    current.content.clone(),
                    command.state(),
                    current.comment_count,
                    IssueHistoryOperation::StateChanged {
                        from: current.state,
                        to: command.state(),
                        reason: command.reason().clone(),
                    },
                )
            }
        };
    let receipt = IssueMutationReceipt::new(
        issue_id.clone(),
        attachment.canonical_path.clone(),
        command.operation(),
        result_revision,
        result_cursor,
        resulting_state,
        resulting_content.priority(),
    );
    Ok(IssueMutationEvent {
        request_key,
        command,
        actor_workspace_id: actor.workspace_id().clone(),
        actor_incarnation: actor.incarnation_id().clone(),
        workspace_id: actor.workspace_id().clone(),
        workspace_incarnation: actor.incarnation_id().clone(),
        attachment,
        issue_id,
        result_cursor,
        result_revision,
        resulting_content,
        resulting_state,
        resulting_comment_count: comment_count,
        history,
        receipt,
    })
}

fn require_revision(
    current: Option<&StoredIssue>,
    observed: IssueRevision,
) -> Result<&StoredIssue, LifecycleError> {
    let current =
        current.ok_or_else(|| LifecycleError::Corrupt("missing issue pre-state".into()))?;
    if current.revision != observed {
        return Err(LifecycleError::StaleIssueRevision {
            expected: current.revision.get(),
            observed: observed.get(),
        });
    }
    Ok(current)
}
