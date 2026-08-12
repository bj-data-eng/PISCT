use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock},
};
use serde::Serialize;

use super::concise_output::{
    AsciiJsonString, ConciseOutputBuilder, ConciseOutputError, ContinuationLine,
    MAX_CONCISE_RESPONSE_BYTES, ResponseByteBudget,
};
use super::issues::{
    IssueCommentCount, IssueCursor, IssueId, IssuePriority, IssueRevision, IssueSearchPosition,
    IssueState, NormalizedIssueSearch,
};
use super::path::HierarchyPath;
use super::renderer::GenerationPreview;
use super::tool_registry::ToolHelpView;
use super::{
    commit_message::CommitMessageValidationResult,
    role::{
        AssignmentView, CoordinatorPromptResult, DocumentReadView, DocumentSearchView,
        DocumentView, GitEvidenceReadView, GitEvidenceSetView, GitEvidenceView,
        IssueHistoryEventView, IssuePriorityInput, IssueReadResult, IssueReadView, IssueStateInput,
        IssueSummaryView, PromptEnvelope, ReadFormat, StatusView, VerificationBundle,
    },
};

pub(super) trait CompactRead {
    fn compact(&self) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IssueSearchOutputRow {
    pub(super) title: String,
    pub(super) excerpt: String,
    pub(super) state: IssueState,
    pub(super) priority: IssuePriority,
    pub(super) labels: Vec<String>,
    pub(super) path: HierarchyPath,
    pub(super) revision: IssueRevision,
    pub(super) comment_count: IssueCommentCount,
    pub(super) issue_id: IssueId,
    pub(super) position: IssueSearchPosition,
}

pub(super) fn render_issue_search(
    request: &NormalizedIssueSearch,
    cursor: IssueCursor,
    ordered_remaining: &[IssueSearchOutputRow],
    budget: ResponseByteBudget,
) -> Result<String, ConciseOutputError> {
    let cursor_line = format!("--cursor {}\n", cursor.get());
    let mut output = String::new();
    let mut suffix = cursor_line.clone();
    let page_len = request.limit().min(ordered_remaining.len());
    for (index, row) in ordered_remaining.iter().take(page_len).enumerate() {
        let rendered = format!(
            "{} {} {} {} [{}] {} r{} c{} {}\n",
            AsciiJsonString::new(&row.title),
            AsciiJsonString::new(&row.excerpt),
            row.state.as_str(),
            row.priority.as_str(),
            row.labels.join(","),
            row.path,
            row.revision.get(),
            row.comment_count.get(),
            row.issue_id.as_str(),
        );
        let has_more = index + 1 < ordered_remaining.len();
        let next = if has_more {
            let continuation = request
                .continuation_request(cursor, row.position.clone())
                .map_err(|error| ConciseOutputError::Serialization(error.to_string()))?;
            Some(ContinuationLine::for_serializable(
                "issue_search",
                &continuation,
                ResponseByteBudget::maximum(),
            )?)
        } else {
            None
        };
        let next_suffix = format!(
            "{cursor_line}{}",
            next.as_ref().map_or("", ContinuationLine::as_str)
        );
        let retained = output
            .len()
            .checked_add(rendered.len())
            .and_then(|bytes| bytes.checked_add(next_suffix.len()))
            .ok_or(ConciseOutputError::ResponseTooLarge)?;
        if !budget.fits(retained) {
            if output.is_empty() {
                return Err(ConciseOutputError::ResponseTooLarge);
            }
            break;
        }
        output.push_str(&rendered);
        suffix = next_suffix;
    }
    if output.is_empty() && !ordered_remaining.is_empty() {
        return Err(ConciseOutputError::ResponseTooLarge);
    }
    if !budget.fits(output.len().saturating_add(suffix.len())) {
        return Err(ConciseOutputError::ResponseTooLarge);
    }
    output.push_str(&suffix);
    Ok(output)
}

pub(super) fn render_issue_search_recovery(
    request: &NormalizedIssueSearch,
) -> Result<String, ConciseOutputError> {
    ContinuationLine::for_serializable(
        "issue_search",
        &request.first_request(),
        ResponseByteBudget::maximum(),
    )
    .map(|line| line.as_str().to_owned())
}

pub(super) fn read_response<T>(
    format: Option<ReadFormat>,
    result: &T,
) -> Result<CallToolResult, ErrorData>
where
    T: CompactRead + Serialize,
{
    match format.unwrap_or_default() {
        ReadFormat::Summary => Ok(CallToolResult::success(vec![ContentBlock::text(
            result.compact(),
        )])),
        ReadFormat::Json => {
            let value = serde_json::to_value(result).map_err(|error| {
                ErrorData::internal_error(
                    format!("failed to serialize coordination structured output: {error}"),
                    None,
                )
            })?;
            let mut response = CallToolResult::structured(value);
            response.content.clear();
            Ok(response)
        }
    }
}

pub(super) fn concise_response<T>(result: &T) -> Result<CallToolResult, ErrorData>
where
    T: CompactRead,
{
    let output = result.compact();
    if output.len() > MAX_CONCISE_RESPONSE_BYTES {
        return Err(ErrorData::internal_error(
            "concise coordination output exceeded one MiB",
            None,
        ));
    }
    Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
}

impl CompactRead for PromptEnvelope {
    fn compact(&self) -> String {
        let mut output = format!(
            "Path: {}\nRole: {:?}\nAction: {:?} / {:?}\nContext: {}\n\nObjective\n{}\n",
            self.path, self.role, self.action, self.stage, self.context_digest, self.objective
        );
        append_list(&mut output, "Constraints", &self.constraints);
        append_list(&mut output, "Acceptance", &self.acceptance);
        if !self.dependencies.is_empty() {
            append_list(&mut output, "Dependencies", &self.dependencies);
        }
        output.push_str("\nSelected semantic context\n");
        for section in &self.relevant_sections {
            let _ = writeln!(
                output,
                "- {} {} §{} [{}] {}\n  {}\n",
                section.document_path,
                section.revision_path,
                section.number,
                format!("{:?}", section.kind).to_ascii_lowercase(),
                section.heading,
                one_line(&section.body)
            );
        }
        output.push_str("\nRepository basis\n");
        let _ = write!(
            output,
            "- worktree: {}\n- branch: {}\n- base: {}\n- tree: {}\n- status: {}\n",
            self.repository_basis.worktree_root,
            self.repository_basis.branch,
            self.repository_basis.base_commit,
            self.repository_basis.base_tree,
            self.repository_basis.status_digest
        );
        append_list(
            &mut output,
            "Authorized write paths",
            &self.repository_basis.authorized_write_paths,
        );
        if let Some(evidence) = &self.git_evidence {
            output.push_str("\nReview Git evidence\n");
            append_git_evidence_set(&mut output, evidence);
        }
        output.push_str("\nChecks\n");
        for check in &self.checks {
            let _ = writeln!(
                output,
                "- {} ({:?}, {})\n",
                check.id, check.disposition, check.provider
            );
        }
        output.push_str("\nRequired profile and skills\n");
        let _ = write!(
            output,
            "- profile: {}\n- skills: {}\n",
            self.profile,
            self.required_skills.join(", ")
        );
        output.push_str("\nReturn exactly\n");
        let _ = write!(
            output,
            "- generation: {}\n- context_digest: {}\n- fields: {}\n",
            self.return_contract.exact_generation,
            self.return_contract.exact_context_digest,
            self.return_contract.required_fields.join(", ")
        );
        output
    }
}

impl CompactRead for CoordinatorPromptResult {
    fn compact(&self) -> String {
        let mut output = self.prompt.compact();
        output.push_str("\nCreation context\n");
        match &self.creation_context {
            Some(context) => {
                let _ = write!(
                    output,
                    "- authorization.path: {}\n\
                     - authorization.generation: {}\n\
                     - authorization.context_digest: {}\n\
                     - target_workspace: {}\n\
                     - expected_workspace_cursor: {}\n",
                    context.authorization.path,
                    context.authorization.generation,
                    context.authorization.context_digest,
                    context.target_workspace,
                    context.expected_workspace_cursor
                );
            }
            None => output.push_str("- creation_context: null\n"),
        }
        output
    }
}

impl CompactRead for GitEvidenceView {
    fn compact(&self) -> String {
        let mut output = format!("Git evidence: {}\n\nDirect\n", self.path);
        append_git_evidence_set(&mut output, &self.direct);
        output.push_str("\nRecursive\n");
        append_git_evidence_set(&mut output, &self.recursive);
        output
    }
}

impl CompactRead for GitEvidenceReadView {
    fn compact(&self) -> String {
        self.concise.clone()
    }
}

impl CompactRead for AssignmentView {
    fn compact(&self) -> String {
        format!(
            "{} generation={} role={:?} action={:?} stage={:?} state={:?}\ncontext={}\nbase={}\npolicy={} {}\n",
            self.path,
            self.generation,
            self.role,
            self.action,
            self.stage,
            self.state,
            self.context_digest,
            self.repository.base_commit,
            self.check_policy_blob,
            self.check_policy_digest
        )
    }
}

impl CompactRead for VerificationBundle {
    fn compact(&self) -> String {
        let mut output = format!(
            "{} workspace={} generation={} context={}\npolicy={} {}\nbase={}\nselected_passed={} required_checks={} required_gate={}\n",
            self.path,
            self.workspace_id,
            self.generation,
            self.context_digest,
            self.policy_blob,
            self.policy_digest,
            self.repository_basis.base_commit,
            self.selected_passed,
            self.required_check_count,
            self.required_gate.as_str()
        );
        for result in &self.results {
            let _ = writeln!(
                output,
                "- {} {:?} {:?} cleanup={} exit={:?} timeout={} truncated={} stdout={} stderr={}\n",
                result.id,
                result.disposition,
                result.class,
                result.cleanup.as_str(),
                result.exit_code,
                result.timed_out,
                result.output_truncated,
                result.stdout_digest,
                result.stderr_digest
            );
        }
        for omitted in &self.omitted_checks {
            let _ = writeln!(output, "- omitted {} {:?}", omitted.id, omitted.disposition);
        }
        let _ = writeln!(output, "bundle={}", self.bundle_digest);
        output
    }
}

impl CompactRead for DocumentView {
    fn compact(&self) -> String {
        let mut output = format!(
            "{}{} {} sections={}/{}\n",
            self.path,
            self.revision_path
                .as_ref()
                .map_or(String::new(), |revision| format!(" ({revision})")),
            self.title,
            self.sections.len(),
            self.total_sections
        );
        for section in &self.sections {
            let _ = writeln!(
                output,
                "- §{} [{}] {} id={}\n  {}\n",
                section.number.as_deref().unwrap_or("-"),
                format!("{:?}", section.kind).to_ascii_lowercase(),
                section.heading,
                section.section_id,
                one_line(&section.body)
            );
        }
        if let Some(planning) = &self.planning {
            output.push_str("Planning\n");
            append_snapshot(&mut output, "selected", planning.selected_snapshot.as_ref());
            append_snapshot(&mut output, "accepted", planning.planning.accepted.as_ref());
            append_snapshot(
                &mut output,
                "candidate",
                planning.planning.candidate.as_ref(),
            );
            for dependency in &planning.dependencies {
                match &dependency.precedent {
                    Some(precedent) => {
                        let _ = writeln!(
                            output,
                            "- dependency: {precedent} -> {}",
                            dependency.dependent
                        );
                    }
                    None => {
                        let _ = writeln!(output, "- dependency: {}", dependency.dependent);
                    }
                }
            }
        }
        output
    }
}

impl CompactRead for DocumentSearchView {
    fn compact(&self) -> String {
        self.concise.clone()
    }
}

impl CompactRead for DocumentReadView {
    fn compact(&self) -> String {
        self.concise.clone()
    }
}

impl CompactRead for StatusView {
    fn compact(&self) -> String {
        let mut output = format!(
            "workspace={} registered={} cursor={}\nprojects={}\n",
            self.workspace.workspace_key,
            self.workspace.registered,
            self.workspace
                .cursor
                .map_or_else(|| "-".into(), |cursor| cursor.to_string()),
            self.workspace.project_paths.join(",")
        );
        let Some(scope) = &self.scope else {
            return output;
        };
        let _ = writeln!(
            output,
            "\n{} stage={:?}",
            scope.scope, scope.lifecycle_stage
        );
        if let Some(reopen) = &scope.reopen {
            let state = match reopen.state {
                super::role::ParentReopenStateInput::Incomplete => "incomplete",
                super::role::ParentReopenStateInput::Eligible => "eligible",
                super::role::ParentReopenStateInput::Reauthoring => "reauthoring",
            };
            let _ = writeln!(output, "reopen={state} generation={}", reopen.generation);
        } else {
            output.push_str("reopen=-\n");
        }
        append_snapshot(&mut output, "accepted", scope.planning.accepted.as_ref());
        append_snapshot(&mut output, "candidate", scope.planning.candidate.as_ref());
        let _ = writeln!(
            output,
            "findings current={} shown={} truncated={}",
            scope.finding_count,
            scope.findings.len(),
            scope.findings_truncated
        );
        let _ = writeln!(
            output,
            "evidence current_clean={} current_changes_requested={}",
            scope.current_clean_evidence_count, scope.current_changes_requested_evidence_count
        );
        for action in &scope.actions {
            let _ = writeln!(
                output,
                "- {} g{} {:?}/{:?}/{:?} {:?}",
                action.path,
                action.generation,
                action.role,
                action.action,
                action.stage,
                action.state
            );
            if let Some(gate) = &action.persisted_gate {
                let _ = writeln!(
                    output,
                    "  gate={:?} bundle={}",
                    gate.required_gate, gate.bundle_digest
                );
            }
            if let Some(reservation) = &action.reservation {
                let _ = writeln!(
                    output,
                    "  reservation={} worktree={}",
                    if reservation.active {
                        "active"
                    } else {
                        "released"
                    },
                    reservation.worktree_root
                );
            }
        }
        for finding in &scope.findings {
            let _ = writeln!(
                output,
                "- finding={} {} {:?}/{:?} {}",
                finding.finding_id,
                finding.path,
                finding.kind,
                finding.disposition,
                one_line(&finding.summary)
            );
        }
        let _ = writeln!(
            output,
            "git direct={}/{} recursive={}/{}",
            scope.git_evidence.direct.spans.len(),
            scope.git_evidence.direct.commits.len(),
            scope.git_evidence.recursive.spans.len(),
            scope.git_evidence.recursive.commits.len()
        );
        append_operation(&mut output, scope.generated_operation.as_ref());
        append_operation(&mut output, scope.publication.as_ref());
        output
    }
}

impl CompactRead for IssueReadResult {
    fn compact(&self) -> String {
        let mut output = format!("path={} issue_cursor={}\n", self.path, self.issue_cursor);
        match &self.result {
            IssueReadView::List {
                items,
                total,
                next_issue_id,
            } => {
                let _ = writeln!(
                    output,
                    "list total={} shown={} next={}",
                    total,
                    items.len(),
                    next_issue_id.as_deref().unwrap_or("-")
                );
                for issue in items {
                    append_issue_summary(&mut output, issue);
                }
            }
            IssueReadView::Detail {
                issue,
                history,
                next_history_revision,
            } => {
                let _ = writeln!(
                    output,
                    "detail history_shown={} next_history_revision={}",
                    history.len(),
                    next_history_revision.map_or_else(|| "-".into(), |value| value.to_string())
                );
                append_issue_summary(&mut output, &issue.summary);
                let _ = writeln!(output, "  detail={}", encode_compact_field(&issue.detail));
                for entry in history {
                    let _ = write!(
                        output,
                        "- history issue={} revision={} actor={} role_sequence={} workspace_sequence={} priority={} state={} ",
                        entry.issue_id,
                        entry.revision,
                        entry.actor_workspace,
                        entry.role_event_sequence,
                        entry.workspace_sequence,
                        issue_priority_text(entry.resulting_priority),
                        issue_state_text(entry.resulting_state)
                    );
                    match &entry.event {
                        IssueHistoryEventView::Created {
                            title,
                            detail,
                            priority,
                        } => {
                            let _ = writeln!(
                                output,
                                "operation=created title={} detail={} priority={}",
                                encode_compact_field(title),
                                encode_compact_field(detail),
                                issue_priority_text(*priority)
                            );
                        }
                        IssueHistoryEventView::Edited {
                            title,
                            detail,
                            priority,
                        } => {
                            let _ = writeln!(
                                output,
                                "operation=edited title={} detail={} priority={}",
                                encode_compact_field(title),
                                encode_compact_field(detail),
                                issue_priority_text(*priority)
                            );
                        }
                        IssueHistoryEventView::Commented { body } => {
                            let _ = writeln!(
                                output,
                                "operation=commented body={}",
                                encode_compact_field(body)
                            );
                        }
                        IssueHistoryEventView::StateChanged { from, to, reason } => {
                            let _ = writeln!(
                                output,
                                "operation=state_changed from={} to={} reason={}",
                                issue_state_text(*from),
                                issue_state_text(*to),
                                encode_compact_field(reason)
                            );
                        }
                    }
                }
            }
        }
        output
    }
}

fn append_issue_summary(output: &mut String, issue: &IssueSummaryView) {
    let _ = writeln!(
        output,
        "- issue={} path={} priority={} state={} revision={} comments={} created={} updated={} title={}",
        issue.issue_id,
        issue.path,
        issue_priority_text(issue.priority),
        issue_state_text(issue.state),
        issue.revision,
        issue.comment_count,
        issue.created_role_sequence,
        issue.updated_role_sequence,
        encode_compact_field(&issue.title)
    );
}

const fn issue_priority_text(priority: IssuePriorityInput) -> &'static str {
    match priority {
        IssuePriorityInput::Low => "low",
        IssuePriorityInput::Normal => "normal",
        IssuePriorityInput::High => "high",
        IssuePriorityInput::Critical => "critical",
    }
}

