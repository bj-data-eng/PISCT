use std::collections::BTreeSet;

use turso::Connection;

use super::super::LifecycleError;
use crate::coordination::{
    domain::{EventId, WorkspaceId},
    issue_mutation::{IssueCreateBatchEvent, IssueUpdateBatchEvent},
    issue_storage,
    issues::{
        IssueCommentCount, IssuePersistedAction, IssueRequestKey, IssueRevision, IssueSequence,
        IssueState, NormalizedIssueCreate, NormalizedIssueUpdate,
    },
    role::issue_contract::{
        IssueCreateRequest, IssueCreateResult, IssueMutationItemView, IssueUpdateRequest,
        IssueUpdateResult,
    },
};

pub(in crate::coordination::lifecycle) async fn apply_issue_create_batch(
    connection: &Connection,
    envelope_workspace_id: &WorkspaceId,
    batch: &IssueCreateBatchEvent,
    role_event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    IssueSequence::new(event_sequence)?;
    IssueSequence::new(workspace_sequence)?;
    if batch.role_event_id != *role_event_id
        || batch.workspace_id != *envelope_workspace_id
        || batch.actor_workspace_id != batch.workspace_id
        || batch.actor_incarnation != batch.workspace_incarnation
        || batch.rows.is_empty()
        || batch.rows.len() > 512
    {
        return corrupt("issue create batch envelope is inconsistent");
    }
    issue_storage::require_workspace_incarnation(
        connection,
        &batch.workspace_id,
        &batch.workspace_incarnation,
    )
    .await?;
    if issue_storage::read_create_receipt(
        connection,
        &batch.actor_workspace_id,
        &batch.actor_incarnation,
        &batch.request_key,
    )
    .await?
    .is_some()
    {
        return corrupt("issue create batch receipt already exists");
    }
    let cursor = issue_storage::read_cursor(connection, &batch.workspace_id).await?;
    if cursor != batch.expected_cursor || cursor.advance()? != batch.result_cursor {
        return corrupt("issue create batch cursor continuity is invalid");
    }
    let request = NormalizedIssueCreate::try_from(serde_json::from_str::<IssueCreateRequest>(
        &batch.request_json,
    )?)?;
    let result = serde_json::from_str::<IssueCreateResult>(&batch.result_json)?;
    if request.canonical_json() != batch.request_json
        || request.expected_cursor() != batch.expected_cursor
        || request.rows().len() != batch.rows.len()
        || IssueRequestKey::for_create_request(&batch.request_json) != batch.request_key
        || result.issue_cursor != batch.result_cursor.get()
        || result.items.len() != batch.rows.len()
        || serde_json::to_string(&result)? != batch.result_json
    {
        return corrupt("issue create batch request or receipt is inconsistent");
    }

    let mut identities = BTreeSet::new();
    for (index, ((normalized, row), item)) in request
        .rows()
        .iter()
        .zip(&batch.rows)
        .zip(&result.items)
        .enumerate()
    {
        let current = row.mutation.current();
        let events = row.mutation.events();
        let resolved =
            issue_storage::resolve_attachment(connection, &batch.workspace_id, normalized.path())
                .await?;
        let expected_summary = IssueMutationItemView::from(current);
        let semantic_ok = usize::from(row.batch_ordinal) == index
            && item.input_index == index as u64
            && item.summary == expected_summary
            && row.attachment == resolved
            && current.path() == normalized.path()
            && current.content() == normalized.content()
            && current.state() == IssueState::Open
            && current.revision() == IssueRevision::new(1)?
            && current.comment_count() == IssueCommentCount::new(0)?
            && events.len() == 1
            && events[0].issue_id() == current.issue_id()
            && events[0].path() == current.path()
            && events[0].revision() == current.revision()
            && matches!(
                events[0].action(),
                IssuePersistedAction::Created { content, state }
                    if content == current.content() && *state == IssueState::Open
            )
            && identities.insert(row.event_id.to_string())
            && identities.insert(row.activity_id.to_string())
            && identities.insert(current.issue_id().as_str().to_owned())
            && !issue_storage::issue_exists(connection, &batch.workspace_id, current.issue_id())
                .await?;
        if !semantic_ok {
            return corrupt("issue create row is inconsistent with its normalized request");
        }
    }
    if !identities.insert(batch.role_event_id.to_string())
        || !identities.insert(batch.receipt_id.to_string())
    {
        return corrupt("issue create batch identities are not distinct");
    }
    issue_storage::persist_create_batch(connection, batch, event_sequence, workspace_sequence).await
}

