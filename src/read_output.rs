use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock},
};
use serde::Serialize;

use crate::commit_message::CommitMessageValidationResult;
use crate::history_import::{
    ImportEffectCounts, RepositoryHistoryImportPlanOperation, RepositoryHistoryImportPreviewResult,
};
use crate::model::{
    CoordinationRunSnapshot, CoordinationRunsResult, CycleSnapshot, DashboardInfo,
    InitiativeSnapshot, ProjectSnapshot, ReadFormat, ReviewCommitsResult, SequenceSnapshot,
    SpecRevisionSnapshot, TaskSnapshot, TimelineResult, WorkQueue, WorkspaceCursor,
    WorkspacesResult,
};

pub trait CompactRead {
    fn compact_read(&self) -> String;
}

pub(crate) fn read_response<T>(
    format: Option<ReadFormat>,
    result: &T,
) -> Result<CallToolResult, ErrorData>
where
    T: CompactRead + Serialize,
{
    match format.unwrap_or_default() {
        ReadFormat::Summary => Ok(CallToolResult::success(vec![ContentBlock::text(
            result.compact_read(),
        )])),
        ReadFormat::Json => {
            let value = serde_json::to_value(result).map_err(|error| {
                ErrorData::internal_error(
                    format!("Failed to serialize structured content: {error}"),
                    None,
                )
            })?;
            let mut response = CallToolResult::structured(value);
            response.content.clear();
            Ok(response)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactFieldDecodeError {
    MalformedEscape,
    UnknownEscape,
    InvalidScalar,
    NonCanonical,
}

impl std::fmt::Display for CompactFieldDecodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::MalformedEscape => "compact field contains a malformed escape",
            Self::UnknownEscape => "compact field contains an unknown escape",
            Self::InvalidScalar => "compact field escape does not identify a Unicode scalar",
            Self::NonCanonical => "compact field is not canonically encoded",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for CompactFieldDecodeError {}

#[must_use]
pub fn encode_compact_field(value: &str) -> String {
    if value.is_empty() {
        return String::from(r"\E");
    }
    let characters: Vec<char> = value.chars().collect();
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
    use std::fmt::Write as _;

    write!(encoded, "\\u{{{:X}}}", u32::from(character)).expect("writing to String cannot fail");
}

/// Decodes one canonical compact-read field.
///
/// # Errors
///
/// Returns [`CompactFieldDecodeError`] when an escape is malformed, unknown,
/// does not identify a Unicode scalar, or is not the canonical encoding.
pub fn decode_compact_field(encoded: &str) -> Result<String, CompactFieldDecodeError> {
    if encoded == r"\E" {
        return Ok(String::new());
    }
    let mut decoded = String::new();
    let mut characters = encoded.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            decoded.push(character);
            continue;
        }
        decode_escape(&mut decoded, &mut characters)?;
    }
    if encode_compact_field(&decoded) != encoded {
        return Err(CompactFieldDecodeError::NonCanonical);
    }
    Ok(decoded)
}

fn decode_escape(
    decoded: &mut String,
    characters: &mut impl Iterator<Item = char>,
) -> Result<(), CompactFieldDecodeError> {
    match characters.next() {
        Some('\\') => decoded.push('\\'),
        Some('t') => decoded.push('\t'),
        Some('r') => decoded.push('\r'),
        Some('n') => decoded.push('\n'),
        Some('s') => decoded.push(' '),
        Some('u') => decoded.push(decode_unicode_escape(characters)?),
        Some(_) => return Err(CompactFieldDecodeError::UnknownEscape),
        None => return Err(CompactFieldDecodeError::MalformedEscape),
    }
    Ok(())
}

fn decode_unicode_escape(
    characters: &mut impl Iterator<Item = char>,
) -> Result<char, CompactFieldDecodeError> {
    if characters.next() != Some('{') {
        return Err(CompactFieldDecodeError::MalformedEscape);
    }
    let mut hexadecimal = String::new();
    loop {
        match characters.next() {
            Some('}') => break,
            Some(value) if value.is_ascii_digit() || ('A'..='F').contains(&value) => {
                hexadecimal.push(value);
            }
            Some(_) | None => return Err(CompactFieldDecodeError::MalformedEscape),
        }
    }
    if hexadecimal.is_empty() || (hexadecimal.len() > 1 && hexadecimal.starts_with('0')) {
        return Err(CompactFieldDecodeError::MalformedEscape);
    }
    let scalar = u32::from_str_radix(&hexadecimal, 16)
        .map_err(|_| CompactFieldDecodeError::InvalidScalar)?;
    char::from_u32(scalar).ok_or(CompactFieldDecodeError::InvalidScalar)
}

fn push_line(output: &mut String, fields: &[String]) {
    output.push_str(&fields.join("\t"));
    output.push('\n');
}

fn absent_or_field(value: Option<&str>) -> String {
    value.map_or_else(|| String::from(r"\N"), encode_compact_field)
}

fn field_list(values: &[String]) -> String {
    if values.is_empty() {
        String::from(r"\N")
    } else {
        values
            .iter()
            .map(|value| encode_compact_field(value))
            .collect::<Vec<_>>()
            .join(",")
    }
}

const fn archive_state(archived: bool) -> &'static str {
    if archived { "archived" } else { "active" }
}

impl CompactRead for WorkspacesResult {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        for workspace in &self.workspaces {
            push_line(
                &mut output,
                &[
                    String::from("W"),
                    encode_compact_field(&workspace.workspace_id),
                    format!("@{}", workspace.as_of_sequence),
                    field_list(&workspace.project_paths),
                ],
            );
        }
        output
    }
}

impl CompactRead for WorkspaceCursor {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        push_line(
            &mut output,
            &[
                String::from("W"),
                encode_compact_field(&self.workspace_id),
                format!("@{}", self.as_of_sequence),
            ],
        );
        output
    }
}