const fn issue_state_text(state: IssueStateInput) -> &'static str {
    match state {
        IssueStateInput::Open => "open",
        IssueStateInput::InProgress => "in_progress",
        IssueStateInput::Blocked => "blocked",
        IssueStateInput::Resolved => "resolved",
        IssueStateInput::Closed => "closed",
    }
}

impl CompactRead for CommitMessageValidationResult {
    fn compact(&self) -> String {
        if self.valid {
            return "valid\n".into();
        }
        let mut output = String::from("invalid\n");
        for error in &self.errors {
            let line = error
                .line
                .map_or_else(|| String::from("-"), |line| line.to_string());
            let _ = writeln!(
                output,
                "{} {} {}",
                error.code.as_str(),
                line,
                AsciiJsonString::new(&error.message)
            );
        }
        output
    }
}

impl CompactRead for GenerationPreview {
    fn compact(&self) -> String {
        generation_preview_text(self)
            .expect("CompactRead is used only after bounded generation preview preflight")
    }
}

pub(super) fn generation_preview_text(
    preview: &GenerationPreview,
) -> Result<String, ConciseOutputError> {
    let mut output = ConciseOutputBuilder::new(ResponseByteBudget::maximum());
    for fact in preview.drift() {
        let row = format!(
            "{} {}\n",
            fact.kind.code(),
            AsciiJsonString::new(&fact.path)
        );
        if !output.try_push(&row, None)? {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
    }
    let basis = preview.basis();
    let basis_row = format!(
        "--basis {} {} {}\n",
        basis.snapshot_digest, basis.candidate_digest, basis.drift_digest
    );
    if !output.try_push(&basis_row, None)? {
        return Err(ConciseOutputError::ResponseTooLarge);
    }
    Ok(output.finish())
}

impl CompactRead for ToolHelpView {
    fn compact(&self) -> String {
        self.compact()
    }
}

fn encode_compact_field(value: &str) -> String {
    if value.is_empty() {
        return String::from(r"\E");
    }
    let characters = value.chars().collect::<Vec<_>>();
    let first_interior = characters.iter().position(|value| !value.is_whitespace());
    let last_interior = characters.iter().rposition(|value| !value.is_whitespace());
    let mut encoded = String::new();
    for (index, character) in characters.iter().copied().enumerate() {
        let boundary = first_interior.is_none_or(|first| index < first)
            || last_interior.is_none_or(|last| index > last);
        encode_scalar(&mut encoded, character, boundary);
    }
    encoded
}

fn encode_scalar(encoded: &mut String, character: char, boundary: bool) {
    match character {
        '\\' => encoded.push_str(r"\\"),
        '\t' => encoded.push_str(r"\t"),
        '\r' => encoded.push_str(r"\r"),
        '\n' => encoded.push_str(r"\n"),
        ' ' if boundary => encoded.push_str(r"\s"),
        value if boundary && value.is_whitespace() => push_unicode_escape(encoded, value),
        value if value.is_control() => push_unicode_escape(encoded, value),
        value => encoded.push(value),
    }
}

fn push_unicode_escape(encoded: &mut String, character: char) {
    let _ = write!(encoded, "\\u{{{:X}}}", u32::from(character));
}

fn append_list(output: &mut String, heading: &str, values: &[String]) {
    if values.is_empty() {
        return;
    }
    let _ = writeln!(output, "\n{heading}");
    for value in values {
        let _ = writeln!(output, "- {}", one_line(value));
    }
}

fn append_git_evidence_set(output: &mut String, evidence: &GitEvidenceSetView) {
    let _ = writeln!(
        output,
        "aggregation={:?} spans={} commits={}",
        evidence.aggregation,
        evidence.spans.len(),
        evidence.commits.len()
    );
    for span in &evidence.spans {
        let _ = writeln!(
            output,
            "- {} {}..{} commits={}",
            span.path,
            span.repository_basis.base_commit,
            span.head_commit,
            span.commit_ids.join(",")
        );
    }
    for commit in &evidence.commits {
        let _ = writeln!(
            output,
            "  {} tree={} subject={}",
            commit.commit_id,
            commit.tree_id,
            AsciiJsonString::new(&commit.subject)
        );
        for change in &commit.changes {
            let _ = writeln!(
                output,
                "    {} {}",
                change.kind.as_str(),
                AsciiJsonString::new(&change.path)
            );
        }
    }
}

fn append_snapshot(
    output: &mut String,
    label: &str,
    snapshot: Option<&super::role::SnapshotBasisView>,
) {
    let _ = match snapshot {
        Some(snapshot) => writeln!(
            output,
            "{label}={} {}",
            snapshot.snapshot_id, snapshot.snapshot_digest
        ),
        None => writeln!(output, "{label}=-"),
    };
}

fn append_operation(output: &mut String, operation: Option<&super::role::GitOperationStatusView>) {
    if let Some(operation) = operation {
        let _ = writeln!(
            output,
            "operation={:?} state={:?} recovery={:?} prepared={}",
            operation.kind, operation.state, operation.recovery, operation.prepared_digest
        );
    }
}

fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}
use std::fmt::Write as _;

