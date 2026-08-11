use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const MAX_COMMIT_MESSAGE_BYTES: usize = 64 * 1024;
const MAX_SUBJECT_CHARACTERS: usize = 72;
const MAX_COMMIT_MESSAGE_DIAGNOSTICS: usize = 64;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidateCommitMessageRequest {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[non_exhaustive]
pub struct CommitMessageValidationResult {
    pub valid: bool,
    pub subject: String,
    pub commit_type: Option<CommitType>,
    pub scope: Option<String>,
    pub breaking: bool,
    pub trailers: Vec<CommitMessageTrailer>,
    pub errors: Vec<CommitMessageViolation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum CommitType {
    Feat,
    Fix,
    Refactor,
    Perf,
    Test,
    Docs,
    Build,
    Ci,
    Chore,
    Revert,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[non_exhaustive]
pub struct CommitMessageTrailer {
    pub kind: CommitTrailerKind,
    pub value: String,
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CommitTrailerKind {
    BreakingChange,
    Refs,
    Closes,
    Reverts,
    CoAuthoredBy,
    SignedOffBy,
    ReviewedBy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[non_exhaustive]
pub struct CommitMessageViolation {
    pub code: CommitMessageViolationCode,
    pub line: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CommitMessageViolationCode {
    EmptyMessage,
    MessageTooLarge,
    CarriageReturn,
    SubjectFormat,
    SubjectTooLong,
    SummaryCase,
    SummaryTrailingPeriod,
    MissingSeparator,
    TrailerFormat,
    TrailerNotAllowed,
    TrailerPlacement,
    TrailerValueEmpty,
    DuplicateTrailer,
    BreakingChangeMismatch,
    RevertBodyMissing,
    RevertsMissing,
    RevertsForbidden,
    RevertsInvalidObjectId,
}

impl CommitMessageViolationCode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EmptyMessage => "empty_message",
            Self::MessageTooLarge => "message_too_large",
            Self::CarriageReturn => "carriage_return",
            Self::SubjectFormat => "subject_format",
            Self::SubjectTooLong => "subject_too_long",
            Self::SummaryCase => "summary_case",
            Self::SummaryTrailingPeriod => "summary_trailing_period",
            Self::MissingSeparator => "missing_separator",
            Self::TrailerFormat => "trailer_format",
            Self::TrailerNotAllowed => "trailer_not_allowed",
            Self::TrailerPlacement => "trailer_placement",
            Self::TrailerValueEmpty => "trailer_value_empty",
            Self::DuplicateTrailer => "duplicate_trailer",
            Self::BreakingChangeMismatch => "breaking_change_mismatch",
            Self::RevertBodyMissing => "revert_body_missing",
            Self::RevertsMissing => "reverts_missing",
            Self::RevertsForbidden => "reverts_forbidden",
            Self::RevertsInvalidObjectId => "reverts_invalid_object_id",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ParsedHeader<'a> {
    commit_type: CommitType,
    scope: &'a str,
    breaking: bool,
}

#[must_use]
pub fn validate_commit_message(message: &str) -> CommitMessageValidationResult {
    if message.len() > MAX_COMMIT_MESSAGE_BYTES {
        return oversized_message_result();
    }

    let content = message.trim_end_matches('\n');
    let subject = content.lines().next().unwrap_or_default().to_owned();
    let mut result = CommitMessageValidationResult {
        valid: false,
        subject: subject.clone(),
        commit_type: None,
        scope: None,
        breaking: false,
        trailers: Vec::new(),
        errors: Vec::new(),
    };

    if content.is_empty() {
        result.push_error(
            CommitMessageViolationCode::EmptyMessage,
            Some(1),
            "commit message must contain a subject",
        );
        return result;
    }

    if let Some(line) = message
        .split('\n')
        .position(|line| line.contains('\r'))
        .and_then(|index| u32::try_from(index + 1).ok())
    {
        result.push_error(
            CommitMessageViolationCode::CarriageReturn,
            Some(line),
            "commit messages must use LF line endings",
        );
    }

    if subject.chars().count() > MAX_SUBJECT_CHARACTERS {
        result.push_error(
            CommitMessageViolationCode::SubjectTooLong,
            Some(1),
            format!("commit subject must not exceed {MAX_SUBJECT_CHARACTERS} characters"),
        );
    }
    if subject.ends_with('.') {
        result.push_error(
            CommitMessageViolationCode::SummaryTrailingPeriod,
            Some(1),
            "commit summary must not end with a period",
        );
    }

    let parsed_header = parse_header(&subject);
    match parsed_header {
        Ok(header) => {
            result.commit_type = Some(header.commit_type);
            result.scope = Some(header.scope.to_owned());
            result.breaking = header.breaking;
        }
        Err(HeaderError::Format) => result.push_error(
            CommitMessageViolationCode::SubjectFormat,
            Some(1),
            "subject must match type(scope)!: imperative summary with an allowed type and lowercase kebab-case scope",
        ),
        Err(HeaderError::SummaryCase) => result.push_error(
            CommitMessageViolationCode::SummaryCase,
            Some(1),
            "commit summary must begin with a lowercase ASCII letter",
        ),
    }

    let lines: Vec<&str> = content.split('\n').collect();
    if lines.get(1).is_some_and(|line| !line.is_empty()) {
        result.push_error(
            CommitMessageViolationCode::MissingSeparator,
            Some(2),
            "subject must be followed by a blank line before body or trailers",
        );
    }

    let trailer_start = find_trailer_start(&lines);
    if let Some(start) = trailer_start {
        if start > 0 && !lines[start - 1].is_empty() {
            result.push_error(
                CommitMessageViolationCode::MissingSeparator,
                line_number(start),
                "trailers must be separated from the body by a blank line",
            );
        }
        for (index, line) in lines.iter().enumerate().skip(start) {
            parse_trailer(line, index, &mut result);
        }
    }
    reject_misplaced_trailers(&lines, trailer_start, &mut result);

    validate_trailer_contracts(&lines, trailer_start, parsed_header.ok(), &mut result);
    result.valid = result.errors.is_empty();
    result
}

fn oversized_message_result() -> CommitMessageValidationResult {
    CommitMessageValidationResult {
        valid: false,
        subject: String::new(),
        commit_type: None,
        scope: None,
        breaking: false,
        trailers: Vec::new(),
        errors: vec![CommitMessageViolation {
            code: CommitMessageViolationCode::MessageTooLarge,
            line: None,
            message: format!(
                "commit message exceeds the {MAX_COMMIT_MESSAGE_BYTES}-byte validation limit"
            ),
        }],
    }
}

#[derive(Debug, Clone, Copy)]
enum HeaderError {
    Format,
    SummaryCase,
}

fn parse_header(subject: &str) -> Result<ParsedHeader<'_>, HeaderError> {
    let (prefix, summary) = subject.split_once(": ").ok_or(HeaderError::Format)?;
    if summary.is_empty() {
        return Err(HeaderError::Format);
    }
    if !summary
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_lowercase())
    {
        return Err(HeaderError::SummaryCase);
    }

    let (prefix, breaking) = prefix
        .strip_suffix('!')
        .map_or((prefix, false), |prefix| (prefix, true));
    let (commit_type, scope) = prefix.split_once('(').ok_or(HeaderError::Format)?;
    let scope = scope.strip_suffix(')').ok_or(HeaderError::Format)?;
    if commit_type.contains(['(', ')']) || scope.contains(['(', ')']) || !valid_scope(scope) {
        return Err(HeaderError::Format);
    }

    Ok(ParsedHeader {
        commit_type: parse_commit_type(commit_type).ok_or(HeaderError::Format)?,
        scope,
        breaking,
    })
}

fn parse_commit_type(value: &str) -> Option<CommitType> {
    match value {
        "feat" => Some(CommitType::Feat),
        "fix" => Some(CommitType::Fix),
        "refactor" => Some(CommitType::Refactor),
        "perf" => Some(CommitType::Perf),
        "test" => Some(CommitType::Test),
        "docs" => Some(CommitType::Docs),
        "build" => Some(CommitType::Build),
        "ci" => Some(CommitType::Ci),
        "chore" => Some(CommitType::Chore),
        "revert" => Some(CommitType::Revert),
        _ => None,
    }
}

fn valid_scope(scope: &str) -> bool {
    !scope.is_empty()
        && scope.split('-').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        })
}

fn find_trailer_start(lines: &[&str]) -> Option<usize> {
    let last = lines.iter().rposition(|line| !line.is_empty())?;
    if last == 0 || !trailer_candidate(lines[last]) {
        return None;
    }

    let mut start = last;
    while start > 1 && trailer_candidate(lines[start - 1]) {
        start -= 1;
    }
    Some(start)
}

fn trailer_candidate(line: &str) -> bool {
    let Some((token, value)) = line.split_once(':') else {
        return false;
    };
    if value.starts_with("//") {
        return false;
    }
    let token = token.trim();
    token == "BREAKING CHANGE"
        || (!token.is_empty()
            && token.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
            }))
}

