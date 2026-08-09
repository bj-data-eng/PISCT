use super::{
    issue_storage::{self, StoredIssue, StoredIssueSummary},
    issues::{
        IssueReadPage, IssueReadPageResult, IssueSummary, IssueTotalCount, NormalizedIssueRead,
        NormalizedIssueReadQuery,
    },
    lifecycle::{LifecycleError, WorkspaceRuntime},
    store::CoordinationStore,
    transaction_boundary::begin_deferred_read,
};

impl CoordinationStore {
    pub(super) async fn read_issue_page(
        &self,
        actor: &WorkspaceRuntime,
        read: NormalizedIssueRead,
    ) -> Result<IssueReadPageResult, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = begin_deferred_read(&mut connection).await?;
        let result = read_in_transaction(&transaction, actor, read).await;
        match result {
            Ok(page) => {
                transaction.commit().await?;
                Ok(page)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }
}

async fn read_in_transaction(
    connection: &turso::Connection,
    actor: &WorkspaceRuntime,
    read: NormalizedIssueRead,
) -> Result<IssueReadPageResult, LifecycleError> {
    issue_storage::require_live_workspace(
        connection,
        actor.workspace_id(),
        actor.incarnation_id(),
        actor.provenance_key(),
        actor.canonical_repository(),
    )
    .await?;
    let (path, query, _format) = read.into_parts();
    let attachment =
        issue_storage::resolve_attachment(connection, actor.workspace_id(), &path).await?;
    let cursor = issue_storage::read_cursor(connection, actor.workspace_id()).await?;
    let expected_cursor = match &query {
        NormalizedIssueReadQuery::List { issue_cursor, .. }
        | NormalizedIssueReadQuery::Detail { issue_cursor, .. } => *issue_cursor,
    };
    if let Some(expected) = expected_cursor
        && expected != cursor
    {
        return Err(LifecycleError::StaleIssueCursor {
            expected: cursor.get(),
            observed: expected.get(),
        });
    }

    let page = match query {
        NormalizedIssueReadQuery::List {
            include_descendants,
            states,
            priorities,
            after,
            limit,
            ..
        } => {
            let page = issue_storage::read_issue_list_page(
                connection,
                issue_storage::IssueListSelection {
                    workspace_id: actor.workspace_id(),
                    scope: &attachment.canonical_path,
                    include_descendants,
                    states: states.as_ref(),
                    priorities: priorities.as_ref(),
                    after: after.as_ref(),
                    limit: usize::from(limit.get()),
                },
            )
            .await?;
            IssueReadPage::List {
                items: page.items.into_iter().map(stored_issue_summary).collect(),
                total: IssueTotalCount::new(page.total)?,
                next_issue_id: page.next_issue_id,
            }
        }
        NormalizedIssueReadQuery::Detail {
            issue_id,
            history_after_revision,
            limit,
            ..
        } => {
            let issue = issue_storage::read_bound_issue(
                connection,
                actor.workspace_id(),
                &issue_id,
                &attachment,
            )
            .await?;
            let detail = issue.content.detail().clone();
            let history = issue_storage::read_issue_history_page(
                connection,
                &issue,
                history_after_revision,
                usize::from(limit.get()),
            )
            .await?;
            IssueReadPage::Detail {
                issue: issue_summary(issue),
                detail,
                history: history.entries,
                next_history_revision: history.next_revision,
            }
        }
    };
    Ok(IssueReadPageResult::new(path, cursor, page))
}

fn issue_summary(issue: StoredIssue) -> IssueSummary {
    IssueSummary::new(
        issue.issue_id,
        issue.attachment.canonical_path,
        issue.content.title().clone(),
        issue.content.priority(),
        issue.state,
        issue.revision,
        issue.created_sequence,
        issue.updated_sequence,
        issue.comment_count,
    )
}

fn stored_issue_summary(issue: StoredIssueSummary) -> IssueSummary {
    IssueSummary::new(
        issue.issue_id,
        issue.path,
        issue.title,
        issue.priority,
        issue.state,
        issue.revision,
        issue.created_sequence,
        issue.updated_sequence,
        issue.comment_count,
    )
}