#[cfg(test)]
mod tests {
    use super::super::role::{
        CheckDispositionInput, CheckResult, CheckResultClass, OmittedCheck, ProcessInvocation,
        RequiredGateOutcome, RoleInput, VerificationBundle, VerificationCleanupState,
    };
    use super::*;

    #[test]
    fn concise_success_has_exactly_one_text_representation() {
        struct ResultView;

        impl CompactRead for ResultView {
            fn compact(&self) -> String {
                "one concise result\n".into()
            }
        }

        let response = concise_response(&ResultView).expect("concise response");
        assert_eq!(response.content.len(), 1);
        assert_eq!(
            response.content[0].as_text().expect("text content").text,
            "one concise result\n"
        );
        assert!(response.structured_content.is_none());
    }

    #[test]
    fn verification_outputs_distinguish_every_required_gate_outcome() {
        for (required_gate, expected) in [
            (RequiredGateOutcome::NotApplicable, "not_applicable"),
            (RequiredGateOutcome::Incomplete, "incomplete"),
            (RequiredGateOutcome::Passed, "passed"),
            (RequiredGateOutcome::Failed, "failed"),
        ] {
            let bundle = VerificationBundle {
                workspace_id: "workspace".into(),
                path: "P02/I01/S01/C01/T04".into(),
                generation: 1,
                context_digest: "sha256:context".into(),
                policy_blob: "policy-blob".into(),
                policy_digest: "sha256:policy".into(),
                repository_basis: super::super::role::RepositoryBasisView {
                    repository_root: "/repo/.git".into(),
                    worktree_root: "/repo".into(),
                    branch: "refs/heads/main".into(),
                    base_commit: "base".into(),
                    base_tree: "tree".into(),
                    status_digest: "status".into(),
                    authorized_write_paths: vec!["src".into()],
                },
                role: RoleInput::Worker,
                stage: super::super::role::LifecycleStageInput::Implementation,
                results: Vec::new(),
                omitted_checks: Vec::new(),
                selected_passed: false,
                required_check_count: u32::from(
                    required_gate != RequiredGateOutcome::NotApplicable,
                ),
                required_gate,
                bundle_digest: "sha256:bundle".into(),
            };
            assert!(
                bundle
                    .compact()
                    .contains(&format!("required_gate={expected}"))
            );
            assert_eq!(
                serde_json::to_value(&bundle).expect("verification JSON")["required_gate"],
                expected
            );
        }
    }