fn reject_misplaced_trailers(
    lines: &[&str],
    trailer_start: Option<usize>,
    result: &mut CommitMessageValidationResult,
) {
    for (index, line) in lines.iter().enumerate().skip(1) {
        let in_final_block = trailer_start.is_some_and(|start| index >= start);
        if trailer_candidate(line) && !in_final_block {
            result.push_error(
                CommitMessageViolationCode::TrailerPlacement,
                line_number(index),
                "trailer-like lines must form one contiguous block at the end of the message",
            );
        }
    }
}

fn parse_trailer(line: &str, index: usize, result: &mut CommitMessageValidationResult) {
    let Some((token, value)) = line.split_once(": ") else {
        result.push_error(
            CommitMessageViolationCode::TrailerFormat,
            line_number(index),
            "trailers must use the exact 'Token: value' form",
        );
        return;
    };
    if token.trim() != token {
        result.push_error(
            CommitMessageViolationCode::TrailerFormat,
            line_number(index),
            "trailer tokens must not contain surrounding whitespace",
        );
        return;
    }
    let Some(kind) = parse_trailer_kind(token) else {
        result.push_error(
            CommitMessageViolationCode::TrailerNotAllowed,
            line_number(index),
            format!("trailer token '{token}' is not allowed"),
        );
        return;
    };
    if value.trim().is_empty() {
        result.push_error(
            CommitMessageViolationCode::TrailerValueEmpty,
            line_number(index),
            format!("trailer token '{token}' requires a value"),
        );
        return;
    }
    result.trailers.push(CommitMessageTrailer {
        kind,
        value: value.to_owned(),
        line: u32::try_from(index + 1).unwrap_or(u32::MAX),
    });
}

