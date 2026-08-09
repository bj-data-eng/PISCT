use turso::Connection;

use super::super::LifecycleError;
use crate::coordination::{
    domain::{EventId, WorkspaceId},
    issue_mutation::IssueMutationEvent,
    issue_storage::{self, StoredIssue},
    issues::{
        IssueCommentCount, IssueHistoryOperation, IssueMutationCommand, IssueOperation,
        IssueRequestKey, IssueRevision, IssueSequence, IssueState,
    },
};

pub(in crate::coordination::lifecycle) async fn apply_issue_mutation(
    connection: &Connection,
    envelope_workspace_id: &WorkspaceId,
    event: &IssueMutationEvent,
    expected_operation: IssueOperation,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    IssueSequence::new(event_sequence)?;
    IssueSequence::new(workspace_sequence)?;
    validate_envelope(event, expected_operation)?;
    if event.workspace_id != *envelope_workspace_id {
        return corrupt("issue event workspace differs from its role-event envelope");
    }
    issue_storage::require_workspace_incarnation(
        connection,
        &event.workspace_id,
        &event.workspace_incarnation,
    )
    .await?;
    if event.actor_workspace_id != event.workspace_id
        || event.actor_incarnation != event.workspace_incarnation
    {
        return corrupt("issue actor and owning workspace differ");
    }
    let resolved =
        issue_storage::resolve_attachment(connection, &event.workspace_id, event.command.path())
            .await?;
    if resolved != event.attachment {
        return corrupt("issue event attachment does not match its entity projection");
    }
    if issue_storage::read_receipt(
        connection,
        &event.actor_workspace_id,
        &event.actor_incarnation,
        &event.request_key,
    )
    .await?
    .is_some()
    {
        return corrupt("issue event receipt already exists");
    }
    let cursor = issue_storage::read_cursor(connection, &event.workspace_id).await?;
    if event.command.expected_cursor() != cursor || cursor.advance()? != event.result_cursor {
        return corrupt("issue event cursor continuity is invalid");
    }

    match &event.command {
        IssueMutationCommand::Create(command) => {
            if issue_storage::read_issue(connection, &event.issue_id)
                .await?
                .is_some()
                || event.result_revision != IssueRevision::new(1)?
                || event.resulting_content != *command.content()
                || event.resulting_state != IssueState::Open
                || event.resulting_comment_count != IssueCommentCount::new(0)?
                || event.history
                    != (IssueHistoryOperation::Created {
                        content: command.content().clone(),
                    })
            {
                return corrupt("issue create projection definition is invalid");
            }
        }
        IssueMutationCommand::Edit(command) => {
            let current = issue_storage::read_bound_issue(
                connection,
                &event.workspace_id,
                command.issue_id(),
                &event.attachment,
            )
            .await?;
            require_revision(&current, command.expected_revision())?;
            command.ensure_not_noop(&current.content)?;
            if event.issue_id != current.issue_id
                || event.result_revision != current.revision.advance()?
                || event.resulting_content != *command.content()
                || event.resulting_state != current.state
                || event.resulting_comment_count != current.comment_count
                || event.history
                    != (IssueHistoryOperation::Edited {
                        content: command.content().clone(),
                    })
            {
                return corrupt("issue edit projection definition is invalid");
            }
        }
        IssueMutationCommand::Comment(command) => {
            let current = issue_storage::read_bound_issue(
                connection,
                &event.workspace_id,
                command.issue_id(),
                &event.attachment,
            )
            .await?;
            require_revision(&current, command.expected_revision())?;
            if event.issue_id != current.issue_id
                || event.result_revision != current.revision.advance()?
                || event.resulting_content != current.content
                || event.resulting_state != current.state
                || event.resulting_comment_count != current.comment_count.advance()?
                || event.history
                    != (IssueHistoryOperation::Commented {
                        body: command.body().clone(),
                    })
            {
                return corrupt("issue comment projection definition is invalid");
            }
        }
        IssueMutationCommand::Transition(command) => {
            let current = issue_storage::read_bound_issue(
                connection,
                &event.workspace_id,
                command.issue_id(),
                &event.attachment,
            )
            .await?;
            require_revision(&current, command.expected_revision())?;
            command.ensure_transition_from(current.state)?;
            if event.issue_id != current.issue_id
                || event.result_revision != current.revision.advance()?
                || event.resulting_content != current.content
                || event.resulting_state != command.state()
                || event.resulting_comment_count != current.comment_count
                || event.history
                    != (IssueHistoryOperation::StateChanged {
                        from: current.state,
                        to: command.state(),
                        reason: command.reason().clone(),
                    })
            {
                return corrupt("issue transition projection definition is invalid");
            }
        }
    }
    issue_storage::persist_event(
        connection,
        event,
        event_id,
        event_sequence,
        workspace_sequence,
    )
    .await
}

fn validate_envelope(
    event: &IssueMutationEvent,
    expected_operation: IssueOperation,
) -> Result<(), LifecycleError> {
    if event.operation() != expected_operation
        || event.request_key != IssueRequestKey::for_command(&event.command)
        || event.command.path() != &event.attachment.canonical_path
        || event.command.path().kind() != event.attachment.entity_kind
        || event.receipt.issue_id() != &event.issue_id
        || event.receipt.path() != &event.attachment.canonical_path
        || event.receipt.operation() != event.operation()
        || event.receipt.revision() != event.result_revision
        || event.receipt.issue_cursor() != event.result_cursor
        || event.receipt.state() != event.resulting_state
        || event.receipt.priority() != event.resulting_content.priority()
    {
        return corrupt("issue event envelope or receipt is inconsistent");
    }
    Ok(())
}

fn require_revision(current: &StoredIssue, expected: IssueRevision) -> Result<(), LifecycleError> {
    if current.revision != expected {
        return corrupt("issue event revision continuity is invalid");
    }
    Ok(())
}

fn corrupt<T>(reason: &str) -> Result<T, LifecycleError> {
    Err(LifecycleError::Corrupt(reason.into()))
}