    #[test]
    fn verification_outputs_expose_cleanup_and_omitted_checks() {
        let empty_digest = super::super::sha256::digest_hex(b"");
        let bundle = VerificationBundle {
            workspace_id: "workspace".into(),
            path: "P02/I01/S01/C01/T04".into(),
            generation: 1,
            context_digest: "sha256:context".into(),
            policy_blob: "policy-blob".into(),
            policy_digest: "sha256:policy".into(),
            repository_basis: super::super::role::RepositoryBasisView {
                repository_root: "/repo/.git".into(),
                worktree_root: "/repo".into(),
                branch: "refs/heads/main".into(),
                base_commit: "base".into(),
                base_tree: "tree".into(),
                status_digest: "status".into(),
                authorized_write_paths: vec!["src".into()],
            },
            role: RoleInput::Worker,
            stage: super::super::role::LifecycleStageInput::Implementation,
            results: vec![CheckResult {
                id: "advisory-cleanup".into(),
                disposition: CheckDispositionInput::Advisory,
                class: CheckResultClass::TimedOut,
                cleanup: VerificationCleanupState::Incomplete,
                exit_code: None,
                timed_out: true,
                output_truncated: false,
                stdout: String::new(),
                stderr: String::new(),
                stdout_digest: empty_digest.clone(),
                stderr_digest: empty_digest,
                command: ProcessInvocation {
                    provider: "test".into(),
                    executable: "test".into(),
                    arguments: Vec::new(),
                    working_directory: "/repo".into(),
                    accepted_blob_id: None,
                },
            }],
            omitted_checks: vec![OmittedCheck {
                id: "required-suffix".into(),
                disposition: CheckDispositionInput::Required,
            }],
            selected_passed: false,
            required_check_count: 1,
            required_gate: RequiredGateOutcome::Failed,
            bundle_digest: "sha256:bundle".into(),
        };

        let compact = bundle.compact();
        assert!(compact.contains("cleanup=incomplete"));
        assert!(compact.contains("- omitted required-suffix Required"));
        let structured = serde_json::to_value(&bundle).expect("verification JSON");
        assert_eq!(structured["results"][0]["cleanup"], "incomplete");
        assert_eq!(
            structured["omitted_checks"],
            serde_json::json!([{"id": "required-suffix", "disposition": "required"}])
        );
    }