fn parse_trailer_kind(token: &str) -> Option<CommitTrailerKind> {
    match token {
        "BREAKING-CHANGE" => Some(CommitTrailerKind::BreakingChange),
        "Refs" => Some(CommitTrailerKind::Refs),
        "Closes" => Some(CommitTrailerKind::Closes),
        "Reverts" => Some(CommitTrailerKind::Reverts),
        "Co-authored-by" => Some(CommitTrailerKind::CoAuthoredBy),
        "Signed-off-by" => Some(CommitTrailerKind::SignedOffBy),
        "Reviewed-by" => Some(CommitTrailerKind::ReviewedBy),
        _ => None,
    }
}

fn validate_trailer_contracts(
    lines: &[&str],
    trailer_start: Option<usize>,
    header: Option<ParsedHeader<'_>>,
    result: &mut CommitMessageValidationResult,
) {
    let breaking_count = result
        .trailers
        .iter()
        .filter(|trailer| trailer.kind == CommitTrailerKind::BreakingChange)
        .count();
    let reverts: Vec<(String, u32)> = result
        .trailers
        .iter()
        .filter(|trailer| trailer.kind == CommitTrailerKind::Reverts)
        .map(|trailer| (trailer.value.clone(), trailer.line))
        .collect();

    if breaking_count > 1 {
        result.push_error(
            CommitMessageViolationCode::DuplicateTrailer,
            None,
            "BREAKING-CHANGE may appear only once",
        );
    }
    if reverts.len() > 1 {
        result.push_error(
            CommitMessageViolationCode::DuplicateTrailer,
            None,
            "Reverts may appear only once",
        );
    }

    let Some(header) = header else {
        return;
    };
    if header.breaking != (breaking_count == 1) {
        result.push_error(
            CommitMessageViolationCode::BreakingChangeMismatch,
            Some(1),
            "the subject '!' and one BREAKING-CHANGE trailer must appear together",
        );
    }

    if header.commit_type == CommitType::Revert {
        if !body_present(lines, trailer_start) {
            result.push_error(
                CommitMessageViolationCode::RevertBodyMissing,
                None,
                "revert commits require a body explaining why",
            );
        }
        if reverts.is_empty() {
            result.push_error(
                CommitMessageViolationCode::RevertsMissing,
                None,
                "revert commits require one Reverts trailer",
            );
        }
        for (value, line) in reverts {
            if !full_object_id(&value) {
                result.push_error(
                    CommitMessageViolationCode::RevertsInvalidObjectId,
                    Some(line),
                    "Reverts must contain one full 40- or 64-character hexadecimal object ID",
                );
            }
        }
    } else if !reverts.is_empty() {
        result.push_error(
            CommitMessageViolationCode::RevertsForbidden,
            Some(reverts[0].1),
            "Reverts is allowed only on a revert commit",
        );
    }
}

