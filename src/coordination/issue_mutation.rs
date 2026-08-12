use serde::{Deserialize, Serialize};

use super::{
    domain::{
        EntityId, EventId, GitObjectId, RepositoryRelativePath, WorkspaceId, WorkspaceIncarnationId,
    },
    issue_storage::{self, StoredIssue},
    issues::{
        IssueCommentCount, IssueContent, IssueCurrent, IssueCursor, IssueHistoryOperation, IssueId,
        IssueMutationCommand, IssueMutationReceipt, IssueOperation, IssueProvisionalMutation,
        IssueReference, IssueRequestKey, IssueRevision, IssueState, NormalizedIssueCreate,
        NormalizedIssueMutation, NormalizedIssueUpdate,
    },
    lifecycle::{LifecycleError, WorkspaceRuntime},
    path::{EntityKind, HierarchyPath},
    role::issue_contract::{
        IssueCreateItemView, IssueCreateOperationInput, IssueCreateResult, IssueMutationItemView,
        IssueUpdateOperationInput, IssueUpdateResult,
    },
    store::CoordinationStore,
    transaction_boundary::{MutationClassification, MutationProcedure},
};

const ISSUE_PAYLOAD_LIMIT: usize = 1_048_576;
const PREFLIGHT_ISSUE_ID: &str = "00000000-0000-7000-8000-000000000000";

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
        issue_storage::projection_bytes(&connection).await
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueCreateRowEvent {
    pub(super) event_id: EventId,
    pub(super) activity_id: EventId,
    pub(super) batch_ordinal: u16,
    pub(super) attachment: IssueAttachment,
    pub(super) mutation: IssueProvisionalMutation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueCreateBatchEvent {
    pub(super) role_event_id: EventId,
    pub(super) receipt_id: EventId,
    pub(super) request_key: IssueRequestKey,
    pub(super) request_json: String,
    pub(super) result_json: String,
    pub(super) actor_workspace_id: WorkspaceId,
    pub(super) actor_incarnation: WorkspaceIncarnationId,
    pub(super) workspace_id: WorkspaceId,
    pub(super) workspace_incarnation: WorkspaceIncarnationId,
    pub(super) expected_cursor: IssueCursor,
    pub(super) result_cursor: IssueCursor,
    pub(super) rows: Vec<IssueCreateRowEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueUpdateActionIdentity {
    pub(super) event_id: EventId,
    pub(super) activity_id: EventId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueUpdateRowEvent {
    pub(super) batch_ordinal: u16,
    pub(super) attachment: IssueAttachment,
    pub(super) mutation: IssueProvisionalMutation,
    pub(super) action_identities: Vec<IssueUpdateActionIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueUpdateBatchEvent {
    pub(super) role_event_id: EventId,
    pub(super) receipt_id: EventId,
    pub(super) request_key: IssueRequestKey,
    pub(super) request_json: String,
    pub(super) result_json: String,
    pub(super) actor_workspace_id: WorkspaceId,
    pub(super) actor_incarnation: WorkspaceIncarnationId,
    pub(super) workspace_id: WorkspaceId,
    pub(super) workspace_incarnation: WorkspaceIncarnationId,
    pub(super) expected_cursor: IssueCursor,
    pub(super) result_cursor: IssueCursor,
    pub(super) rows: Vec<IssueUpdateRowEvent>,
}

impl IssueCreateBatchEvent {
    pub(super) fn subject_path(&self) -> &HierarchyPath {
        self.rows
            .first()
            .expect("normalized issue create batches are nonempty")
            .mutation
            .current()
            .path()
    }
}

impl IssueUpdateBatchEvent {
    pub(super) fn subject_path(&self) -> &HierarchyPath {
        self.rows
            .first()
            .expect("normalized issue update batches are nonempty")
            .mutation
            .current()
            .path()
    }
}

impl IssueMutationEvent {
    pub(super) const fn operation(&self) -> IssueOperation {
        self.command.operation()
    }
}

impl CoordinationStore {
    pub(super) async fn create_issues(
        &self,
        actor: &WorkspaceRuntime,
        create: NormalizedIssueCreate,
    ) -> Result<IssueCreateResult, LifecycleError> {
        let request_json = create.canonical_json();
        if request_json.len() > ISSUE_PAYLOAD_LIMIT {
            return Err(LifecycleError::IssueRequestTooLarge {
                maximum: ISSUE_PAYLOAD_LIMIT,
                observed: request_json.len(),
            });
        }
        let request_key = IssueRequestKey::for_create_request(&request_json);
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::MutateIssue,
            MutationClassification::LifecycleIssueMutation,
        )
        .await?;

        if let Some(result) = issue_storage::read_create_receipt(
            &transaction,
            actor.workspace_id(),
            actor.incarnation_id(),
            &request_key,
        )
        .await?
        {
            transaction.commit().await?;
            return Ok(result);
        }

        issue_storage::require_live_workspace(
            &transaction,
            actor.workspace_id(),
            actor.incarnation_id(),
            actor.provenance_key(),
            actor.canonical_repository(),
        )
        .await?;
        let cursor = issue_storage::read_cursor(&transaction, actor.workspace_id()).await?;
        if create.expected_cursor() != cursor {
            return Err(LifecycleError::StaleIssueCursor {
                expected: cursor.get(),
                observed: create.expected_cursor().get(),
            });
        }
        let result_cursor = cursor.advance()?;

        let mut attachments = Vec::with_capacity(create.rows().len());
        for row in create.rows() {
            attachments.push(
                issue_storage::resolve_attachment(&transaction, actor.workspace_id(), row.path())
                    .await?,
            );
            validate_references(
                &transaction,
                actor.workspace_id(),
                actor.canonical_repository(),
                row.content().references().iter(),
            )
            .await?;
        }

        let placeholder = IssueId::parse(PREFLIGHT_ISSUE_ID)?;
        let preflight = create
            .rows()
            .iter()
            .enumerate()
            .map(|(index, row)| Ok((index, row.provision(placeholder.clone())?)))
            .collect::<Result<Vec<_>, LifecycleError>>()?;
        let predicted_result = create_result(result_cursor, &preflight);
        let predicted_json = serde_json::to_string(&predicted_result)?;
        if predicted_json.len() > ISSUE_PAYLOAD_LIMIT {
            return Err(LifecycleError::IssueResponseTooLarge {
                maximum: ISSUE_PAYLOAD_LIMIT,
                observed: predicted_json.len(),
            });
        }

        let role_event_id = EventId::generate();
        let receipt_id = EventId::generate();
        let mut rows = Vec::with_capacity(create.rows().len());
        for (index, (row, attachment)) in create.rows().iter().zip(attachments).enumerate() {
            rows.push(IssueCreateRowEvent {
                event_id: EventId::generate(),
                activity_id: EventId::generate(),
                batch_ordinal: u16::try_from(index).expect("create row maximum fits u16"),
                attachment,
                mutation: row.provision(IssueId::generate())?,
            });
        }
        let actual = rows
            .iter()
            .enumerate()
            .map(|(index, row)| (index, row.mutation.clone()))
            .collect::<Vec<_>>();
        let result = create_result(result_cursor, &actual);
        let result_json = serde_json::to_string(&result)?;
        if result_json.len() != predicted_json.len() {
            return Err(LifecycleError::Corrupt(
                "issue create response preflight length changed after identity allocation".into(),
            ));
        }
        let event = IssueCreateBatchEvent {
            role_event_id,
            receipt_id,
            request_key,
            request_json,
            result_json,
            actor_workspace_id: actor.workspace_id().clone(),
            actor_incarnation: actor.incarnation_id().clone(),
            workspace_id: actor.workspace_id().clone(),
            workspace_incarnation: actor.incarnation_id().clone(),
            expected_cursor: cursor,
            result_cursor,
            rows,
        };
        super::lifecycle::append_issue_create_batch_event_in_transaction(&transaction, &event)
            .await?;
        transaction.commit().await?;
        Ok(result)
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the atomic update service precedes its public MCP route in the later issue routing task"
        )
    )]
    pub(super) async fn update_issues(
        &self,
        actor: &WorkspaceRuntime,
        update: NormalizedIssueUpdate,
    ) -> Result<IssueUpdateResult, LifecycleError> {
        let request_json = update.canonical_json();
        if request_json.len() > ISSUE_PAYLOAD_LIMIT {
            return Err(LifecycleError::IssueRequestTooLarge {
                maximum: ISSUE_PAYLOAD_LIMIT,
                observed: request_json.len(),
            });
        }
        let request_key = IssueRequestKey::for_update_request(&request_json);
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::MutateIssue,
            MutationClassification::LifecycleIssueMutation,
        )
        .await?;

        if let Some(result) = issue_storage::read_update_receipt(
            &transaction,
            actor.workspace_id(),
            actor.incarnation_id(),
            &request_key,
        )
        .await?
        {
            transaction.commit().await?;
            return Ok(result);
        }

        issue_storage::require_live_workspace(
            &transaction,
            actor.workspace_id(),
            actor.incarnation_id(),
            actor.provenance_key(),
            actor.canonical_repository(),
        )
        .await?;
        let cursor = issue_storage::read_cursor(&transaction, actor.workspace_id()).await?;
        if update.expected_cursor() != cursor {
            return Err(LifecycleError::StaleIssueCursor {
                expected: cursor.get(),
                observed: update.expected_cursor().get(),
            });
        }
        let result_cursor = cursor.advance()?;

        let mut provisional_rows = Vec::with_capacity(update.rows().len());
        for (batch_ordinal, row) in update.rows().iter().enumerate() {
            let stored =
                issue_storage::read_final_issue(&transaction, actor.workspace_id(), row.issue_id())
                    .await?;
            if stored.current.revision() != row.expected_revision() {
                return Err(LifecycleError::StaleIssueRevision {
                    issue_cursor: cursor.get(),
                    expected: stored.current.revision().get(),
                    observed: row.expected_revision().get(),
                });
            }
            let mut current: IssueCurrent = stored.current;
            let mut events = Vec::with_capacity(row.actions().len());
            for action in row.actions() {
                if let Some(references) = action.replacement_references() {
                    validate_references(
                        &transaction,
                        actor.workspace_id(),
                        actor.canonical_repository(),
                        references.iter(),
                    )
                    .await?;
                }
                events.push(current.apply_action(action)?);
            }
            provisional_rows.push((
                u16::try_from(batch_ordinal).expect("update row maximum fits u16"),
                stored.attachment,
                IssueProvisionalMutation::from_parts(current, events),
            ));
        }

        let role_event_id = EventId::generate();
        let receipt_id = EventId::generate();
        let rows = provisional_rows
            .into_iter()
            .map(
                |(batch_ordinal, attachment, mutation)| IssueUpdateRowEvent {
                    batch_ordinal,
                    action_identities: mutation
                        .events()
                        .iter()
                        .map(|_| IssueUpdateActionIdentity {
                            event_id: EventId::generate(),
                            activity_id: EventId::generate(),
                        })
                        .collect(),
                    attachment,
                    mutation,
                },
            )
            .collect::<Vec<_>>();
        let result = update_result(result_cursor, rows.iter().map(|row| row.mutation.current()));
        let result_json = serde_json::to_string(&result)?;
        if result_json.len() > ISSUE_PAYLOAD_LIMIT {
            return Err(LifecycleError::IssueResponseTooLarge {
                maximum: ISSUE_PAYLOAD_LIMIT,
                observed: result_json.len(),
            });
        }

        let event = IssueUpdateBatchEvent {
            role_event_id,
            receipt_id,
            request_key,
            request_json,
            result_json,
            actor_workspace_id: actor.workspace_id().clone(),
            actor_incarnation: actor.incarnation_id().clone(),
            workspace_id: actor.workspace_id().clone(),
            workspace_incarnation: actor.incarnation_id().clone(),
            expected_cursor: cursor,
            result_cursor,
            rows,
        };
        super::lifecycle::append_issue_update_batch_event_in_transaction(&transaction, &event)
            .await?;
        transaction.commit().await?;
        Ok(result)
    }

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

fn create_result(
    result_cursor: IssueCursor,
    rows: &[(usize, IssueProvisionalMutation)],
) -> IssueCreateResult {
    IssueCreateResult {
        operation: IssueCreateOperationInput::Created,
        issue_cursor: result_cursor.get(),
        items: rows
            .iter()
            .map(|(index, mutation)| IssueCreateItemView {
                input_index: *index as u64,
                summary: IssueMutationItemView::from(mutation.current()),
            })
            .collect(),
    }
}

fn update_result<'a>(
    result_cursor: IssueCursor,
    rows: impl Iterator<Item = &'a IssueCurrent>,
) -> IssueUpdateResult {
    IssueUpdateResult {
        operation: IssueUpdateOperationInput::Updated,
        issue_cursor: result_cursor.get(),
        items: rows.map(IssueMutationItemView::from).collect(),
    }
}