    #[test]
    fn issue_reads_preserve_summary_json_cursor_and_truncation_facts() {
        use super::super::role::{
            IssuePriorityInput, IssueReadResult, IssueReadView, IssueStateInput, IssueSummaryView,
        };

        let result = IssueReadResult {
            path: "P01".into(),
            issue_cursor: 9,
            result: IssueReadView::List {
                items: vec![IssueSummaryView {
                    issue_id: "018f22d2-0c9a-7cc8-99b3-a0b5546a34c1".into(),
                    path: "P01/I01".into(),
                    title: "Bounded issue".into(),
                    priority: IssuePriorityInput::High,
                    state: IssueStateInput::Blocked,
                    revision: 3,
                    created_role_sequence: 4,
                    updated_role_sequence: 8,
                    comment_count: 1,
                }],
                total: 3,
                next_issue_id: Some("018f22d2-0c9a-7cc8-99b3-a0b5546a34c1".into()),
            },
        };

        let compact = result.compact();
        let structured = serde_json::to_value(&result).expect("issue read JSON");
        assert!(compact.contains("path=P01 issue_cursor=9"));
        assert!(compact.contains("total=3 shown=1 next=018f22d2-0c9a-7cc8-99b3-a0b5546a34c1"));
        assert_eq!(structured["issue_cursor"], 9);
        assert_eq!(structured["result"]["total"], 3);
        assert_eq!(structured["result"]["items"].as_array().unwrap().len(), 1);
        assert_eq!(
            structured["result"]["next_issue_id"],
            "018f22d2-0c9a-7cc8-99b3-a0b5546a34c1"
        );
    }