fn body_present(lines: &[&str], trailer_start: Option<usize>) -> bool {
    let end = trailer_start
        .and_then(|start| start.checked_sub(1))
        .unwrap_or(lines.len());
    lines
        .get(2..end)
        .is_some_and(|body| body.iter().any(|line| !line.trim().is_empty()))
}

fn full_object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn line_number(index: usize) -> Option<u32> {
    u32::try_from(index + 1).ok()
}

impl CommitMessageValidationResult {
    fn push_error(
        &mut self,
        code: CommitMessageViolationCode,
        line: Option<u32>,
        message: impl Into<String>,
    ) {
        if self.errors.len() >= MAX_COMMIT_MESSAGE_DIAGNOSTICS {
            return;
        }
        self.errors.push(CommitMessageViolation {
            code,
            line,
            message: message.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordination::read_output::CompactRead as _;

    fn error_codes(message: &str) -> Vec<CommitMessageViolationCode> {
        validate_commit_message(message)
            .errors
            .into_iter()
            .map(|error| error.code)
            .collect()
    }

    #[test]
    fn commit_validation_is_one_line_safe_result() {
        let valid = validate_commit_message("feat(reads): make diagnostics concise").compact();
        assert_eq!(valid, "valid\n");

        let invalid = validate_commit_message("fix(reads): Invalid.\nbody").compact();
        assert!(invalid.starts_with("invalid\n"));
        assert!(
            !invalid.contains("fix(reads)"),
            "must not echo submitted input"
        );
        assert!(
            !invalid.contains('\t'),
            "diagnostics use space-delimited rows"
        );
        for line in invalid.lines().skip(1) {
            let mut fields = line.splitn(3, ' ');
            assert!(fields.next().is_some_and(|code| !code.is_empty()));
            assert!(fields.next().is_some_and(|line| {
                line == "-" || line.bytes().all(|byte| byte.is_ascii_digit())
            }));
            let message = fields.next().expect("escaped diagnostic message");
            assert!(message.starts_with('"') && message.ends_with('"'));
            assert!(!message.contains('\n'));
            let _: String = serde_json::from_str(message).expect("one JSON string");
        }

        let many_trailers = (0..200)
            .map(|index| format!("Unknown{index}: value"))
            .collect::<Vec<_>>()
            .join("\n");
        let bounded =
            validate_commit_message(&format!("fix(reads): bound diagnostics\n\n{many_trailers}"));
        assert_eq!(bounded.errors.len(), MAX_COMMIT_MESSAGE_DIAGNOSTICS);
    }

    #[test]
    fn accepts_normal_and_breaking_messages() {
        let normal = validate_commit_message("fix(parser): reject empty selector");
        assert!(normal.valid);
        assert_eq!(normal.commit_type, Some(CommitType::Fix));
        assert_eq!(normal.scope.as_deref(), Some("parser"));
        assert!(!normal.breaking);

        let breaking = validate_commit_message(
            "feat(api)!: remove legacy parser\n\nUse Parser::new instead.\n\nBREAKING-CHANGE: migrate callers to Parser::new\nRefs: #42\n",
        );
        assert!(breaking.valid, "{:?}", breaking.errors);
        assert!(breaking.breaking);
        assert_eq!(breaking.trailers.len(), 2);

        let body_url = validate_commit_message(
            "docs(api): document parser entry point\n\nSee https://example.com/parser",
        );
        assert!(body_url.valid, "{:?}", body_url.errors);
    }

    #[test]
    fn rejects_malformed_subjects() {
        assert!(error_codes("").contains(&CommitMessageViolationCode::EmptyMessage));
        assert!(
            error_codes("style(parser): fix spacing")
                .contains(&CommitMessageViolationCode::SubjectFormat)
        );
        assert!(
            error_codes("fix(Parser): reject empty selector")
                .contains(&CommitMessageViolationCode::SubjectFormat)
        );
        assert!(
            error_codes("fix(parser): Reject empty selector")
                .contains(&CommitMessageViolationCode::SummaryCase)
        );
        assert!(
            error_codes("fix(parser): reject empty selector.")
                .contains(&CommitMessageViolationCode::SummaryTrailingPeriod)
        );
        assert!(
            error_codes("fix(parser): reject empty selector\nbody")
                .contains(&CommitMessageViolationCode::MissingSeparator)
        );
    }

    #[test]
    fn rejects_unknown_and_malformed_trailers() {
        let unknown = error_codes("fix(parser): reject empty selector\n\nPriority: high");
        assert!(unknown.contains(&CommitMessageViolationCode::TrailerNotAllowed));
        let underscore = error_codes("fix(parser): reject empty selector\n\nPriority_Status: high");
        assert!(underscore.contains(&CommitMessageViolationCode::TrailerNotAllowed));
        let conventional_alias =
            error_codes("fix(parser): reject empty selector\n\nBREAKING CHANGE: migrate callers");
        assert!(conventional_alias.contains(&CommitMessageViolationCode::TrailerNotAllowed));

        let malformed = error_codes("fix(parser): reject empty selector\n\nRefs:#42");
        assert!(malformed.contains(&CommitMessageViolationCode::TrailerFormat));
        let malformed_unknown = error_codes("fix(parser): reject empty selector\n\nPriority:high");
        assert!(malformed_unknown.contains(&CommitMessageViolationCode::TrailerFormat));
        let padded_reverts = error_codes(&format!(
            "fix(parser): reject empty selector\n\nReverts : {}",
            "a".repeat(40)
        ));
        assert!(padded_reverts.contains(&CommitMessageViolationCode::TrailerFormat));
        let padded_unknown = error_codes("fix(parser): reject empty selector\n\nPriority : high");
        assert!(padded_unknown.contains(&CommitMessageViolationCode::TrailerFormat));

        let missing_separator =
            error_codes("fix(parser): reject empty selector\n\nReason for change.\nRefs: #42");
        assert!(missing_separator.contains(&CommitMessageViolationCode::MissingSeparator));

        let misplaced_reverts = error_codes(
            "fix(parser): reject malformed footer\n\nReverts: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nMore context",
        );
        assert!(misplaced_reverts.contains(&CommitMessageViolationCode::TrailerPlacement));
        let misplaced_breaking = error_codes(
            "fix(parser): reject malformed footer\n\nBREAKING-CHANGE: migrate callers\nMore context",
        );
        assert!(misplaced_breaking.contains(&CommitMessageViolationCode::TrailerPlacement));
    }

    #[test]
    fn enforces_breaking_change_pairing() {
        let missing_trailer = error_codes("feat(api)!: remove legacy parser");
        assert!(missing_trailer.contains(&CommitMessageViolationCode::BreakingChangeMismatch));

        let missing_marker =
            error_codes("feat(api): remove legacy parser\n\nBREAKING-CHANGE: migrate callers");
        assert!(missing_marker.contains(&CommitMessageViolationCode::BreakingChangeMismatch));

        let duplicate = error_codes(
            "feat(api)!: remove legacy parser\n\nBREAKING-CHANGE: migrate callers\nBREAKING-CHANGE: remove fallback",
        );
        assert!(duplicate.contains(&CommitMessageViolationCode::DuplicateTrailer));
        assert!(duplicate.contains(&CommitMessageViolationCode::BreakingChangeMismatch));
    }

    #[test]
    fn enforces_revert_contract() {
        let sha = "a".repeat(40);
        let valid = validate_commit_message(&format!(
            "revert(parser): restore legacy parser\n\nThe replacement regressed nested selectors.\n\nReverts: {sha}"
        ));
        assert!(valid.valid, "{:?}", valid.errors);
        let sha256 = "b".repeat(64);
        let valid_sha256 = validate_commit_message(&format!(
            "revert(parser): restore legacy parser\n\nThe replacement regressed nested selectors.\n\nReverts: {sha256}"
        ));
        assert!(valid_sha256.valid, "{:?}", valid_sha256.errors);

        let incomplete = error_codes("revert(parser): restore legacy parser");
        assert!(incomplete.contains(&CommitMessageViolationCode::RevertBodyMissing));
        assert!(incomplete.contains(&CommitMessageViolationCode::RevertsMissing));

        let invalid_sha = error_codes(
            "revert(parser): restore legacy parser\n\nThe replacement regressed selectors.\n\nReverts: abc123",
        );
        assert!(invalid_sha.contains(&CommitMessageViolationCode::RevertsInvalidObjectId));

        let forbidden = error_codes(&format!(
            "fix(parser): restore legacy parser\n\nReverts: {sha}"
        ));
        assert!(forbidden.contains(&CommitMessageViolationCode::RevertsForbidden));
    }

    #[test]
    fn rejects_crlf_and_oversized_messages() {
        assert!(
            error_codes("fix(parser): reject empty selector\r\n")
                .contains(&CommitMessageViolationCode::CarriageReturn)
        );
        let oversized = format!(
            "fix(parser): reject empty selector\n\n{}",
            "x".repeat(65_536)
        );
        assert!(error_codes(&oversized).contains(&CommitMessageViolationCode::MessageTooLarge));
    }

    #[test]
    fn serializes_stable_machine_error_codes() {
        let result = validate_commit_message("feat(api)!: remove legacy parser");
        let value = serde_json::to_value(result).expect("serialize validation result");
        assert_eq!(value["valid"], false);
        assert_eq!(value["commit_type"], "feat");
        assert_eq!(value["errors"][0]["code"], "breaking_change_mismatch");
    }
}
