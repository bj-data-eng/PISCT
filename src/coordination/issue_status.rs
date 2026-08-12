use super::{
    concise_output::{ConciseOutputError, MAX_CONCISE_RESPONSE_BYTES, ResponseByteBudget},
    issue_storage::{
        self, StoredIssue, StoredIssueSearchCandidate, StoredIssueSearchSource,
        StoredIssueSearchSourceKind, StoredIssueSummary,
    },
    issues::{
        IssueReadPage, IssueReadPageResult, IssueSearchPosition, IssueSummary, IssueTotalCount,
        NormalizedFinalIssueRead, NormalizedIssueRead, NormalizedIssueReadQuery,
        NormalizedIssueSearch,
    },
    lifecycle::{LifecycleError, WorkspaceRuntime},
    read_output::{IssueSearchOutputRow, render_issue_search, render_issue_search_recovery},
    role::issue_contract::{
        IssueMutationGuardView, IssueReadNextView, IssueReadRequest as FinalIssueReadRequest,
        IssueReadResult as FinalIssueReadResult, IssueSearchSortInput, IssueView,
    },
    store::CoordinationStore,
    transaction_boundary::begin_deferred_read,
};

#[derive(Debug)]
pub(super) enum IssueReadError {
    Lifecycle(LifecycleError),
    NotFound,
    Stale { recovery: FinalIssueReadRequest },
}

impl std::fmt::Display for IssueReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lifecycle(error) => error.fmt(formatter),
            Self::NotFound => {
                formatter.write_str("issue does not exist in the authorized workspace")
            }
            Self::Stale { .. } => formatter.write_str("issue activity continuation is stale"),
        }
    }
}

impl std::error::Error for IssueReadError {}

impl From<LifecycleError> for IssueReadError {
    fn from(error: LifecycleError) -> Self {
        match error {
            LifecycleError::UnknownIssue(_) => Self::NotFound,
            LifecycleError::Issue(error) => {
                Self::Lifecycle(LifecycleError::Corrupt(error.to_string()))
            }
            LifecycleError::Serialize(error) => {
                Self::Lifecycle(LifecycleError::Corrupt(error.to_string()))
            }
            error => Self::Lifecycle(error),
        }
    }
}

impl From<super::issues::IssueModelError> for IssueReadError {
    fn from(error: super::issues::IssueModelError) -> Self {
        Self::Lifecycle(LifecycleError::Issue(error))
    }
}

impl From<serde_json::Error> for IssueReadError {
    fn from(error: serde_json::Error) -> Self {
        Self::Lifecycle(LifecycleError::Serialize(error))
    }
}

#[derive(Debug)]
pub(super) enum IssueSearchError {
    Lifecycle(LifecycleError),
    Output(ConciseOutputError),
    NoMatches,
    Stale { fresh_recovery: String },
}

impl IssueSearchError {
    pub(super) fn fresh_recovery(&self) -> Option<&str> {
        match self {
            Self::Stale { fresh_recovery, .. } => Some(fresh_recovery),
            Self::Lifecycle(_) | Self::Output(_) | Self::NoMatches => None,
        }
    }
}

impl std::fmt::Display for IssueSearchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lifecycle(error) => error.fmt(formatter),
            Self::Output(error) => error.fmt(formatter),
            Self::NoMatches => formatter.write_str("no issues matched the authorized search"),
            Self::Stale { .. } => formatter.write_str("issue search continuation is stale"),
        }
    }
}

impl std::error::Error for IssueSearchError {}

impl From<LifecycleError> for IssueSearchError {
    fn from(error: LifecycleError) -> Self {
        Self::Lifecycle(error)
    }
}

impl From<ConciseOutputError> for IssueSearchError {
    fn from(error: ConciseOutputError) -> Self {
        Self::Output(error)
    }
}

impl From<super::issues::IssueModelError> for IssueSearchError {
    fn from(error: super::issues::IssueModelError) -> Self {
        Self::Lifecycle(LifecycleError::Issue(error))
    }
}