    #[test]
    fn issue_search_page_reserves_continuation_and_excludes_lookahead() {
        use super::super::{
            concise_output::{ContinuationLine, ResponseByteBudget},
            issues::{
                IssueCommentCount, IssueCursor, IssueId, IssuePriority, IssueRevision,
                IssueSearchPosition, IssueSequence, IssueState, NormalizedIssueSearch,
            },
            path::HierarchyPath,
            role::issue_contract::IssueSearchRequest,
        };

        let request = serde_json::from_value::<IssueSearchRequest>(serde_json::json!({
            "scope": "P01",
            "include_descendants": true,
            "sort": "updated_desc",
            "limit": 2
        }))
        .expect("search wire");
        let request = NormalizedIssueSearch::try_from(request).expect("normalized search");
        let cursor = IssueCursor::new(7).expect("cursor");
        let first_id = IssueId::parse("018f22d2-0c9a-7cc8-99b3-a0b5546a34c1").expect("UUIDv7");
        let second_id = IssueId::parse("018f22d2-0c9a-7cc8-99b3-a0b5546a34c2").expect("UUIDv7");
        let first_position = IssueSearchPosition::updated_desc(
            IssueSequence::new(2).expect("sequence"),
            first_id.clone(),
        );
        let row = |title: String,
                   excerpt: String,
                   issue_id: IssueId,
                   position: IssueSearchPosition| IssueSearchOutputRow {
            title,
            excerpt,
            state: IssueState::Open,
            priority: IssuePriority::Normal,
            labels: vec!["search".into()],
            path: HierarchyPath::parse("P01/I01").expect("path"),
            revision: IssueRevision::new(1).expect("revision"),
            comment_count: IssueCommentCount::new(0).expect("comments"),
            issue_id,
            position,
        };
        let first = row(
            "First".into(),
            "fits exactly".into(),
            first_id,
            first_position.clone(),
        );
        let lookahead = row(
            "Second".into(),
            "é".repeat(512),
            second_id.clone(),
            IssueSearchPosition::updated_desc(IssueSequence::new(1).expect("sequence"), second_id),
        );
        let first_without_continuation = render_issue_search(
            &request,
            cursor,
            std::slice::from_ref(&first),
            ResponseByteBudget::maximum(),
        )
        .expect("single row");
        let cursor_line = format!("--cursor {}\n", cursor.get());
        let first_row = first_without_continuation
            .strip_suffix(&cursor_line)
            .expect("cursor suffix");
        let next_request = request
            .continuation_request(cursor, first_position)
            .expect("continuation request");
        let next = ContinuationLine::for_serializable(
            "issue_search",
            &next_request,
            ResponseByteBudget::maximum(),
        )
        .expect("continuation line");
        let exact_budget = first_row.len() + cursor_line.len() + next.as_str().len();
        let rendered = render_issue_search(
            &request,
            cursor,
            &[first, lookahead],
            ResponseByteBudget::new(exact_budget).expect("exact budget"),
        )
        .expect("lookahead is uncharged");
        assert_eq!(
            rendered,
            format!("{first_row}{cursor_line}{}", next.as_str())
        );
        assert_eq!(rendered.matches("--cursor ").count(), 1);
        assert_eq!(rendered.matches("--next issue_search ").count(), 1);
        assert!(matches!(
            render_issue_search(
                &request,
                cursor,
                &[row(
                    "First".into(),
                    "fits exactly".into(),
                    IssueId::parse("018f22d2-0c9a-7cc8-99b3-a0b5546a34c1").unwrap(),
                    IssueSearchPosition::updated_desc(
                        IssueSequence::new(2).unwrap(),
                        IssueId::parse("018f22d2-0c9a-7cc8-99b3-a0b5546a34c1").unwrap(),
                    ),
                )],
                ResponseByteBudget::new(first_row.len() + cursor_line.len() - 1).unwrap(),
            ),
            Err(ConciseOutputError::ResponseTooLarge)
        ));
    }
}
