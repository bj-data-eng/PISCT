use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock},
};
use serde::Serialize;

use super::concise_output::{
    AsciiJsonString, ConciseOutputBuilder, ConciseOutputError, ContinuationLine,
    MAX_CONCISE_RESPONSE_BYTES, ResponseByteBudget, RetryLine,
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
    review_status::ReviewStatusCapture,
    role::{
        AssignmentView, ConcernScopeStatusView, CoordinatorPromptResult, DocumentReadView,
        DocumentSearchView, DocumentView, GitEvidenceReadView, GitEvidenceSetView, GitEvidenceView,
        PromptEnvelope, StatusView, VerificationBundle, WorkspaceStatusView,
        control_contract::{
            ConciseStatusResult, CoordinatorStatusRequest, ReviewRecordsConcern,
            ReviewRecordsPageInput, ReviewRecordsStatusRequest,
        },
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
    let retry = ordered_remaining.is_empty().then(|| {
        RetryLine::for_serializable(
            "issue_search",
            &request.first_request(),
            ResponseByteBudget::maximum(),
        )
    });
    let retry = retry.transpose()?;
    let mut suffix = format!(
        "{cursor_line}{}",
        retry.as_ref().map_or("", RetryLine::as_str)
    );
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
    RetryLine::for_serializable(
        "issue_search",
        &request.first_request(),
        ResponseByteBudget::maximum(),
    )
    .map(|line| line.as_str().to_owned())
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
        use super::concise_output::AsciiJsonString;

        let generation = self.return_contract.exact_generation;
        let mut output = format!(
            "{} g{} {}\nrole={} action={} stage={}\nobjective {}\n",
            self.path,
            generation,
            self.context_digest,
            enum_token(self.role),
            enum_token(self.action),
            enum_token(self.stage),
            AsciiJsonString::new(&one_line(&self.objective)),
        );
        for constraint in &self.constraints {
            let _ = writeln!(
                output,
                "constraint {}",
                AsciiJsonString::new(&one_line(constraint))
            );
        }
        for acceptance in &self.acceptance {
            let _ = writeln!(
                output,
                "acceptance {}",
                AsciiJsonString::new(&one_line(acceptance))
            );
        }
        if !self.dependencies.is_empty() {
            for dependency in &self.dependencies {
                let _ = writeln!(output, "dependency {dependency}");
            }
        }
        if let Some(publication) = &self.cycle_cleanup_publication {
            let _ = writeln!(
                output,
                "cleanup_publication {} {} {}",
                publication.publication_id,
                publication.publication_digest,
                publication.remote_readback_sha,
            );
        }
        for section in &self.relevant_sections {
            let _ = writeln!(
                output,
                "evidence {} {} {} {} {}",
                section.revision_path,
                enum_token(section.kind),
                section.section_id,
                AsciiJsonString::new(&section.heading),
                AsciiJsonString::new(&one_line(&section.body)),
            );
        }
        for candidate in &self.sequence_candidates {
            let _ = writeln!(
                output,
                "sequence {} g{} {} {} {}",
                candidate.sequence_path,
                candidate.generation,
                candidate.revision_path,
                candidate.sequence_digest,
                AsciiJsonString::new(&candidate.markdown),
            );
        }
        let _ = writeln!(
            output,
            "repository {} {} {} {}",
            self.repository_basis.base_commit,
            self.repository_basis.base_tree,
            self.repository_basis.status_digest,
            AsciiJsonString::new(&self.repository_basis.worktree_root),
        );
        if let Some(evidence) = &self.git_evidence {
            for span in &evidence.spans {
                let _ = writeln!(
                    output,
                    "git {} {}..{}",
                    span.path, span.repository_basis.base_commit, span.head_commit
                );
            }
        }
        for check in &self.checks {
            let _ = writeln!(
                output,
                "check {} {} {}",
                AsciiJsonString::new(&check.id),
                enum_token(check.disposition),
                AsciiJsonString::new(&check.provider),
            );
        }
        let verify_tool = match self.role {
            super::role::RoleInput::Coordinator => "coordinator_verify",
            super::role::RoleInput::Worker => "worker_verify",
            super::role::RoleInput::Reviewer => "reviewer_verify",
        };
        let guard = format!(
            "{{\"path\":{},\"generation\":{generation},\"context_digest\":{}}}",
            serde_json::to_string(&self.path).expect("prompt path serializes"),
            serde_json::to_string(&self.context_digest).expect("context digest serializes"),
        );
        let _ = writeln!(output, "permitted");
        let _ = writeln!(output, "{verify_tool} {guard}");
        let _ = writeln!(output, "coordinator_submit {guard}");
        output
    }
}