impl CompactRead for WorkQueue {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        push_line(
            &mut output,
            &[
                String::from("W"),
                encode_compact_field(&self.workspace_id),
                format!("@{}", self.as_of_sequence),
            ],
        );
        for project in &self.projects {
            push_project(&mut output, self, project);
        }
        output
    }
}

fn push_project(output: &mut String, queue: &WorkQueue, project: &ProjectSnapshot) {
    push_line(
        output,
        &[
            String::from("P"),
            encode_compact_field(&project.path),
            String::from(archive_state(project.archived)),
            encode_compact_field(&project.repository),
            encode_compact_field(&project.title),
        ],
    );
    for revision in &project.spec_revisions {
        push_revision(output, revision);
    }
    for initiative in &project.initiatives {
        push_initiative(output, queue, initiative);
    }
}

fn push_initiative(output: &mut String, queue: &WorkQueue, initiative: &InitiativeSnapshot) {
    push_line(
        output,
        &[
            String::from("I"),
            encode_compact_field(&initiative.path),
            String::from(archive_state(initiative.archived)),
            encode_compact_field(&initiative.title),
        ],
    );
    for revision in &initiative.spec_revisions {
        push_revision(output, revision);
    }
    for sequence in &initiative.sequences {
        push_sequence(output, queue, sequence);
    }
}

fn push_revision(output: &mut String, revision: &SpecRevisionSnapshot) {
    push_line(
        output,
        &[
            String::from("V"),
            encode_compact_field(&revision.path),
            encode_compact_field(&revision.artifact_uri),
            encode_compact_field(&revision.artifact_digest),
        ],
    );
}

fn push_sequence(output: &mut String, queue: &WorkQueue, sequence: &SequenceSnapshot) {
    push_line(
        output,
        &[
            String::from("S"),
            encode_compact_field(&sequence.path),
            String::from(archive_state(sequence.archived)),
            encode_compact_field(&sequence.adopted_spec_revision.path),
            encode_compact_field(&sequence.title),
        ],
    );
    for cycle in &sequence.cycles {
        push_line(
            output,
            &[
                String::from("C"),
                encode_compact_field(&cycle.path),
                String::from(cycle.phase.as_str()),
                String::from(cycle_review_state(cycle)),
                String::from(archive_state(cycle.archived)),
                encode_compact_field(&cycle.spec_revision.path),
                encode_compact_field(&cycle.title),
            ],
        );
        for task in &cycle.tasks {
            push_task(output, queue, task);
        }
    }
}

fn cycle_review_state(cycle: &CycleSnapshot) -> &'static str {
    match cycle.holistic_review.as_ref() {
        None => "unreviewed",
        Some(review) if !review.valid => "invalidated",
        Some(review) => review.verdict.as_str(),
    }
}

fn push_task(output: &mut String, queue: &WorkQueue, task: &TaskSnapshot) {
    push_line(
        output,
        &[
            String::from("T"),
            encode_compact_field(&task.path),
            String::from(task.status.as_str()),
            String::from(archive_state(task.archived)),
            queue_flags(queue, &task.path),
            absent_or_field(task.checked_out_by_workspace_id.as_deref()),
            field_list(&task.depends_on),
            encode_compact_field(&task.title),
        ],
    );
    if let Some(reason) = &task.blocked_reason {
        push_line(
            output,
            &[
                String::from("B"),
                encode_compact_field(&task.path),
                encode_compact_field(reason),
            ],
        );
    }
}

fn queue_flags(queue: &WorkQueue, task_path: &str) -> String {
    let mut flags = Vec::new();
    if queue.current.iter().any(|item| item.path == task_path) {
        flags.push("current");
    }
    if queue.ready.iter().any(|item| item.path == task_path) {
        flags.push("ready");
    }
    if queue.blocked.iter().any(|item| item.path == task_path) {
        flags.push("blocked");
    }
    if queue
        .next
        .as_ref()
        .is_some_and(|item| item.path == task_path)
    {
        flags.push("next");
    }
    if flags.is_empty() {
        String::from(r"\N")
    } else {
        flags.join(",")
    }
}

impl CompactRead for ReviewCommitsResult {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        push_line(
            &mut output,
            &[
                String::from("R"),
                encode_compact_field(&self.workspace_id),
                format!("@{}", self.as_of_sequence),
                encode_compact_field(&self.path),
                encode_compact_field(&self.title),
            ],
        );
        for commit in &self.recursive_git_commits {
            push_line(
                &mut output,
                &[
                    String::from("G"),
                    encode_compact_field(&commit.commit_sha),
                    encode_compact_field(&commit.attributed_entity_path),
                    encode_compact_field(&commit.repository),
                ],
            );
        }
        output
    }
}

impl CompactRead for TimelineResult {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        for event in &self.events {
            push_line(
                &mut output,
                &[
                    String::from("E"),
                    event.sequence.to_string(),
                    String::from(event.kind.as_str()),
                    encode_compact_field(&event.subject),
                    encode_compact_field(&event.actor_workspace_id),
                    event.observed_at_ms.to_string(),
                ],
            );
        }
        output
    }
}

impl CompactRead for CoordinationRunsResult {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        push_line(
            &mut output,
            &[String::from("R"), format!("@{}", self.as_of_sequence)],
        );
        for run in &self.runs {
            push_run(&mut output, run);
        }
        output
    }
}