impl CoordinationStore {
    pub(super) async fn search_issues(
        &self,
        actor: &WorkspaceRuntime,
        search: NormalizedIssueSearch,
    ) -> Result<String, IssueSearchError> {
        let mut connection = self.database.connect().map_err(LifecycleError::from)?;
        let transaction = begin_deferred_read(&mut connection)
            .await
            .map_err(LifecycleError::Backend)?;
        let result = search_in_transaction(&transaction, actor, &search).await;
        match result {
            Ok(page) => {
                transaction
                    .commit()
                    .await
                    .map_err(LifecycleError::Backend)?;
                Ok(page)
            }
            Err(error) => {
                transaction
                    .rollback()
                    .await
                    .map_err(LifecycleError::Backend)?;
                Err(error)
            }
        }
    }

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

    pub(super) async fn read_complete_issue(
        &self,
        actor: &WorkspaceRuntime,
        read: NormalizedFinalIssueRead,
    ) -> Result<FinalIssueReadResult, IssueReadError> {
        let mut connection = self.database.connect().map_err(LifecycleError::from)?;
        let transaction = begin_deferred_read(&mut connection)
            .await
            .map_err(LifecycleError::Backend)?;
        let result = read_complete_in_transaction(&transaction, actor, &read).await;
        match result {
            Ok(page) => {
                transaction
                    .commit()
                    .await
                    .map_err(LifecycleError::Backend)?;
                Ok(page)
            }
            Err(error) => {
                transaction
                    .rollback()
                    .await
                    .map_err(LifecycleError::Backend)?;
                Err(error)
            }
        }
    }
}

async fn read_complete_in_transaction(
    connection: &turso::Connection,
    actor: &WorkspaceRuntime,
    read: &NormalizedFinalIssueRead,
) -> Result<FinalIssueReadResult, IssueReadError> {
    issue_storage::require_live_workspace(
        connection,
        actor.workspace_id(),
        actor.incarnation_id(),
        actor.provenance_key(),
        actor.canonical_repository(),
    )
    .await?;
    let cursor = issue_storage::read_cursor(connection, actor.workspace_id()).await?;
    if let Some(observed) = read.issue_cursor()
        && observed != cursor
    {
        return Err(IssueReadError::Stale {
            recovery: read.fresh_request(),
        });
    }
    let issue = issue_storage::read_final_issue(connection, actor.workspace_id(), read.issue_id())
        .await
        .map_err(IssueReadError::from)?;
    let activity_page = issue_storage::read_final_issue_activity(
        connection,
        &issue,
        read.activity_after(),
        usize::from(read.limit()),
    )
    .await
    .map_err(IssueReadError::from)?;
    let issue_view = IssueView::from(&issue.current);
    let guard = IssueMutationGuardView {
        expected_issue_cursor: cursor.get(),
        expected_revision: issue.current.revision().get(),
    };
    let mut result = FinalIssueReadResult {
        issue: issue_view,
        mutation_guard: guard,
        activity: Vec::new(),
        next: None,
    };
    if serde_json::to_vec(&result)?.len() > MAX_CONCISE_RESPONSE_BYTES {
        return Err(LifecycleError::IssueResponseTooLarge {
            maximum: MAX_CONCISE_RESPONSE_BYTES,
            observed: serde_json::to_vec(&result)?.len(),
        }
        .into());
    }
    for (offset, activity) in activity_page.entries.iter().enumerate() {
        result.activity.push(activity.clone().into());
        let has_more = offset + 1 < activity_page.entries.len() || activity_page.has_more;
        result.next = has_more.then(|| IssueReadNextView {
            issue_id: read.issue_id().as_str().to_owned(),
            activity_after: activity.revision().get(),
            limit: read.limit(),
            issue_cursor: cursor.get(),
        });
        let observed = serde_json::to_vec(&result)?.len();
        if observed > MAX_CONCISE_RESPONSE_BYTES {
            result.activity.pop();
            let Some(last) = result.activity.last() else {
                return Err(LifecycleError::IssueResponseTooLarge {
                    maximum: MAX_CONCISE_RESPONSE_BYTES,
                    observed,
                }
                .into());
            };
            result.next = Some(IssueReadNextView {
                issue_id: read.issue_id().as_str().to_owned(),
                activity_after: last.revision,
                limit: read.limit(),
                issue_cursor: cursor.get(),
            });
            break;
        }
    }
    Ok(result)
}