pub(in crate::coordination::lifecycle) async fn apply_issue_update_batch(
    connection: &Connection,
    envelope_workspace_id: &WorkspaceId,
    batch: &IssueUpdateBatchEvent,
    role_event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    IssueSequence::new(event_sequence)?;
    IssueSequence::new(workspace_sequence)?;
    if batch.role_event_id != *role_event_id
        || batch.workspace_id != *envelope_workspace_id
        || batch.actor_workspace_id != batch.workspace_id
        || batch.actor_incarnation != batch.workspace_incarnation
        || batch.rows.is_empty()
        || batch.rows.len() > 128
    {
        return corrupt("issue update batch envelope is inconsistent");
    }
    issue_storage::require_workspace_incarnation(
        connection,
        &batch.workspace_id,
        &batch.workspace_incarnation,
    )
    .await?;
    if issue_storage::read_update_receipt(
        connection,
        &batch.actor_workspace_id,
        &batch.actor_incarnation,
        &batch.request_key,
    )
    .await?
    .is_some()
    {
        return corrupt("issue update batch receipt already exists");
    }
    let cursor = issue_storage::read_cursor(connection, &batch.workspace_id).await?;
    if cursor != batch.expected_cursor || cursor.advance()? != batch.result_cursor {
        return corrupt("issue update batch cursor continuity is invalid");
    }
    let request = NormalizedIssueUpdate::try_from(serde_json::from_str::<IssueUpdateRequest>(
        &batch.request_json,
    )?)?;
    let result = serde_json::from_str::<IssueUpdateResult>(&batch.result_json)?;
    if request.canonical_json() != batch.request_json
        || request.expected_cursor() != batch.expected_cursor
        || request.rows().len() != batch.rows.len()
        || IssueRequestKey::for_update_request(&batch.request_json) != batch.request_key
        || result.issue_cursor != batch.result_cursor.get()
        || result.items.len() != batch.rows.len()
        || serde_json::to_string(&result)? != batch.result_json
    {
        return corrupt("issue update batch request or receipt is inconsistent");
    }

    let mut identities = BTreeSet::new();
    for (index, ((normalized, row), item)) in request
        .rows()
        .iter()
        .zip(&batch.rows)
        .zip(&result.items)
        .enumerate()
    {
        let stored =
            issue_storage::read_final_issue(connection, &batch.workspace_id, normalized.issue_id())
                .await?;
        let expected = normalized.apply_to(stored.current)?;
        let semantic_ok = usize::from(row.batch_ordinal) == index
            && row.attachment == stored.attachment
            && row.mutation == expected
            && row.action_identities.len() == row.mutation.events().len()
            && item == &IssueMutationItemView::from(row.mutation.current())
            && row.action_identities.iter().all(|identity| {
                identities.insert(identity.event_id.to_string())
                    && identities.insert(identity.activity_id.to_string())
            });
        if !semantic_ok {
            return corrupt("issue update row is inconsistent with its normalized request");
        }
    }
    if !identities.insert(batch.role_event_id.to_string())
        || !identities.insert(batch.receipt_id.to_string())
    {
        return corrupt("issue update batch identities are not distinct");
    }
    issue_storage::persist_update_batch(connection, batch, event_sequence, workspace_sequence).await
}

fn corrupt<T>(reason: &str) -> Result<T, LifecycleError> {
    Err(LifecycleError::Corrupt(reason.into()))
}