fn push_run(output: &mut String, run: &CoordinationRunSnapshot) {
    push_line(
        output,
        &[
            String::from("RUN"),
            encode_compact_field(&run.workspace_id),
            encode_compact_field(&run.owner_project_path),
            String::from(run.status.as_str()),
            encode_compact_field(&run.code),
            encode_compact_field(&run.kind),
            encode_compact_field(&run.title),
        ],
    );
    if let Some(note) = &run.note {
        push_line(output, &[String::from("NOTE"), encode_compact_field(note)]);
    }
    for participant in &run.participants {
        push_line(
            output,
            &[
                String::from("PART"),
                encode_compact_field(&participant.project_path),
                encode_compact_field(&participant.role),
                encode_compact_field(&participant.repository),
            ],
        );
    }
    for handoff in &run.handoffs {
        push_line(
            output,
            &[
                String::from("HAND"),
                encode_compact_field(&handoff.issuer_project_path),
                encode_compact_field(&handoff.recipient_project_path),
                String::from(handoff.status.as_str()),
                encode_compact_field(&handoff.code),
                encode_compact_field(&handoff.objective),
            ],
        );
        if let Some(reason) = &handoff.blocked_reason {
            push_line(
                output,
                &[String::from("BLOCK"), encode_compact_field(reason)],
            );
        }
        for candidate in &handoff.candidates {
            push_line(
                output,
                &[
                    String::from("CAND"),
                    encode_compact_field(&candidate.project_path),
                    encode_compact_field(&candidate.commit_sha),
                    encode_compact_field(&candidate.repository),
                    encode_compact_field(&candidate.report_uri),
                    encode_compact_field(&candidate.report_digest),
                ],
            );
        }
    }
}

impl CompactRead for RepositoryHistoryImportPreviewResult {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        push_line(
            &mut output,
            &[
                String::from("W"),
                encode_compact_field(&self.workspace_id),
                format!("@{}", self.based_on_workspace_sequence),
            ],
        );
        push_line(
            &mut output,
            &[
                String::from("D"),
                encode_compact_field(&self.preview_digest),
            ],
        );
        for operation in &self.plan.operations {
            push_import_operation(&mut output, operation);
        }
        push_effects(&mut output, &self.effects);
        output
    }
}

fn push_import_operation(output: &mut String, operation: &RepositoryHistoryImportPlanOperation) {
    match operation {
        RepositoryHistoryImportPlanOperation::Entity {
            operation,
            entity_kind,
            path,
            title,
            repository,
            spec_revision_path,
            task_status,
            archived,
        } => push_line(
            output,
            &[
                String::from("OP_ENTITY"),
                String::from(operation.as_str()),
                String::from(entity_kind.as_str()),
                encode_compact_field(path),
                archived.to_string(),
                absent_or_field(repository.as_deref()),
                absent_or_field(spec_revision_path.as_deref()),
                task_status.map_or_else(|| String::from(r"\N"), |value| value.as_str().into()),
                encode_compact_field(title),
            ],
        ),
        RepositoryHistoryImportPlanOperation::SpecRevision {
            operation,
            revision_path,
            artifact_uri,
            artifact_digest,
        } => push_line(
            output,
            &[
                String::from("OP_REVISION"),
                String::from(operation.as_str()),
                encode_compact_field(revision_path),
                encode_compact_field(artifact_uri),
                encode_compact_field(artifact_digest),
            ],
        ),
        RepositoryHistoryImportPlanOperation::TaskDependencies {
            operation,
            task_path,
            depends_on,
        } => push_line(
            output,
            &[
                String::from("OP_DEPS"),
                String::from(operation.as_str()),
                encode_compact_field(task_path),
                field_list(depends_on),
            ],
        ),
        RepositoryHistoryImportPlanOperation::GitCommit {
            operation,
            target_path,
            repository,
            commit_sha,
            git_author_time_ms,
            git_committer_time_ms,
        } => push_line(
            output,
            &[
                String::from("OP_GIT"),
                String::from(operation.as_str()),
                encode_compact_field(commit_sha),
                encode_compact_field(target_path),
                encode_compact_field(repository),
                git_author_time_ms.to_string(),
                git_committer_time_ms.to_string(),
            ],
        ),
    }
}

fn push_effects(output: &mut String, effects: &ImportEffectCounts) {
    let counts = [
        ("entities_created", effects.entities_created),
        ("entities_reused", effects.entities_reused),
        ("entities_updated", effects.entities_updated),
        ("revisions_created", effects.revisions_created),
        ("revisions_reused", effects.revisions_reused),
        ("dependency_sets_created", effects.dependency_sets_created),
        ("dependency_sets_reused", effects.dependency_sets_reused),
        ("dependency_sets_updated", effects.dependency_sets_updated),
        ("git_commits_created", effects.git_commits_created),
        ("git_commits_reused", effects.git_commits_reused),
    ];
    let mut fields = vec![String::from("FX")];
    fields.extend(
        counts
            .into_iter()
            .filter(|(_, count)| *count != 0)
            .map(|(name, count)| format!("{name}={count}")),
    );
    push_line(output, &fields);
}

impl CompactRead for CommitMessageValidationResult {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        push_line(
            &mut output,
            &[
                String::from(if self.valid { "VALID" } else { "INVALID" }),
                encode_compact_field(&self.subject),
            ],
        );
        for error in &self.errors {
            push_line(
                &mut output,
                &[
                    String::from("ERR"),
                    String::from(error.code.as_str()),
                    error
                        .line
                        .map_or_else(|| String::from(r"\N"), |line| line.to_string()),
                    encode_compact_field(&error.message),
                ],
            );
        }
        output
    }
}

impl CompactRead for DashboardInfo {
    fn compact_read(&self) -> String {
        let mut output = String::new();
        push_line(
            &mut output,
            &[
                String::from("URL"),
                encode_compact_field(&self.dashboard_url),
            ],
        );
        output
    }
}

