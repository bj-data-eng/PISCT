use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock},
};
use serde::Serialize;

use crate::model::ReadFormat;

use super::role::{
    AssignmentView, DocumentSearchView, DocumentView, PromptEnvelope, StatusView,
    VerificationBundle,
};

pub(super) trait P02CompactRead {
    fn compact(&self) -> String;
}

pub(super) fn read_response<T>(
    format: Option<ReadFormat>,
    result: &T,
) -> Result<CallToolResult, ErrorData>
where
    T: P02CompactRead + Serialize,
{
    match format.unwrap_or_default() {
        ReadFormat::Summary => Ok(CallToolResult::success(vec![ContentBlock::text(
            result.compact(),
        )])),
        ReadFormat::Json => {
            let value = serde_json::to_value(result).map_err(|error| {
                ErrorData::internal_error(
                    format!("failed to serialize P02 structured output: {error}"),
                    None,
                )
            })?;
            let mut response = CallToolResult::structured(value);
            response.content.clear();
            Ok(response)
        }
    }
}

impl P02CompactRead for PromptEnvelope {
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
            "- generation: {}\n- context_digest: {}\n- fields: {}\n- authored commit SHA: forbidden\n",
            self.return_contract.exact_generation,
            self.return_contract.exact_context_digest,
            self.return_contract.required_fields.join(", ")
        );
        output
    }
}

impl P02CompactRead for AssignmentView {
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

impl P02CompactRead for VerificationBundle {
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
                "- {} {:?} {:?} exit={:?} timeout={} truncated={} stdout={} stderr={}\n",
                result.id,
                result.disposition,
                result.class,
                result.exit_code,
                result.timed_out,
                result.output_truncated,
                result.stdout_digest,
                result.stderr_digest
            );
        }
        let _ = writeln!(output, "bundle={}", self.bundle_digest);
        output
    }
}

impl P02CompactRead for DocumentView {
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
        output
    }
}

impl P02CompactRead for DocumentSearchView {
    fn compact(&self) -> String {
        let mut output = format!(
            "matches={} truncated={}\n",
            self.matches.len(),
            self.truncated
        );
        for result in &self.matches {
            let _ = writeln!(
                output,
                "- {}{} {} id={}\n  {}\n",
                result.path,
                result
                    .revision_path
                    .as_ref()
                    .map_or(String::new(), |revision| format!(" ({revision})")),
                result.heading,
                result.section_id,
                one_line(&result.excerpt)
            );
        }
        output
    }
}

impl P02CompactRead for StatusView {
    fn compact(&self) -> String {
        let mut output = format!(
            "{} stage={:?} cursor={} open_findings={}\n",
            self.scope, self.lifecycle_stage, self.workspace_cursor, self.open_findings
        );
        for assignment in &self.assignments {
            let _ = writeln!(
                output,
                "- {} g{} {:?}/{:?} {:?} {}\n",
                assignment.path,
                assignment.generation,
                assignment.role,
                assignment.action,
                assignment.state,
                assignment.context_digest
            );
        }
        output
    }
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

fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}
use std::fmt::Write as _;

#[cfg(test)]
mod tests {
    use super::super::role::{RequiredGateOutcome, RoleInput, VerificationBundle};
    use super::*;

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
                },
                role: RoleInput::Worker,
                stage: super::super::role::LifecycleStageInput::Implementation,
                results: Vec::new(),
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
}
