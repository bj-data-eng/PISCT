//! PISCT commit message syntax validation without repository or runtime context.
//!
//! Validation preserves authored input and reports syntax only. It does not
//! determine whether a summary is imperative, an object ID exists, or an issue
//! reference resolves. Results are output-only and can be inspected through
//! immutable getters.
//!
//! ```
//! let result = pisct_commit::validate_commit_message("fix(parser): reject empty input");
//! assert!(result.is_valid());
//! assert_eq!(result.scope(), Some("parser"));
//! ```
//!
//! Callers cannot mutate validated output:
//!
//! ```compile_fail
//! let mut result = pisct_commit::validate_commit_message("fix(parser): reject empty input");
//! result.errors.clear();
//! ```

#![forbid(unsafe_code)]

/// Inclusive limit on the complete authored message, including final newlines.
pub const MAX_COMMIT_MESSAGE_BYTES: usize = 65_536;
/// Inclusive limit measured in Unicode scalar values, not UTF-8 bytes.
pub const MAX_SUBJECT_CHARACTERS: usize = 72;
/// Maximum number of diagnostics retained in validation order.
pub const MAX_COMMIT_MESSAGE_DIAGNOSTICS: usize = 64;

/// An immutable syntax-validation report, produced only by this crate.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct CommitMessageValidationResult {
    subject: String,
    commit_type: Option<CommitType>,
    scope: Option<String>,
    breaking: bool,
    trailers: Vec<CommitMessageTrailer>,
    errors: Vec<CommitMessageViolation>,
}

impl CommitMessageValidationResult {
    /// Whether validation produced no violations.
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    /// The authored first line, or an empty string for oversized input.
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// The parsed type, absent when the subject could not be parsed.
    pub const fn commit_type(&self) -> Option<CommitType> {
        self.commit_type
    }

    /// The parsed scope, absent when the subject could not be parsed.
    pub fn scope(&self) -> Option<&str> {
        self.scope.as_deref()
    }

    /// Whether a successfully parsed subject contains the breaking marker.
    pub const fn breaking(&self) -> bool {
        self.breaking
    }

    /// Successfully parsed trailers, in authored order, even for invalid input.
    pub fn trailers(&self) -> &[CommitMessageTrailer] {
        &self.trailers
    }

    /// Violations in validation order, capped at the diagnostic limit.
    pub fn errors(&self) -> &[CommitMessageViolation] {
        &self.errors
    }

    fn push_error(&mut self, code: CommitMessageViolationCode, line: Option<usize>) {
        if self.errors.len() < MAX_COMMIT_MESSAGE_DIAGNOSTICS {
            self.errors.push(CommitMessageViolation { code, line });
        }
    }
}

/// The permitted PISCT commit types. Future releases may add variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// A parsed trailer with its authored value and source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitMessageTrailer {
    kind: CommitTrailerKind,
    value: String,
    line: usize,
}

impl CommitMessageTrailer {
    pub const fn kind(&self) -> CommitTrailerKind {
        self.kind
    }

    /// Authored value after the exact `: ` separator, without trimming.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// One-based source line.
    pub const fn line(&self) -> usize {
        self.line
    }
}

/// The permitted trailer kinds. Future releases may add variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// An output-only diagnostic whose prose contains no authored input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommitMessageViolation {
    code: CommitMessageViolationCode,
    line: Option<usize>,
}

impl CommitMessageViolation {
    pub const fn code(&self) -> CommitMessageViolationCode {
        self.code
    }

    /// One-based source line, or `None` for a message-wide violation.
    pub const fn line(&self) -> Option<usize> {
        self.line
    }

    /// Fixed, single-line ASCII prose selected by the typed diagnostic code.
    pub const fn message(&self) -> &'static str {
        self.code.message()
    }
}