#[cfg(test)]
mod compact_read_tests {
    use super::{CompactRead, decode_compact_field, encode_compact_field};
    use crate::commit_message::{ValidateCommitMessageRequest, validate_commit_message};
    use crate::history_import::{
        AuthoredRepositoryHistoryImport, ImportEffectCounts, ImportOperation,
        PreviewRepositoryHistoryImportRequest, RepositoryHistoryImportPlan,
        RepositoryHistoryImportPlanOperation, RepositoryHistoryImportPreviewResult,
    };
    use crate::model::{
        CandidateSnapshot, CoordinationParticipantSnapshot, CoordinationRunSnapshot,
        CoordinationRunStatus, CoordinationRunsRequest, CoordinationRunsResult,
        CycleClosureSnapshot, CyclePhase, CycleReviewSnapshot, CycleSnapshot, DashboardInfo,
        EntityKind, EventKind, EventPayload, EventRecord, GetWorkspacesRequest, GitCommitSnapshot,
        HandoffSnapshot, HandoffStatus, HolisticReviewVerdict, InitiativeSnapshot,
        OpenDashboardRequest, ProjectSnapshot, ReadFormat, ReviewCommitsRequest,
        ReviewCommitsResult, RevisionOwnerKind, SequenceSnapshot, SpecRevisionSnapshot,
        TaskSnapshot, TaskStatus, TimelineRequest, TimelineResult, WorkItemSnapshot, WorkQueue,
        WorkQueueRequest, WorkspaceCursor, WorkspaceCursorRequest, WorkspaceSummary,
        WorkspacesResult,
    };
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    fn from_json<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("request must deserialize")
    }

    #[test]
    fn compact_read_formats_cover_all_final_request_models() {
        assert_eq!(
            serde_json::to_string(&ReadFormat::Summary).expect("serialize"),
            "\"summary\""
        );
        assert_eq!(
            serde_json::to_string(&ReadFormat::Json).expect("serialize"),
            "\"json\""
        );
        let format_schema =
            serde_json::to_value(schemars::schema_for!(ReadFormat)).expect("format schema");
        assert_eq!(format_schema["enum"], json!(["summary", "json"]));
        let workspaces: GetWorkspacesRequest = from_json(json!({"format": "json"}));
        let cursor: WorkspaceCursorRequest =
            from_json(json!({"workspace_id": "ws", "format": "summary"}));
        let queue: WorkQueueRequest = from_json(json!({"workspace_id": "ws", "format": "json"}));
        let review: ReviewCommitsRequest =
            from_json(json!({"workspace_id": "ws", "target_path": "P01", "format": "json"}));
        let timeline: TimelineRequest = from_json(json!({"workspace_id": "ws", "format": "json"}));
        let runs: CoordinationRunsRequest = from_json(json!({"format": "json"}));
        let preview: PreviewRepositoryHistoryImportRequest = from_json(json!({
            "workspace_id": "ws",
            "manifest": {"format_version": 3, "projects": []},
            "format": "json"
        }));
        let validation: ValidateCommitMessageRequest =
            from_json(json!({"message": "fix(api): reject invalid input", "format": "json"}));
        let dashboard: OpenDashboardRequest = from_json(json!({}));
        assert!(serde_json::from_value::<GetWorkspacesRequest>(json!({"format": "xml"})).is_err());
        assert_eq!(workspaces.format, Some(ReadFormat::Json));
        assert_eq!(cursor.format, Some(ReadFormat::Summary));
        assert_eq!(queue.format, Some(ReadFormat::Json));
        assert_eq!(review.format, Some(ReadFormat::Json));
        assert_eq!(timeline.format, Some(ReadFormat::Json));
        assert_eq!(runs.format, Some(ReadFormat::Json));
        assert_eq!(preview.format, Some(ReadFormat::Json));
        assert_eq!(validation.format, Some(ReadFormat::Json));
        assert_eq!(dashboard.format, None);
    }

    #[test]
    fn compact_read_field_encoding_round_trips_exact_boundaries() {
        let cases = [
            ("", r"\E"),
            ("\\", r"\\"),
            ("\t\r\n", r"\t\r\n"),
            (r"\N", r"\\N"),
            (r"\E", r"\\E"),
            (" leading ", r"\sleading\s"),
            ("\u{2003}wide\u{2002}", r"\u{2003}wide\u{2002}"),
            ("a\u{2003}b", "a\u{2003}b"),
            ("a\u{7f}b", r"a\u{7F}b"),
            ("all spaces", "all spaces"),
            ("  ", r"\s\s"),
        ];
        for (decoded, encoded) in cases {
            assert_eq!(encode_compact_field(decoded), encoded);
            assert_eq!(
                decode_compact_field(encoded).expect("canonical encoding"),
                decoded
            );
        }
    }

    #[test]
    fn compact_read_field_decoder_rejects_malformed_or_noncanonical_escapes() {
        for malformed in [
            "",
            r"\Eembedded",
            r"embedded\E",
            r"\N",
            r"\q",
            r"\u{}",
            r"\u{00A0}",
            r"\u{a0}",
            r"\u{110000}",
            r"\u{D800}",
            r"\u{41}",
            "raw\tfield",
        ] {
            assert!(
                decode_compact_field(malformed).is_err(),
                "accepted malformed encoding {malformed:?}"
            );
        }
    }

    #[test]
    fn workspace_cursor_incarnation_does_not_expand_compact_summary() {
        let cursor = WorkspaceCursor {
            workspace_id: "ws".into(),
            workspace_incarnation: "018f0000-0000-7000-8000-000000000000".into(),
            as_of_sequence: 7,
        };

        assert_eq!(cursor.compact_read(), "W\tws\t@7\n");
        assert_eq!(
            serde_json::to_value(cursor).expect("cursor JSON"),
            json!({
                "workspace_id": "ws",
                "workspace_incarnation": "018f0000-0000-7000-8000-000000000000",
                "as_of_sequence": 7
            })
        );
        assert!(
            serde_json::from_value::<WorkspaceCursor>(
                json!({"workspace_id": "ws", "as_of_sequence": 7})
            )
            .is_err()
        );
    }

    #[test]
    fn compact_read_workspaces_cursor_and_dashboard_match_exact_grammar() {
        let workspaces = WorkspacesResult {
            workspaces: vec![
                WorkspaceSummary {
                    workspace_id: " ws\tone ".into(),
                    as_of_sequence: 12,
                    project_count: 2,
                    project_paths: vec!["P01".into(), "P03".into()],
                },
                WorkspaceSummary {
                    workspace_id: "empty".into(),
                    as_of_sequence: 0,
                    project_count: 0,
                    project_paths: Vec::new(),
                },
            ],
        };
        assert_eq!(
            workspaces.compact_read(),
            "W\t\\sws\\tone\\s\t@12\tP01,P03\nW\tempty\t@0\t\\N\n"
        );
        assert_eq!(
            WorkspaceCursor {
                workspace_id: "ws".into(),
                workspace_incarnation: "018f0000-0000-7000-8000-000000000000".into(),
                as_of_sequence: 7,
            }
            .compact_read(),
            "W\tws\t@7\n"
        );
        assert_eq!(
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:4312/".into(),
                binding: "127.0.0.1:4312".into(),
                local_only: true,
            }
            .compact_read(),
            "URL\thttp://127.0.0.1:4312/\n"
        );
        assert_eq!(
            serde_json::to_value(workspaces).expect("serialize"),
            json!({"workspaces": [
                {"workspace_id": " ws\tone ", "as_of_sequence": 12, "project_count": 2,
                 "project_paths": ["P01", "P03"]},
                {"workspace_id": "empty", "as_of_sequence": 0, "project_count": 0,
                 "project_paths": []}
            ]})
        );
    }

    fn revision(path: &str) -> SpecRevisionSnapshot {
        SpecRevisionSnapshot {
            path: path.into(),
            owner_kind: RevisionOwnerKind::Initiative,
            owner_path: "P01/I01".into(),
            revision: "V01".into(),
            artifact_uri: "plans/spec.md".into(),
            artifact_digest: "sha256:spec".into(),
            published_sequence: 2,
            spec_revision_id: "revision-id".into(),
            owner_id: "initiative-id".into(),
        }
    }

    fn git(path: &str) -> GitCommitSnapshot {
        GitCommitSnapshot {
            repository: "/repo".into(),
            commit_sha: "0123456789012345678901234567890123456789".into(),
            attributed_entity_kind: EntityKind::Task,
            attributed_entity_path: path.into(),
            recorded_by_workspace_id: "worker".into(),
            recorded_sequence: 9,
            attributed_entity_id: "task-id".into(),
        }
    }

    fn task(path: &str, status: TaskStatus, archived: bool) -> TaskSnapshot {
        TaskSnapshot {
            code: path.rsplit('/').next().expect("task code").into(),
            ordinal: 1,
            title: format!("title {path}"),
            path: path.into(),
            status,
            checked_out_by_workspace_id: (status == TaskStatus::CheckedOut)
                .then(|| "worker".into()),
            blocked_reason: (status == TaskStatus::Blocked).then(|| " waiting\nnow ".into()),
            depends_on: if path.ends_with("T02") {
                vec!["P01/I01/S01/C01/T01".into()]
            } else {
                Vec::new()
            },
            dependencies_satisfied: true,
            direct_git_commits: vec![git(path)],
            archived,
            last_sequence: 10,
            entity_id: format!("id-{path}"),
        }
    }

    fn item(path: &str, status: TaskStatus) -> WorkItemSnapshot {
        WorkItemSnapshot {
            path: path.into(),
            title: format!("title {path}"),
            status,
            project_path: "P01".into(),
            initiative_path: "P01/I01".into(),
            sequence_path: "P01/I01/S01".into(),
            cycle_path: "P01/I01/S01/C01".into(),
            spec_revision_path: "P01/I01/V01".into(),
            spec_revision: "V01".into(),
            artifact_uri: "plans/spec.md".into(),
            direct_git_commits: vec![git(path)],
            checked_out_by_workspace_id: None,
            blocked_reason: None,
        }
    }

    fn queue_fixture() -> WorkQueue {
        let first = "P01/I01/S01/C01/T01";
        let second = "P01/I01/S01/C01/T02";
        let third = "P01/I01/S01/C01/T03";
        let completed = "P01/I01/S01/C01/T04";
        let archived = "P01/I01/S01/C02/T01";
        let cycles = vec![
            cycle_fixture(
                "P01/I01/S01/C01",
                CyclePhase::InProgress,
                false,
                vec![
                    task(first, TaskStatus::CheckedOut, false),
                    task(second, TaskStatus::Pending, false),
                    task(third, TaskStatus::Blocked, false),
                    task(completed, TaskStatus::Completed, false),
                ],
            ),
            cycle_fixture(
                "P01/I01/S01/C02",
                CyclePhase::Archived,
                false,
                vec![task(archived, TaskStatus::Pending, true)],
            ),
            cycle_fixture("P01/I01/S01/C03", CyclePhase::Archived, true, Vec::new()),
        ];
        WorkQueue {
            workspace_id: "workspace".into(),
            as_of_sequence: 21,
            projects: vec![project_fixture(cycles), empty_project_fixture()],
            current: vec![item(first, TaskStatus::CheckedOut)],
            ready: vec![item(second, TaskStatus::Pending)],
            blocked: vec![item(third, TaskStatus::Blocked)],
            next: Some(item(second, TaskStatus::Pending)),
        }
    }

    fn empty_project_fixture() -> ProjectSnapshot {
        ProjectSnapshot {
            code: "P02".into(),
            ordinal: 2,
            title: "second project".into(),
            repository: "/repo-two".into(),
            path: "P02".into(),
            spec_revisions: Vec::new(),
            direct_git_commits: Vec::new(),
            initiatives: Vec::new(),
            archived: false,
            last_sequence: 21,
            entity_id: "project-two-id".into(),
        }
    }

    fn cycle_fixture(
        path: &str,
        phase: CyclePhase,
        archived: bool,
        tasks: Vec<TaskSnapshot>,
    ) -> CycleSnapshot {
        CycleSnapshot {
            code: path.rsplit('/').next().expect("cycle code").into(),
            ordinal: 1,
            title: format!("title {path}"),
            path: path.into(),
            phase,
            holistic_review: None,
            closure: None,
            spec_revision: revision("P01/I01/V01"),
            direct_git_commits: vec![git(path)],
            tasks,
            archived,
            last_sequence: 20,
            entity_id: format!("id-{path}"),
        }
    }

    fn review(
        verdict: HolisticReviewVerdict,
        valid: bool,
        invalidated_sequence: Option<i64>,
    ) -> CycleReviewSnapshot {
        CycleReviewSnapshot {
            verdict,
            reviewed_commit_sha: "0123456789012345678901234567890123456789".into(),
            artifact_uri: "artifact://review".into(),
            artifact_digest: "sha256:review".into(),
            recorded_sequence: 20,
            valid,
            invalidated_sequence,
        }
    }

    fn project_fixture(cycles: Vec<CycleSnapshot>) -> ProjectSnapshot {
        ProjectSnapshot {
            code: "P01".into(),
            ordinal: 1,
            title: " project ".into(),
            repository: "/repo".into(),
            path: "P01".into(),
            spec_revisions: vec![revision("P01/V01")],
            direct_git_commits: vec![git("P01")],
            initiatives: vec![InitiativeSnapshot {
                code: "I01".into(),
                ordinal: 1,
                title: "initiative".into(),
                path: "P01/I01".into(),
                spec_revisions: vec![revision("P01/I01/V01")],
                direct_git_commits: vec![git("P01/I01")],
                sequences: vec![SequenceSnapshot {
                    code: "S01".into(),
                    ordinal: 1,
                    title: "sequence".into(),
                    path: "P01/I01/S01".into(),
                    adopted_spec_revision: revision("P01/I01/V01"),
                    direct_git_commits: vec![git("P01/I01/S01")],
                    cycles,
                    archived: false,
                    last_sequence: 20,
                    entity_id: "sequence-id".into(),
                }],
                archived: true,
                last_sequence: 20,
                entity_id: "initiative-id".into(),
            }],
            archived: false,
            last_sequence: 20,
            entity_id: "project-id".into(),
        }
    }

    #[test]
    fn compact_read_work_queue_preserves_raw_and_derived_decisions() {
        let queue = queue_fixture();
        let expected = concat!(
            "W\tworkspace\t@21\n",
            "P\tP01\tactive\t/repo\t\\sproject\\s\n",
            "V\tP01/V01\tplans/spec.md\tsha256:spec\n",
            "I\tP01/I01\tarchived\tinitiative\n",
            "V\tP01/I01/V01\tplans/spec.md\tsha256:spec\n",
            "S\tP01/I01/S01\tactive\tP01/I01/V01\tsequence\n",
            "C\tP01/I01/S01/C01\tin_progress\tunreviewed\tactive\tP01/I01/V01\ttitle P01/I01/S01/C01\n",
            "T\tP01/I01/S01/C01/T01\tchecked_out\tactive\tcurrent\tworker\t\\N\ttitle P01/I01/S01/C01/T01\n",
            "T\tP01/I01/S01/C01/T02\tpending\tactive\tready,next\t\\N\tP01/I01/S01/C01/T01\ttitle P01/I01/S01/C01/T02\n",
            "T\tP01/I01/S01/C01/T03\tblocked\tactive\tblocked\t\\N\t\\N\ttitle P01/I01/S01/C01/T03\n",
            "B\tP01/I01/S01/C01/T03\t\\swaiting\\nnow\\s\n",
            "T\tP01/I01/S01/C01/T04\tcompleted\tactive\t\\N\t\\N\t\\N\ttitle P01/I01/S01/C01/T04\n",
            "C\tP01/I01/S01/C02\tarchived\tunreviewed\tactive\tP01/I01/V01\ttitle P01/I01/S01/C02\n",
            "T\tP01/I01/S01/C02/T01\tpending\tarchived\t\\N\t\\N\t\\N\ttitle P01/I01/S01/C02/T01\n",
            "C\tP01/I01/S01/C03\tarchived\tunreviewed\tarchived\tP01/I01/V01\ttitle P01/I01/S01/C03\n",
            "P\tP02\tactive\t/repo-two\tsecond project\n",
        );
        let json = serde_json::to_value(&queue).expect("serialize full queue");
        assert_eq!(json["projects"][0]["archived"], false);
        assert_eq!(json["projects"][0]["initiatives"][0]["archived"], true);
        assert_eq!(
            json["projects"][0]["initiatives"][0]["sequences"][0]["cycles"][1]["phase"],
            "archived"
        );
        assert_eq!(
            json["projects"][0]["initiatives"][0]["sequences"][0]["cycles"][2]["archived"],
            true
        );
        assert!(
            json.to_string()
                .contains("0123456789012345678901234567890123456789")
        );
        assert_eq!(queue.compact_read(), expected);
        assert!(!expected.contains("0123456789012345678901234567890123456789"));
    }

    #[test]
    fn compact_cycle_records_expose_exact_review_state_as_seven_fields() {
        let mut queue = queue_fixture();
        let cycles = &mut queue.projects[0].initiatives[0].sequences[0].cycles;
        cycles[0].holistic_review = Some(review(HolisticReviewVerdict::Clean, true, None));
        cycles[1].holistic_review = Some(review(HolisticReviewVerdict::NotClean, true, None));
        cycles[2].holistic_review = Some(review(HolisticReviewVerdict::Clean, false, Some(23)));
        cycles.push(cycle_fixture(
            "P01/I01/S01/C04",
            CyclePhase::Complete,
            false,
            Vec::new(),
        ));

        let compact = queue.compact_read();
        let records = compact
            .lines()
            .filter(|line| line.starts_with("C\t"))
            .collect::<Vec<_>>();
        assert_eq!(
            records,
            [
                "C\tP01/I01/S01/C01\tin_progress\tclean\tactive\tP01/I01/V01\ttitle P01/I01/S01/C01",
                "C\tP01/I01/S01/C02\tarchived\tnot_clean\tactive\tP01/I01/V01\ttitle P01/I01/S01/C02",
                "C\tP01/I01/S01/C03\tarchived\tinvalidated\tarchived\tP01/I01/V01\ttitle P01/I01/S01/C03",
                "C\tP01/I01/S01/C04\tcomplete\tunreviewed\tactive\tP01/I01/V01\ttitle P01/I01/S01/C04",
            ]
        );
        assert!(records.iter().all(|record| record.split('\t').count() == 7));
    }

    #[test]
    fn cycle_json_orders_nullable_review_and_closure_evidence_after_phase() {
        let mut cycle = cycle_fixture("P01/I01/S01/C01", CyclePhase::Closed, false, Vec::new());
        cycle.holistic_review = Some(review(HolisticReviewVerdict::Clean, true, None));
        cycle.closure = Some(CycleClosureSnapshot {
            published_commit_sha: "a".repeat(40),
            publication_attestation_uri: "artifact://publication".into(),
            publication_attestation_digest: format!("sha256:{}", "b".repeat(64)),
            review_sequence: 21,
            closed_sequence: 22,
        });

        let json = serde_json::to_string(&cycle).expect("serialize cycle");
        let phase = json.find("\"phase\"").expect("phase");
        let review = json.find("\"holistic_review\"").expect("review");
        let closure = json.find("\"closure\"").expect("closure");
        let revision = json.find("\"spec_revision\"").expect("revision");
        assert!(phase < review && review < closure && closure < revision);
        assert!(json.contains(
            r#""holistic_review":{"verdict":"clean","reviewed_commit_sha":"0123456789012345678901234567890123456789","artifact_uri":"artifact://review","artifact_digest":"sha256:review","recorded_sequence":20,"valid":true,"invalidated_sequence":null}"#
        ));
        assert!(json.contains(
            r#""closure":{"published_commit_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","publication_attestation_uri":"artifact://publication","publication_attestation_digest":"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","review_sequence":21,"closed_sequence":22}"#
        ));

        cycle.holistic_review = None;
        cycle.closure = None;
        let json = serde_json::to_string(&cycle).expect("serialize null evidence");
        assert!(json.contains(r#""holistic_review":null,"closure":null"#));
    }

    #[test]
    fn compact_read_review_commits_keeps_recursive_sha_path_and_repository() {
        let result = ReviewCommitsResult {
            workspace_id: "workspace".into(),
            as_of_sequence: 11,
            entity_kind: EntityKind::Project,
            code: "P01".into(),
            title: "review scope".into(),
            path: "P01".into(),
            recursive_git_commits: vec![
                git("P01/I01/S01/C01/T01"),
                GitCommitSnapshot {
                    repository: "/other".into(),
                    commit_sha: "abcdefabcdefabcdefabcdefabcdefabcdefabcd".into(),
                    attributed_entity_kind: EntityKind::Cycle,
                    attributed_entity_path: "P01/I01/S01/C01".into(),
                    recorded_by_workspace_id: "other-worker".into(),
                    recorded_sequence: 10,
                    attributed_entity_id: "cycle-id".into(),
                },
            ],
        };
        assert_eq!(
            result.compact_read(),
            concat!(
                "R\tworkspace\t@11\tP01\treview scope\n",
                "G\t0123456789012345678901234567890123456789\tP01/I01/S01/C01/T01\t/repo\n",
                "G\tabcdefabcdefabcdefabcdefabcdefabcdefabcd\tP01/I01/S01/C01\t/other\n",
            )
        );
    }

    #[test]
    fn compact_read_timeline_and_validation_match_exact_grammar() {
        let timeline = TimelineResult {
            events: vec![EventRecord {
                sequence: 3,
                event_id: "event-id".into(),
                command_id: "command-id".into(),
                observed_at_ms: -12,
                workspace_id: "workspace".into(),
                actor_workspace_id: "actor".into(),
                subject: "P01/I01".into(),
                kind: EventKind::TaskCheckedOut,
                subject_id: "task-id".into(),
                payload: EventPayload::TaskCheckedOut {
                    task_id: "task-id".into(),
                },
            }],
        };
        assert_eq!(
            timeline.compact_read(),
            "E\t3\ttask_checked_out\tP01/I01\tactor\t-12\n"
        );
        assert_eq!(
            validate_commit_message("fix(api): reject invalid input").compact_read(),
            "VALID\tfix(api): reject invalid input\n"
        );
        assert_eq!(
            validate_commit_message("").compact_read(),
            concat!(
                "INVALID\t\\E\n",
                "ERR\tempty_message\t1\tcommit message must contain a subject\n"
            )
        );
    }

    #[test]
    fn compact_read_coordination_runs_preserves_nesting_and_repositories() {
        let result = CoordinationRunsResult {
            as_of_sequence: 50,
            runs: vec![CoordinationRunSnapshot {
                run_id: "run-id".into(),
                workspace_id: "shared".into(),
                owner_project_path: "P01".into(),
                code: "R01".into(),
                ordinal: 1,
                title: " release ".into(),
                kind: "integration".into(),
                status: CoordinationRunStatus::Active,
                note: Some(String::new()),
                participants: vec![CoordinationParticipantSnapshot {
                    project_path: "P02".into(),
                    workspace_id: "shared".into(),
                    code: "P02".into(),
                    title: "participant".into(),
                    repository: "/repo-two".into(),
                    ordinal: 1,
                    role: "recipient".into(),
                }],
                handoffs: vec![HandoffSnapshot {
                    handoff_id: "handoff-id".into(),
                    run_id: "run-id".into(),
                    code: "H01".into(),
                    ordinal: 1,
                    objective: " ship\tit ".into(),
                    issuer_project_path: "P01".into(),
                    recipient_project_path: "P02".into(),
                    status: HandoffStatus::CandidatePublished,
                    blocked_reason: Some(" waiting ".into()),
                    candidates: vec![CandidateSnapshot {
                        candidate_id: "candidate-id".into(),
                        project_path: "P02".into(),
                        repository: "/repo-two".into(),
                        commit_sha: "abcdefabcdefabcdefabcdefabcdefabcdefabcd".into(),
                        report_uri: "reports/out.md".into(),
                        report_digest: "sha256:report".into(),
                        published_sequence: 49,
                    }],
                    last_sequence: 49,
                }],
                last_sequence: 50,
            }],
        };
        assert_eq!(
            result.compact_read(),
            concat!(
                "R\t@50\n",
                "RUN\tshared\tP01\tactive\tR01\tintegration\t\\srelease\\s\n",
                "NOTE\t\\E\n",
                "PART\tP02\trecipient\t/repo-two\n",
                "HAND\tP01\tP02\tcandidate_published\tH01\t\\sship\\tit\\s\n",
                "BLOCK\t\\swaiting\\s\n",
                "CAND\tP02\tabcdefabcdefabcdefabcdefabcdefabcdefabcd\t/repo-two\treports/out.md\tsha256:report\n",
            )
        );
    }

    #[test]
    fn compact_read_import_preview_preserves_operations_times_and_effects() {
        let result = RepositoryHistoryImportPreviewResult {
            workspace_id: "workspace".into(),
            based_on_workspace_sequence: 8,
            preview_digest: "sha256:preview".into(),
            plan: RepositoryHistoryImportPlan {
                format_version: 3,
                operations: vec![
                    RepositoryHistoryImportPlanOperation::Entity {
                        operation: ImportOperation::Update,
                        entity_kind: EntityKind::Task,
                        path: "P01/I01/S01/C01/T01".into(),
                        title: String::new(),
                        repository: None,
                        spec_revision_path: None,
                        task_status: Some(TaskStatus::Pending),
                        archived: true,
                    },
                    RepositoryHistoryImportPlanOperation::SpecRevision {
                        operation: ImportOperation::Reuse,
                        revision_path: "P01/I01/V01".into(),
                        artifact_uri: "plans/spec.md".into(),
                        artifact_digest: "sha256:spec".into(),
                    },
                    RepositoryHistoryImportPlanOperation::TaskDependencies {
                        operation: ImportOperation::Create,
                        task_path: "P01/I01/S01/C01/T01".into(),
                        depends_on: Vec::new(),
                    },
                    RepositoryHistoryImportPlanOperation::GitCommit {
                        operation: ImportOperation::Create,
                        target_path: "P01/I01/S01/C01/T01".into(),
                        repository: "/repo".into(),
                        commit_sha: "0123456789012345678901234567890123456789".into(),
                        git_author_time_ms: -1,
                        git_committer_time_ms: 2,
                    },
                ],
                effects: ImportEffectCounts::default(),
            },
            effects: ImportEffectCounts {
                entities_updated: 1,
                revisions_reused: 2,
                dependency_sets_created: 1,
                git_commits_created: 1,
                ..ImportEffectCounts::default()
            },
        };
        assert_eq!(
            result.compact_read(),
            concat!(
                "W\tworkspace\t@8\n",
                "D\tsha256:preview\n",
                "OP_ENTITY\tupdate\ttask\tP01/I01/S01/C01/T01\ttrue\t\\N\t\\N\tpending\t\\E\n",
                "OP_REVISION\treuse\tP01/I01/V01\tplans/spec.md\tsha256:spec\n",
                "OP_DEPS\tcreate\tP01/I01/S01/C01/T01\t\\N\n",
                "OP_GIT\tcreate\t0123456789012345678901234567890123456789\tP01/I01/S01/C01/T01\t/repo\t-1\t2\n",
                "FX\tentities_updated=1\trevisions_reused=2\tdependency_sets_created=1\tgit_commits_created=1\n",
            )
        );
    }

    #[test]
    fn compact_read_empty_collections_and_zero_effects_are_exact() {
        assert_eq!(
            WorkspacesResult {
                workspaces: Vec::new()
            }
            .compact_read(),
            ""
        );
        assert_eq!(TimelineResult { events: Vec::new() }.compact_read(), "");
        assert_eq!(
            ReviewCommitsResult {
                workspace_id: "workspace".into(),
                as_of_sequence: 1,
                entity_kind: EntityKind::Project,
                code: "P01".into(),
                title: "scope".into(),
                path: "P01".into(),
                recursive_git_commits: Vec::new(),
            }
            .compact_read(),
            "R\tworkspace\t@1\tP01\tscope\n"
        );
        let preview = RepositoryHistoryImportPreviewResult {
            workspace_id: "workspace".into(),
            based_on_workspace_sequence: 0,
            preview_digest: "sha256:empty".into(),
            plan: RepositoryHistoryImportPlan {
                format_version: 3,
                operations: Vec::new(),
                effects: ImportEffectCounts::default(),
            },
            effects: ImportEffectCounts::default(),
        };
        assert_eq!(
            preview.compact_read(),
            "W\tworkspace\t@0\nD\tsha256:empty\nFX\n"
        );
        let _: PreviewRepositoryHistoryImportRequest = PreviewRepositoryHistoryImportRequest {
            workspace_id: "workspace".into(),
            manifest: AuthoredRepositoryHistoryImport {
                format_version: 3,
                projects: Vec::new(),
                git_commits: Vec::new(),
            },
            format: None,
        };
    }
}