async fn search_in_transaction(
    connection: &turso::Connection,
    actor: &WorkspaceRuntime,
    search: &NormalizedIssueSearch,
) -> Result<String, IssueSearchError> {
    issue_storage::require_live_workspace(
        connection,
        actor.workspace_id(),
        actor.incarnation_id(),
        actor.provenance_key(),
        actor.canonical_repository(),
    )
    .await?;
    issue_storage::resolve_attachment(connection, actor.workspace_id(), search.scope()).await?;
    let cursor = issue_storage::read_cursor(connection, actor.workspace_id()).await?;
    if let Some(observed) = search.issue_cursor()
        && observed != cursor
    {
        return Err(IssueSearchError::Stale {
            fresh_recovery: render_issue_search_recovery(search)?,
        });
    }

    let candidates =
        issue_storage::read_issue_search_candidates(connection, actor.workspace_id()).await?;
    let mut ranked = candidates
        .into_iter()
        .filter_map(|candidate| rank_candidate(search, candidate))
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| compare_ranked(search.sort(), left, right));
    if ranked.is_empty() {
        return Err(IssueSearchError::NoMatches);
    }
    let rows = ranked
        .into_iter()
        .map(|ranked| ranked.output(search.sort()))
        .collect::<Vec<_>>();
    let remaining = if let Some(after) = search.after() {
        let position = rows
            .iter()
            .position(|row| &row.position == after)
            .ok_or(super::issues::IssueModelError::InvalidContinuation { field: "after" })?;
        &rows[position + 1..]
    } else {
        rows.as_slice()
    };
    render_issue_search(search, cursor, remaining, ResponseByteBudget::maximum())
        .map_err(Into::into)
}

#[derive(Debug)]
struct RankedIssue {
    candidate: StoredIssueSearchCandidate,
    match_rank: u8,
    excerpt: String,
}

impl RankedIssue {
    fn output(self, sort: IssueSearchSortInput) -> IssueSearchOutputRow {
        let current = self.candidate.current;
        let issue_id = current.issue_id().clone();
        let position = match sort {
            IssueSearchSortInput::Relevance => IssueSearchPosition::relevance(
                self.match_rank,
                self.candidate.updated_sequence,
                issue_id.clone(),
            ),
            IssueSearchSortInput::UpdatedDesc => {
                IssueSearchPosition::updated_desc(self.candidate.updated_sequence, issue_id.clone())
            }
            IssueSearchSortInput::CreatedAsc => {
                IssueSearchPosition::created_asc(self.candidate.created_sequence, issue_id.clone())
            }
            IssueSearchSortInput::PriorityDesc => IssueSearchPosition::priority_desc(
                current.content().priority(),
                self.candidate.updated_sequence,
                issue_id.clone(),
            ),
        };
        IssueSearchOutputRow {
            title: current.content().title().as_str().to_owned(),
            excerpt: self.excerpt,
            state: current.state(),
            priority: current.content().priority(),
            labels: current
                .content()
                .labels()
                .as_strings()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            path: current.path().clone(),
            revision: current.revision(),
            comment_count: current.comment_count(),
            issue_id,
            position,
        }
    }
}