/// Stable diagnostic identifiers. Future releases may add variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    const fn message(self) -> &'static str {
        match self {
            Self::EmptyMessage => "commit message must contain a subject",
            Self::MessageTooLarge => "commit message exceeds the 65536-byte validation limit",
            Self::CarriageReturn => "commit messages must use LF line endings",
            Self::SubjectFormat => {
                "subject must match type(scope)!: imperative summary with an allowed type and lowercase kebab-case scope"
            }
            Self::SubjectTooLong => "commit subject must not exceed 72 characters",
            Self::SummaryCase => "commit summary must begin with a lowercase ASCII letter",
            Self::SummaryTrailingPeriod => "commit summary must not end with a period",
            Self::MissingSeparator => {
                "body and trailers must be separated from preceding content by a blank line"
            }
            Self::TrailerFormat => {
                "trailers must use the exact 'Token: value' form without surrounding token whitespace"
            }
            Self::TrailerNotAllowed => "trailer token is not allowed",
            Self::TrailerPlacement => {
                "trailer-like lines must form one contiguous block at the end of the message"
            }
            Self::TrailerValueEmpty => "trailer requires a nonempty value",
            Self::DuplicateTrailer => "BREAKING-CHANGE and Reverts may each appear only once",
            Self::BreakingChangeMismatch => {
                "the subject '!' and one BREAKING-CHANGE trailer must appear together"
            }
            Self::RevertBodyMissing => "revert commits require a body explaining why",
            Self::RevertsMissing => "revert commits require one Reverts trailer",
            Self::RevertsForbidden => "Reverts is allowed only on a revert commit",
            Self::RevertsInvalidObjectId => {
                "Reverts must contain one full 40- or 64-character hexadecimal object ID"
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ParsedHeader<'a> {
    commit_type: CommitType,
    scope: &'a str,
    breaking: bool,
}

/// Validate authored UTF-8 bytes, rejecting oversized input before decoding.
///
/// This order also supports bounded file readers whose final byte may be part
/// of a truncated UTF-8 sequence beyond the size limit.
///
/// # Errors
/// Returns the UTF-8 decoding error for malformed input within the byte limit.
pub fn validate_commit_message_bytes(
    message: &[u8],
) -> Result<CommitMessageValidationResult, std::str::Utf8Error> {
    if message.len() > MAX_COMMIT_MESSAGE_BYTES {
        return Ok(oversized_message_result());
    }
    std::str::from_utf8(message).map(validate_commit_message)
}

/// Validate PISCT subject, body separation, trailer, and revert syntax.
///
/// Final LF bytes are accepted and count toward the input limit. No authored
/// bytes are rewritten. Invalid input returns a report, not a panic.
pub fn validate_commit_message(message: &str) -> CommitMessageValidationResult {
    if message.len() > MAX_COMMIT_MESSAGE_BYTES {
        return oversized_message_result();
    }

    let content = message.trim_end_matches('\n');
    let subject = content.split('\n').next().unwrap_or_default();
    let mut result = CommitMessageValidationResult {
        subject: subject.to_owned(),
        commit_type: None,
        scope: None,
        breaking: false,
        trailers: Vec::new(),
        errors: Vec::new(),
    };
    if content.is_empty() {
        result.push_error(CommitMessageViolationCode::EmptyMessage, Some(1));
        return result;
    }
    if let Some(index) = message.split('\n').position(|line| line.contains('\r')) {
        result.push_error(CommitMessageViolationCode::CarriageReturn, Some(index + 1));
    }
    if subject.chars().count() > MAX_SUBJECT_CHARACTERS {
        result.push_error(CommitMessageViolationCode::SubjectTooLong, Some(1));
    }
    if subject.ends_with('.') {
        result.push_error(CommitMessageViolationCode::SummaryTrailingPeriod, Some(1));
    }

    let parsed_header = parse_header(subject);
    match parsed_header {
        Ok(header) => {
            result.commit_type = Some(header.commit_type);
            result.scope = Some(header.scope.to_owned());
            result.breaking = header.breaking;
        }
        Err(HeaderError::Format) => {
            result.push_error(CommitMessageViolationCode::SubjectFormat, Some(1));
        }
        Err(HeaderError::SummaryCase) => {
            result.push_error(CommitMessageViolationCode::SummaryCase, Some(1));
        }
    }

    let lines: Vec<&str> = content.split('\n').collect();
    if lines.get(1).is_some_and(|line| !line.is_empty()) {
        result.push_error(CommitMessageViolationCode::MissingSeparator, Some(2));
    }
    let trailer_start = find_trailer_start(&lines);
    if let Some(start) = trailer_start {
        if start > 0 && !lines[start - 1].is_empty() {
            result.push_error(
                CommitMessageViolationCode::MissingSeparator,
                Some(start + 1),
            );
        }
        for (index, line) in lines.iter().enumerate().skip(start) {
            parse_trailer(line, index, &mut result);
        }
    }
    reject_misplaced_trailers(&lines, trailer_start, &mut result);
    validate_trailer_contracts(&lines, trailer_start, parsed_header.ok(), &mut result);
    result
}

fn oversized_message_result() -> CommitMessageValidationResult {
    CommitMessageValidationResult {
        subject: String::new(),
        commit_type: None,
        scope: None,
        breaking: false,
        trailers: Vec::new(),
        errors: vec![CommitMessageViolation {
            code: CommitMessageViolationCode::MessageTooLarge,
            line: None,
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
                Some(index + 1),
            );
        }
    }
}

fn parse_trailer(line: &str, index: usize, result: &mut CommitMessageValidationResult) {
    let Some((token, value)) = line.split_once(": ") else {
        result.push_error(CommitMessageViolationCode::TrailerFormat, Some(index + 1));
        return;
    };
    if token.trim() != token {
        result.push_error(CommitMessageViolationCode::TrailerFormat, Some(index + 1));
        return;
    }
    let Some(kind) = parse_trailer_kind(token) else {
        result.push_error(
            CommitMessageViolationCode::TrailerNotAllowed,
            Some(index + 1),
        );
        return;
    };
    if value.trim().is_empty() {
        result.push_error(
            CommitMessageViolationCode::TrailerValueEmpty,
            Some(index + 1),
        );
        return;
    }
    result.trailers.push(CommitMessageTrailer {
        kind,
        value: value.to_owned(),
        line: index + 1,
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
    let reverts: Vec<(String, usize)> = result
        .trailers
        .iter()
        .filter(|trailer| trailer.kind == CommitTrailerKind::Reverts)
        .map(|trailer| (trailer.value.clone(), trailer.line))
        .collect();
    if breaking_count > 1 {
        result.push_error(CommitMessageViolationCode::DuplicateTrailer, None);
    }
    if reverts.len() > 1 {
        result.push_error(CommitMessageViolationCode::DuplicateTrailer, None);
    }
    let Some(header) = header else {
        return;
    };
    if header.breaking != (breaking_count == 1) {
        result.push_error(CommitMessageViolationCode::BreakingChangeMismatch, Some(1));
    }
    if header.commit_type == CommitType::Revert {
        if !body_present(lines, trailer_start) {
            result.push_error(CommitMessageViolationCode::RevertBodyMissing, None);
        }
        if reverts.is_empty() {
            result.push_error(CommitMessageViolationCode::RevertsMissing, None);
        }
        for (value, line) in reverts {
            if !full_object_id(&value) {
                result.push_error(
                    CommitMessageViolationCode::RevertsInvalidObjectId,
                    Some(line),
                );
            }
        }
    } else if let Some((_, line)) = reverts.first() {
        result.push_error(CommitMessageViolationCode::RevertsForbidden, Some(*line));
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

#[cfg(test)]
mod tests;