impl CompactRead for CoordinatorPromptResult {
    fn compact(&self) -> String {
        match self {
            Self::Assignment {
                prompt,
                creation_context,
            } => {
                let mut output = prompt.compact();
                if let Some(context) = creation_context {
                    let request = serde_json::json!({
                        "operation": "allocate",
                        "parent": prompt.path,
                        "expected_workspace_cursor": context.expected_workspace_cursor,
                        "authorization": context.authorization,
                    });
                    let _ = writeln!(output, "coordinator_create {request}");
                }
                output
            }
            Self::Planning {
                session,
                lifecycle_state,
                blockers,
                workspace,
                creation_authority,
            } => serde_json::to_string(&serde_json::json!({
                "mode": "planning",
                "session": session,
                "lifecycle_state": lifecycle_state,
                "blockers": blockers,
                "workspace": workspace,
                "creation_authority": creation_authority,
            }))
            .expect("planning prompt serializes"),
        }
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
        let mut output = format!(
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
        );
        for candidate in &self.sequence_candidates {
            let _ = writeln!(
                output,
                "sequence={} generation={} revision={} digest={}",
                candidate.sequence_path,
                candidate.generation,
                candidate.revision_path,
                candidate.sequence_digest,
            );
        }
        output
    }
}

impl CompactRead for VerificationBundle {
    fn compact(&self) -> String {
        let mut output = format!(
            "{} workspace={} generation={} profile={} context={}\nplanning={} policy={} {} workflow={}\nbase={} tree={} status={}\nselected_passed={} required_checks={} required_gate={}\n",
            self.path,
            self.workspace_id,
            self.generation,
            self.verification_profile,
            self.context_digest,
            self.planning_snapshot_digest,
            self.policy_blob,
            self.policy_digest,
            self.workflow_contract_digest,
            self.repository_basis.base_commit,
            self.repository_basis.base_tree,
            self.repository_basis.status_digest,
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
                "- {} parent={} [{}] {}\n  {}\n",
                section.section_id,
                section.parent_section_id.as_deref().unwrap_or("root"),
                format!("{:?}", section.kind).to_ascii_lowercase(),
                section.heading,
                one_line(&section.body)
            );
        }
        if let Some(candidate) = &self.sequence_candidate {
            let _ = write!(
                output,
                "Sequence candidate generation={} revision={} digest={}\n{}\n",
                candidate.generation,
                candidate.revision_path,
                candidate.sequence_digest,
                candidate.markdown,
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

pub(super) fn render_workspace_status(
    workspace: &WorkspaceStatusView,
) -> Result<ConciseStatusResult, ConciseOutputError> {
    let mut output = ConciseOutputBuilder::new(ResponseByteBudget::maximum());
    let header = format!(
        "workspace {} registered={} allocation_cursor={} projects={}\n",
        workspace.workspace_key,
        workspace.registered,
        workspace
            .cursor
            .map_or_else(|| "-".to_owned(), |value| value.to_string()),
        workspace.project_paths.len(),
    );
    if !output.try_push(&header, None)? {
        return Err(ConciseOutputError::ResponseTooLarge);
    }
    for path in &workspace.project_paths {
        if !output.try_push(&format!("{path}\n"), None)? {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
    }
    ConciseStatusResult::new(output.finish())
        .map_err(|reason| ConciseOutputError::Serialization(reason.to_owned()))
}

pub(super) fn render_scope_status(
    scope: &ConcernScopeStatusView,
) -> Result<ConciseStatusResult, ConciseOutputError> {
    let mut output = ConciseOutputBuilder::new(ResponseByteBudget::maximum());
    let mut rendered = format!(
        "{} stage={} actions={} dependencies={} findings={}/{} findings_truncated={} clean_evidence={} changes_requested_evidence={}\n",
        scope.scope,
        enum_token(scope.lifecycle_stage),
        scope.actions.len(),
        scope.dependency_edges.len(),
        scope.findings.len(),
        scope.finding_count,
        scope.findings_truncated,
        scope.current_clean_evidence_count,
        scope.current_changes_requested_evidence_count,
    );
    if let Some(reconciliation) = &scope.reconciliation {
        let _ = writeln!(
            rendered,
            "reconciliation selected={} generation={} opened={} pending_actions={} retained_sibling_receipts={}",
            reconciliation.selected_path,
            reconciliation.selected_generation,
            reconciliation.opened_reconciliation.len(),
            reconciliation.affected_pending_actions.len(),
            reconciliation.retained_sibling_receipt_count,
        );
        for opened in &reconciliation.opened_reconciliation {
            let _ = writeln!(
                rendered,
                "opened_reconciliation {} generation={} state={}",
                opened.path,
                opened.document_generation,
                enum_token(opened.state),
            );
        }
        for action in &reconciliation.affected_pending_actions {
            let _ = writeln!(
                rendered,
                "reconciliation_action {} generation={} action_id={} state={} waits_for={}",
                action.path,
                action.action_generation,
                action.action_id,
                enum_token(action.state),
                action.waits_for.join(","),
            );
        }
    } else {
        rendered.push_str("reconciliation -\n");
    }
    append_snapshot(&mut rendered, "accepted", scope.planning.accepted.as_ref());
    append_snapshot(
        &mut rendered,
        "candidate",
        scope.planning.candidate.as_ref(),
    );
    let _ = writeln!(
        rendered,
        "planning_interrupted_stage={}",
        scope
            .planning
            .interrupted_stage
            .map_or_else(|| "-".to_owned(), enum_token)
    );
    if let Some(session) = &scope.planning.session {
        let _ = writeln!(
            rendered,
            "planning_session {} generation={} state={} candidate={}",
            session.session_id,
            session.generation,
            enum_token(session.state),
            session
                .candidate_snapshot
                .as_ref()
                .map_or("-", |snapshot| snapshot.snapshot_digest.as_str()),
        );
    } else {
        rendered.push_str("planning_session -\n");
    }
    for sprawl in &scope.closure.sprawl {
        let _ = writeln!(
            rendered,
            "sprawl {} generation={} verdict={} result={} correctness={}",
            sprawl.initiative_path,
            sprawl.initiative_generation,
            enum_token(sprawl.verdict),
            sprawl.result_digest,
            sprawl.correctness_receipt_digest,
        );
    }
    for resolution in &scope.closure.resolutions {
        let _ = writeln!(
            rendered,
            "planning_resolution {} source={} generation={} state={} targets={}",
            resolution.link_id,
            resolution.source_initiative_path,
            resolution.source_initiative_generation,
            enum_token(resolution.state),
            resolution.targets.len(),
        );
    }
    for cleanup in &scope.closure.cleanup {
        let _ = writeln!(
            rendered,
            "cycle_cleanup {} generation={} state={} publication={} readback={}",
            cleanup.cycle_path,
            cleanup.cycle_generation,
            enum_token(cleanup.state),
            cleanup.publication_digest,
            cleanup.remote_readback_sha,
        );
    }
    if let Some(finalization) = &scope.closure.finalization {
        let _ = writeln!(
            rendered,
            "project_finalization {} generation={} version={} prior={} result={} git_span={}",
            finalization.project_path,
            finalization.project_generation,
            enum_token(finalization.version_decision.classification),
            finalization.version_decision.prior_version,
            finalization.version_decision.result_version,
            finalization.git_span_id,
        );
    } else {
        rendered.push_str("project_finalization -\n");
    }
    if !output.try_push(&rendered, None)? {
        return Err(ConciseOutputError::ResponseTooLarge);
    }
    for action in &scope.actions {
        let mut row = format!(
            "{} g{} {} {} {} {}",
            action.path,
            action.generation,
            enum_token(action.role),
            enum_token(action.action),
            enum_token(action.stage),
            enum_token(action.state),
        );
        if let Some(snapshot) = &action.selected_snapshot {
            let _ = write!(
                row,
                " snapshot={}@{}",
                snapshot.snapshot_id, snapshot.snapshot_digest
            );
        }
        if let Some(assignment) = &action.assignment {
            let _ = write!(row, " assignment_context={}", assignment.context_digest);
        }
        if let Some(reservation) = &action.reservation {
            let _ = write!(
                row,
                " reservation={} worktree={}",
                if reservation.active {
                    "active"
                } else {
                    "released"
                },
                AsciiJsonString::new(&reservation.worktree_root),
            );
        }
        if let Some(gate) = &action.persisted_gate {
            let _ = write!(
                row,
                " gate={} profile={} bundle={} planning={} policy={} workflow={} base={} tree={} git={} sequence={}",
                gate.required_gate.as_str(),
                gate.verification_profile,
                gate.bundle_digest,
                gate.planning_snapshot_digest,
                gate.policy_digest,
                gate.workflow_contract_digest,
                gate.repository_basis.base_commit,
                gate.repository_basis.base_tree,
                gate.git_observation_digest,
                gate.recorded_sequence,
            );
        }
        row.push('\n');
        if !output.try_push(&row, None)? {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
    }
    for edge in &scope.dependency_edges {
        let row = edge.precedent.as_ref().map_or_else(
            || format!("{}\n", edge.dependent),
            |precedent| format!("{precedent} -> {}\n", edge.dependent),
        );
        if !output.try_push(&row, None)? {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
    }
    for finding in &scope.findings {
        let row = format!(
            "{} {} {} {} {} {}\n",
            finding.path,
            finding.finding_id,
            enum_token(finding.kind),
            enum_token(finding.severity),
            enum_token(finding.disposition),
            AsciiJsonString::new(&finding.summary),
        );
        if !output.try_push(&row, None)? {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
    }
    ConciseStatusResult::new(output.finish())
        .map_err(|reason| ConciseOutputError::Serialization(reason.to_owned()))
}

pub(super) fn render_review_status(
    path: &str,
    capture: &ReviewStatusCapture,
    page: &ReviewRecordsPageInput,
) -> Result<ConciseStatusResult, ConciseOutputError> {
    let records = &capture.review_records;
    let header = format!(
        "{} review_cursor={} findings_total={} evidence_total={}\n",
        path, records.review_cursor, records.findings.total, records.evidence.total,
    );
    let mut output = String::new();
    output.push_str(&header);
    let mut finding_after = page.finding_after.clone();
    let mut evidence_after = page.evidence_after.clone();
    let mut finding_index = 0_usize;
    let mut evidence_index = 0_usize;
    loop {
        let candidate = if let Some(finding) = records.findings.items.get(finding_index) {
            Some((
                format!(
                    "finding {} {} {} assignment={} evidence={} {} {} recorded={} state={} invalidated={} snapshot={} revision={} section={} {} {}\n",
                    finding.path,
                    finding.finding_id,
                    enum_token(finding.kind),
                    finding.assignment_id.as_deref().unwrap_or("-"),
                    finding.evidence_id.as_deref().unwrap_or("-"),
                    enum_token(finding.severity),
                    enum_token(finding.disposition),
                    finding.recorded_sequence,
                    enum_token(finding.state),
                    finding
                        .invalidated_sequence
                        .map_or_else(|| "-".to_owned(), |value| value.to_string()),
                    finding.snapshot_id.as_deref().unwrap_or("-"),
                    finding.revision_path.as_deref().unwrap_or("-"),
                    finding.section_id.as_deref().unwrap_or("-"),
                    AsciiJsonString::new(&finding.summary),
                    AsciiJsonString::new(&finding.detail),
                ),
                true,
                finding.finding_id.clone(),
            ))
        } else {
            records.evidence.items.get(evidence_index).map(|evidence| {
                (
                    format!(
                        "evidence {} snapshot={} {} recorded={} state={} invalidated={} findings=[{}]\n",
                        evidence.evidence_id,
                        evidence.snapshot_id,
                        enum_token(evidence.disposition),
                        evidence.recorded_sequence,
                        enum_token(evidence.state),
                        evidence.invalidated_sequence.map_or_else(|| "-".to_owned(), |value| value.to_string()),
                        evidence.matching_finding_ids.join(","),
                    ),
                    false,
                    evidence.evidence_id.clone(),
                )
            })
        };
        let Some((row, is_finding, identity)) = candidate else {
            break;
        };
        let candidate_finding_after = if is_finding {
            Some(identity.clone())
        } else {
            finding_after.clone()
        };
        let candidate_evidence_after = if is_finding {
            evidence_after.clone()
        } else {
            Some(identity.clone())
        };
        let more_findings = finding_index + usize::from(is_finding) < records.findings.items.len()
            || records.findings.next_after.is_some();
        let more_evidence = evidence_index + usize::from(!is_finding)
            < records.evidence.items.len()
            || records.evidence.next_after.is_some();
        let continuation = (more_findings || more_evidence)
            .then(|| {
                let request = CoordinatorStatusRequest::ReviewRecords(ReviewRecordsStatusRequest {
                    concern: ReviewRecordsConcern::ReviewRecords,
                    path: path.to_owned(),
                    page: Some(ReviewRecordsPageInput {
                        review_cursor: Some(records.review_cursor),
                        finding_after: candidate_finding_after.clone(),
                        evidence_after: candidate_evidence_after.clone(),
                        limit: page.limit,
                    }),
                });
                ContinuationLine::for_serializable(
                    "coordinator_status",
                    &request,
                    ResponseByteBudget::maximum(),
                )
            })
            .transpose()?;
        let required = output
            .len()
            .checked_add(row.len())
            .and_then(|bytes| {
                bytes.checked_add(continuation.as_ref().map_or(0, |line| line.as_str().len()))
            })
            .ok_or(ConciseOutputError::ResponseTooLarge)?;
        if !ResponseByteBudget::maximum().fits(required) {
            if finding_index == 0 && evidence_index == 0 {
                return Err(ConciseOutputError::ResponseTooLarge);
            }
            break;
        }
        output.push_str(&row);
        finding_after = candidate_finding_after;
        evidence_after = candidate_evidence_after;
        if is_finding {
            finding_index += 1;
        } else {
            evidence_index += 1;
        }
    }
    let has_more = finding_index < records.findings.items.len()
        || evidence_index < records.evidence.items.len()
        || records.findings.next_after.is_some()
        || records.evidence.next_after.is_some();
    if has_more {
        let request = CoordinatorStatusRequest::ReviewRecords(ReviewRecordsStatusRequest {
            concern: ReviewRecordsConcern::ReviewRecords,
            path: path.to_owned(),
            page: Some(ReviewRecordsPageInput {
                review_cursor: Some(records.review_cursor),
                finding_after,
                evidence_after,
                limit: page.limit,
            }),
        });
        let continuation = ContinuationLine::for_serializable(
            "coordinator_status",
            &request,
            ResponseByteBudget::maximum(),
        )?;
        if !ResponseByteBudget::maximum()
            .fits(output.len().saturating_add(continuation.as_str().len()))
        {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
        output.push_str(continuation.as_str());
    }
    ConciseStatusResult::new(output)
        .map_err(|reason| ConciseOutputError::Serialization(reason.to_owned()))
}

fn enum_token<T: Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .expect("closed status enum serializes")
        .as_str()
        .expect("closed status enum serializes as a string")
        .to_owned()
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
        if let Some(reconciliation) = &scope.reconciliation {
            let _ = writeln!(
                output,
                "reconciliation={} generation={} opened={} pending_actions={} retained_sibling_receipts={}",
                reconciliation.selected_path,
                reconciliation.selected_generation,
                reconciliation.opened_reconciliation.len(),
                reconciliation.affected_pending_actions.len(),
                reconciliation.retained_sibling_receipt_count,
            );
        } else {
            output.push_str("reconciliation=-\n");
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
                planning_snapshot_digest: "sha256:snapshot".into(),
                policy_blob: "policy-blob".into(),
                policy_digest: "sha256:policy".into(),
                workflow_contract_digest: "sha256:workflow".into(),
                verification_profile: "task_focused".into(),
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
            planning_snapshot_digest: "sha256:snapshot".into(),
            policy_blob: "policy-blob".into(),
            policy_digest: "sha256:policy".into(),
            workflow_contract_digest: "sha256:workflow".into(),
            verification_profile: "task_focused".into(),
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