async fn validate_references<'a>(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    repository: &super::domain::CanonicalRepositoryRoot,
    references: impl Iterator<Item = &'a IssueReference>,
) -> Result<(), LifecycleError> {
    for reference in references {
        match reference {
            IssueReference::Issue { issue_id } => {
                let valid = issue_storage::read_issue(connection, issue_id)
                    .await?
                    .is_some_and(|issue| issue.workspace_id == *workspace_id);
                if !valid {
                    return Err(super::issues::IssueModelError::InvalidReference {
                        reason: "referenced issue does not exist in the actor workspace",
                    }
                    .into());
                }
            }
            IssueReference::Hierarchy { path } => {
                let path = HierarchyPath::parse(path)?;
                issue_storage::resolve_attachment(connection, workspace_id, &path).await?;
            }
            IssueReference::File { path, .. } => {
                let path = RepositoryRelativePath::normalize(path.clone())?;
                if !super::git_adapter::issue_file_exists(repository, &path)
                    .await
                    .map_err(|error| LifecycleError::IssueReferenceBackend(error.to_string()))?
                {
                    return Err(super::issues::IssueModelError::InvalidReference {
                        reason: "referenced file does not exist in the actor repository",
                    }
                    .into());
                }
            }
            IssueReference::Commit { object_id } => {
                let object_id = GitObjectId::parse(object_id.clone())?;
                if !super::git_adapter::issue_commit_exists(repository, &object_id)
                    .await
                    .map_err(|error| LifecycleError::IssueReferenceBackend(error.to_string()))?
                {
                    return Err(super::issues::IssueModelError::InvalidReference {
                        reason: "referenced commit does not exist in the actor repository",
                    }
                    .into());
                }
            }
            IssueReference::Url { .. } => {}
        }
    }
    Ok(())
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
                let current = require_revision(
                    current,
                    command.expected_revision(),
                    command.expected_cursor(),
                )?;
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
                let current = require_revision(
                    current,
                    command.expected_revision(),
                    command.expected_cursor(),
                )?;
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
                let current = require_revision(
                    current,
                    command.expected_revision(),
                    command.expected_cursor(),
                )?;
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
    issue_cursor: IssueCursor,
) -> Result<&StoredIssue, LifecycleError> {
    let current =
        current.ok_or_else(|| LifecycleError::Corrupt("missing issue pre-state".into()))?;
    if current.revision != observed {
        return Err(LifecycleError::StaleIssueRevision {
            issue_cursor: issue_cursor.get(),
            expected: current.revision.get(),
            observed: observed.get(),
        });
    }
    Ok(current)
}