fn rank_candidate(
    search: &NormalizedIssueSearch,
    candidate: StoredIssueSearchCandidate,
) -> Option<RankedIssue> {
    let current = &candidate.current;
    let in_scope = current.path() == search.scope()
        || (search.include_descendants() && current.path().is_descendant_of(search.scope()));
    if !in_scope
        || search
            .states()
            .is_some_and(|states| !states.contains(&current.state()))
        || search
            .priorities()
            .is_some_and(|priorities| !priorities.contains(&current.content().priority()))
        || search.labels_all().is_some_and(|required| {
            required.iter().any(|label| {
                !current
                    .content()
                    .labels()
                    .as_strings()
                    .contains(&label.as_str())
            })
        })
        || search.labels_any().is_some_and(|required| {
            !required.iter().any(|label| {
                current
                    .content()
                    .labels()
                    .as_strings()
                    .contains(&label.as_str())
            })
        })
        || search.attributes().is_some_and(|predicates| {
            predicates
                .iter()
                .any(|predicate| !predicate.matches(current.content().attributes()))
        })
    {
        return None;
    }

    let (match_rank, excerpt) = if let Some(query) = search.query() {
        let matched = candidate
            .sources
            .iter()
            .filter_map(|source| {
                let offset = ascii_case_insensitive_find(&source.value, query)?;
                let exact_title = source.kind == StoredIssueSearchSourceKind::Title
                    && source.value.eq_ignore_ascii_case(query);
                Some((
                    source.kind.relevance_rank(exact_title),
                    source.ordinal,
                    &source.key,
                    offset,
                    source,
                ))
            })
            .min_by(|left, right| {
                (left.0, left.1, left.2, left.3).cmp(&(right.0, right.1, right.2, right.3))
            })?;
        (matched.0, excerpt_for_source(matched.4, matched.3))
    } else {
        let body = candidate
            .sources
            .iter()
            .find(|source| source.kind == StoredIssueSearchSourceKind::Body)
            .expect("validated search projection contains one body source");
        (0, excerpt_for_source(body, 0))
    };
    Some(RankedIssue {
        candidate,
        match_rank,
        excerpt,
    })
}

fn compare_ranked(
    sort: IssueSearchSortInput,
    left: &RankedIssue,
    right: &RankedIssue,
) -> std::cmp::Ordering {
    let left_id = left.candidate.current.issue_id();
    let right_id = right.candidate.current.issue_id();
    match sort {
        IssueSearchSortInput::Relevance => left
            .match_rank
            .cmp(&right.match_rank)
            .then_with(|| {
                right
                    .candidate
                    .updated_sequence
                    .cmp(&left.candidate.updated_sequence)
            })
            .then_with(|| left_id.cmp(right_id)),
        IssueSearchSortInput::UpdatedDesc => right
            .candidate
            .updated_sequence
            .cmp(&left.candidate.updated_sequence)
            .then_with(|| left_id.cmp(right_id)),
        IssueSearchSortInput::CreatedAsc => left
            .candidate
            .created_sequence
            .cmp(&right.candidate.created_sequence)
            .then_with(|| left_id.cmp(right_id)),
        IssueSearchSortInput::PriorityDesc => right
            .candidate
            .current
            .content()
            .priority()
            .cmp(&left.candidate.current.content().priority())
            .then_with(|| {
                right
                    .candidate
                    .updated_sequence
                    .cmp(&left.candidate.updated_sequence)
            })
            .then_with(|| left_id.cmp(right_id)),
    }
}

fn ascii_case_insensitive_find(value: &str, literal: &str) -> Option<usize> {
    let mut haystack = value.to_owned();
    let mut needle = literal.to_owned();
    haystack.make_ascii_lowercase();
    needle.make_ascii_lowercase();
    haystack.find(&needle)
}

fn excerpt_for_source(source: &StoredIssueSearchSource, match_offset: usize) -> String {
    let focus = collapse_whitespace(&source.value[..match_offset]).len();
    clip_excerpt(&collapse_whitespace(&source.value), focus)
}

fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip_excerpt(value: &str, focus: usize) -> String {
    const MAXIMUM: usize = 512;
    const CONTEXT_BEFORE: usize = 192;
    if value.len() <= MAXIMUM {
        return value.to_owned();
    }
    let mut start = focus.saturating_sub(CONTEXT_BEFORE).min(value.len());
    while !value.is_char_boundary(start) {
        start -= 1;
    }
    let leading = usize::from(start > 0) * 3;
    let mut end = (start + MAXIMUM - leading).min(value.len());
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    let trailing = end < value.len();
    if trailing {
        while end.saturating_sub(start) + leading + 3 > MAXIMUM {
            end -= 1;
            while !value.is_char_boundary(end) {
                end -= 1;
            }
        }
    }
    let mut excerpt = String::with_capacity(MAXIMUM);
    if start > 0 {
        excerpt.push_str("...");
    }
    excerpt.push_str(&value[start..end]);
    if trailing {
        excerpt.push_str("...");
    }
    excerpt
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
