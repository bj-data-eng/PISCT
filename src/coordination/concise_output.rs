use std::{fmt, io};

use serde::Serialize;
use serde_json::ser::{CharEscape, Formatter};

use super::{
    document::MAX_READ_SECTIONS,
    domain::{ContentDigest, SectionId},
    path::{HierarchyPath, RevisionPath},
    role::{
        DocumentReadInput, DocumentReadSelectionInput, DocumentSearchInput, GitEvidenceRequest,
    },
    search::{MAX_SEARCH_QUERY_BYTES, MAX_SEARCH_RESULTS},
    tool_registry::ToolName,
};

pub(super) const MAX_CONCISE_RESPONSE_BYTES: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ConciseOutputError {
    InvalidBudget,
    InvalidToken(&'static str),
    InvalidBodyRange,
    InvalidContinuationRequest { tool: ToolName, field: &'static str },
    Serialization(String),
    ResponseTooLarge,
}

impl fmt::Display for ConciseOutputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBudget => formatter.write_str("concise response byte budget is invalid"),
            Self::InvalidToken(kind) => write!(formatter, "invalid concise {kind} token"),
            Self::InvalidBodyRange => formatter.write_str("invalid concise body-frame range"),
            Self::InvalidContinuationRequest { tool, field } => {
                write!(
                    formatter,
                    "invalid {tool} continuation request field '{field}'"
                )
            }
            Self::Serialization(message) => {
                write!(formatter, "failed to serialize concise JSON: {message}")
            }
            Self::ResponseTooLarge => {
                formatter.write_str("concise response exceeds its byte budget")
            }
        }
    }
}

impl std::error::Error for ConciseOutputError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ResponseByteBudget(usize);

impl ResponseByteBudget {
    pub(super) fn new(limit: usize) -> Result<Self, ConciseOutputError> {
        if limit == 0 || limit > MAX_CONCISE_RESPONSE_BYTES {
            return Err(ConciseOutputError::InvalidBudget);
        }
        Ok(Self(limit))
    }

    pub(super) const fn maximum() -> Self {
        Self(MAX_CONCISE_RESPONSE_BYTES)
    }

    pub(super) const fn fits(self, bytes: usize) -> bool {
        bytes <= self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AsciiJsonString(String);

impl AsciiJsonString {
    pub(super) fn new(value: &str) -> Self {
        let encoded = ascii_json(value).expect("serializing a string cannot fail");
        debug_assert!(encoded.is_ascii());
        Self(encoded)
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AsciiJsonString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DigestToken(String);

impl DigestToken {
    pub(super) fn parse(authored: &str) -> Result<Self, ConciseOutputError> {
        let hex = authored
            .strip_prefix("sha256:")
            .ok_or(ConciseOutputError::InvalidToken("digest"))?;
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(ConciseOutputError::InvalidToken("digest"));
        }
        Ok(Self(authored.to_owned()))
    }

    pub(super) fn from_content(digest: &ContentDigest) -> Self {
        Self(digest.as_str().to_owned())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EnumToken(String);

impl EnumToken {
    pub(super) fn new(authored: &str, allowed: &[&str]) -> Result<Self, ConciseOutputError> {
        if !is_closed_ascii_token(authored) || !allowed.contains(&authored) {
            return Err(ConciseOutputError::InvalidToken("enum"));
        }
        Ok(Self(authored.to_owned()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SourceToken(String);

impl SourceToken {
    pub(super) fn revision(revision: &RevisionPath) -> Self {
        Self(revision.to_string())
    }

    pub(super) fn draft(
        path: &HierarchyPath,
        generation: u64,
        basis_digest: &DigestToken,
    ) -> Result<Self, ConciseOutputError> {
        if generation > i64::MAX as u64 {
            return Err(ConciseOutputError::InvalidToken("source"));
        }
        Ok(Self(format!(
            "draft:{path}/G{generation}@{}",
            basis_digest.as_str()
        )))
    }

    pub(super) fn parse(authored: &str) -> Result<Self, ConciseOutputError> {
        if let Some(draft) = authored.strip_prefix("draft:") {
            let (path, generation_and_digest) = draft
                .rsplit_once("/G")
                .ok_or(ConciseOutputError::InvalidToken("source"))?;
            let (generation, digest) = generation_and_digest
                .split_once('@')
                .ok_or(ConciseOutputError::InvalidToken("source"))?;
            let generation = parse_canonical_u64(generation)
                .filter(|value| *value <= i64::MAX as u64)
                .ok_or(ConciseOutputError::InvalidToken("source"))?;
            return Self::draft(
                &HierarchyPath::parse(path)
                    .map_err(|_| ConciseOutputError::InvalidToken("source"))?,
                generation,
                &DigestToken::parse(digest)?,
            );
        }
        RevisionPath::parse(authored)
            .map(|revision| Self::revision(&revision))
            .map_err(|_| ConciseOutputError::InvalidToken("source"))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LocatorToken(String);

impl LocatorToken {
    pub(super) fn outline() -> Self {
        Self("outline".into())
    }

    pub(super) fn section(section_id: &SectionId) -> Self {
        Self(section_id.to_string())
    }

    pub(super) fn parse(authored: &str) -> Result<Self, ConciseOutputError> {
        if authored == "outline" {
            return Ok(Self::outline());
        }
        SectionId::parse(authored)
            .map(|section_id| Self::section(&section_id))
            .map_err(|_| ConciseOutputError::InvalidToken("section_id"))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LocatorToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone)]
pub(super) struct ContinuationRequest<'a>(ContinuationRequestKind<'a>);

#[derive(Debug, Clone)]
enum ContinuationRequestKind<'a> {
    DocumentRead(&'a DocumentReadInput),
    DocumentSearch(&'a DocumentSearchInput),
    GitEvidence(&'a GitEvidenceRequest),
}

impl<'a> ContinuationRequest<'a> {
    pub(super) fn document_read(
        request: &'a DocumentReadInput,
    ) -> Result<Self, ConciseOutputError> {
        let tool = ToolName::DocumentRead;
        let valid_source = |source: &super::role::DocumentSourceInput| match source {
            super::role::DocumentSourceInput::Revision { revision_path } => {
                RevisionPath::parse(revision_path).is_ok()
            }
            super::role::DocumentSourceInput::Draft {
                path,
                generation,
                basis_digest,
            } => {
                HierarchyPath::parse(path).is_ok()
                    && *generation <= i64::MAX as u64
                    && DigestToken::parse(basis_digest).is_ok()
            }
        };
        let selection_valid = match &request.selection {
            DocumentReadSelectionInput::Outline { source } => valid_source(source),
            DocumentReadSelectionInput::Sections { items } => {
                !items.is_empty()
                    && items.len() <= MAX_READ_SECTIONS
                    && items.iter().all(|item| {
                        valid_source(&item.source)
                            && LocatorToken::parse(&item.locator).is_ok()
                            && item.locator != "outline"
                    })
            }
        };
        if !selection_valid {
            return Err(invalid_continuation(tool, "selection"));
        }
        if request
            .limit
            .is_some_and(|limit| limit == 0 || limit as usize > MAX_READ_SECTIONS)
        {
            return Err(invalid_continuation(tool, "limit"));
        }
        Ok(Self(ContinuationRequestKind::DocumentRead(request)))
    }

    pub(super) fn document_search(
        request: &'a DocumentSearchInput,
    ) -> Result<Self, ConciseOutputError> {
        let tool = ToolName::DocumentSearch;
        if HierarchyPath::parse(&request.scope).is_err() {
            return Err(invalid_continuation(tool, "scope"));
        }
        let super::role::DocumentSearchQueryInput::Literal { value } = &request.query;
        if value.is_empty() || value.trim() != value || value.len() > MAX_SEARCH_QUERY_BYTES {
            return Err(invalid_continuation(tool, "query"));
        }
        if request.fields.is_empty() {
            return Err(invalid_continuation(tool, "fields"));
        }
        if request
            .limit
            .is_some_and(|limit| limit == 0 || limit as usize > MAX_SEARCH_RESULTS)
        {
            return Err(invalid_continuation(tool, "limit"));
        }
        Ok(Self(ContinuationRequestKind::DocumentSearch(request)))
    }

    pub(super) fn git_evidence(
        request: &'a GitEvidenceRequest,
    ) -> Result<Self, ConciseOutputError> {
        let tool = ToolName::GitEvidence;
        if HierarchyPath::parse(&request.path).is_err() {
            return Err(invalid_continuation(tool, "path"));
        }
        if request.limit.is_some_and(|limit| limit == 0 || limit > 128) {
            return Err(invalid_continuation(tool, "limit"));
        }
        if let Some(continuation) = &request.continuation
            && (DigestToken::parse(&continuation.snapshot_digest).is_err()
                || continuation.span_ids.len() > 128
                || continuation.next_commit_index > 512)
        {
            return Err(invalid_continuation(tool, "continuation"));
        }
        Ok(Self(ContinuationRequestKind::GitEvidence(request)))
    }

    const fn tool(&self) -> ToolName {
        match self.0 {
            ContinuationRequestKind::DocumentRead(_) => ToolName::DocumentRead,
            ContinuationRequestKind::DocumentSearch(_) => ToolName::DocumentSearch,
            ContinuationRequestKind::GitEvidence(_) => ToolName::GitEvidence,
        }
    }

    fn canonical_json(&self) -> Result<String, ConciseOutputError> {
        match self.0 {
            ContinuationRequestKind::DocumentRead(request) => ascii_json(request),
            ContinuationRequestKind::DocumentSearch(request) => ascii_json(request),
            ContinuationRequestKind::GitEvidence(request) => ascii_json(request),
        }
    }
}

const fn invalid_continuation(tool: ToolName, field: &'static str) -> ConciseOutputError {
    ConciseOutputError::InvalidContinuationRequest { tool, field }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ContinuationLine(String);

impl ContinuationLine {
    pub(super) fn new(
        request: &ContinuationRequest<'_>,
        budget: ResponseByteBudget,
    ) -> Result<Self, ConciseOutputError> {
        let tool = request.tool();
        let request = request.canonical_json()?;
        let line = format!("--next {tool} {request}\n");
        if !line.is_ascii() || line[..line.len() - 1].contains('\n') {
            return Err(ConciseOutputError::InvalidToken("continuation"));
        }
        if !budget.fits(line.len()) {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
        Ok(Self(line))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    pub(super) fn for_serializable(
        tool: &str,
        request: &(impl Serialize + ?Sized),
        budget: ResponseByteBudget,
    ) -> Result<Self, ConciseOutputError> {
        if !is_closed_ascii_token(tool) {
            return Err(ConciseOutputError::InvalidToken("tool"));
        }
        let request = ascii_json(request)?;
        let line = format!("--next {tool} {request}\n");
        if !line.is_ascii() || line[..line.len() - 1].contains('\n') {
            return Err(ConciseOutputError::InvalidToken("continuation"));
        }
        if !budget.fits(line.len()) {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
        Ok(Self(line))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RetryLine(String);

impl RetryLine {
    pub(super) fn for_serializable(
        tool: &str,
        request: &(impl Serialize + ?Sized),
        budget: ResponseByteBudget,
    ) -> Result<Self, ConciseOutputError> {
        if !is_closed_ascii_token(tool) {
            return Err(ConciseOutputError::InvalidToken("tool"));
        }
        let request = ascii_json(request)?;
        let line = format!("--retry {tool} {request}\n");
        if !line.is_ascii() || line[..line.len() - 1].contains('\n') {
            return Err(ConciseOutputError::InvalidToken("retry"));
        }
        if !budget.fits(line.len()) {
            return Err(ConciseOutputError::ResponseTooLarge);
        }
        Ok(Self(line))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BodyFrame(String);

impl BodyFrame {
    pub(super) fn new(
        source: &SourceToken,
        locator: &LocatorToken,
        heading: &str,
        body: &str,
        start: usize,
        end: usize,
    ) -> Result<Self, ConciseOutputError> {
        let selected = body
            .get(start..end)
            .ok_or(ConciseOutputError::InvalidBodyRange)?;
        if start == end && !body.is_empty() {
            return Err(ConciseOutputError::InvalidBodyRange);
        }
        let heading = AsciiJsonString::new(heading);
        Ok(Self(format!(
            "@@ {source} {locator} {start}..{end}/{} {heading}\n{selected}\n",
            body.len()
        )))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConciseOutputBuilder {
    budget: ResponseByteBudget,
    rows_and_frames: String,
    continuation: Option<ContinuationLine>,
}

impl ConciseOutputBuilder {
    pub(super) const fn new(budget: ResponseByteBudget) -> Self {
        Self {
            budget,
            rows_and_frames: String::new(),
            continuation: None,
        }
    }

    pub(super) fn try_push(
        &mut self,
        complete_row_or_frame: &str,
        continuation_after: Option<ContinuationLine>,
    ) -> Result<bool, ConciseOutputError> {
        let retained_bytes = self
            .rows_and_frames
            .len()
            .checked_add(complete_row_or_frame.len())
            .and_then(|bytes| {
                bytes.checked_add(
                    continuation_after
                        .as_ref()
                        .map_or(0, |continuation| continuation.as_str().len()),
                )
            })
            .ok_or(ConciseOutputError::ResponseTooLarge)?;
        if !self.budget.fits(retained_bytes) {
            if self.rows_and_frames.is_empty() {
                return Err(ConciseOutputError::ResponseTooLarge);
            }
            return Ok(false);
        }
        self.rows_and_frames.push_str(complete_row_or_frame);
        self.continuation = continuation_after;
        Ok(true)
    }

    pub(super) fn finish(mut self) -> String {
        if let Some(continuation) = self.continuation {
            self.rows_and_frames.push_str(continuation.as_str());
        }
        self.rows_and_frames
    }
}

pub(super) fn ascii_json(value: &(impl Serialize + ?Sized)) -> Result<String, ConciseOutputError> {
    let mut bytes = Vec::new();
    value
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut bytes,
            AsciiJsonFormatter,
        ))
        .map_err(|error| ConciseOutputError::Serialization(error.to_string()))?;
    String::from_utf8(bytes).map_err(|error| ConciseOutputError::Serialization(error.to_string()))
}

#[derive(Debug, Clone, Copy)]
struct AsciiJsonFormatter;

impl Formatter for AsciiJsonFormatter {
    fn write_string_fragment<W>(&mut self, writer: &mut W, fragment: &str) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        for character in fragment.chars() {
            if character.is_ascii() {
                writer.write_all(&[character as u8])?;
            } else {
                write_json_unicode_escape(writer, character)?;
            }
        }
        Ok(())
    }

    fn write_char_escape<W>(&mut self, writer: &mut W, escape: CharEscape) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        match escape {
            CharEscape::Quote => writer.write_all(br#"\""#),
            CharEscape::ReverseSolidus => writer.write_all(br"\\"),
            CharEscape::Solidus => writer.write_all(br"\/"),
            CharEscape::Backspace => writer.write_all(br"\b"),
            CharEscape::FormFeed => writer.write_all(br"\f"),
            CharEscape::LineFeed => writer.write_all(br"\n"),
            CharEscape::CarriageReturn => writer.write_all(br"\r"),
            CharEscape::Tab => writer.write_all(br"\t"),
            CharEscape::AsciiControl(byte) => write!(writer, "\\u{byte:04X}"),
        }
    }
}

fn write_json_unicode_escape<W>(writer: &mut W, character: char) -> io::Result<()>
where
    W: ?Sized + io::Write,
{
    let scalar = u32::from(character);
    if scalar <= 0xFFFF {
        return write!(writer, "\\u{scalar:04X}");
    }
    let supplementary = scalar - 0x1_0000;
    let high = 0xD800 + (supplementary >> 10);
    let low = 0xDC00 + (supplementary & 0x3FF);
    write!(writer, "\\u{high:04X}\\u{low:04X}")
}

fn is_closed_ascii_token(authored: &str) -> bool {
    !authored.is_empty()
        && authored
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        && authored
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
}

fn parse_canonical_u64(authored: &str) -> Option<u64> {
    if authored.is_empty()
        || !authored.bytes().all(|byte| byte.is_ascii_digit())
        || (authored.len() > 1 && authored.starts_with('0'))
    {
        return None;
    }
    authored.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concise_variable_tokens_are_bijective_and_line_safe() {
        let authored =
            "quote=\" slash=\\ controls=\u{8}\u{c}\n\r\t\u{1f} unicode=é😀 --next fake {}";
        let encoded = AsciiJsonString::new(authored);

        assert_eq!(
            encoded.as_str(),
            r#""quote=\" slash=\\ controls=\b\f\n\r\t\u001F unicode=\u00E9\uD83D\uDE00 --next fake {}""#
        );
        assert!(encoded.as_str().is_ascii());
        assert_eq!(
            serde_json::from_str::<String>(encoded.as_str()).expect("valid JSON string"),
            authored
        );
        assert_eq!(
            encoded
                .as_str()
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count(),
            0
        );

        let controls = (0_u8..=31)
            .map(char::from)
            .chain(std::iter::once(char::from(127)))
            .collect::<String>();
        let encoded_controls = AsciiJsonString::new(&controls);
        assert!(encoded_controls.as_str().is_ascii());
        assert_eq!(
            serde_json::from_str::<String>(encoded_controls.as_str()).expect("control JSON"),
            controls
        );

        let digest = DigestToken::parse(
            "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .expect("digest token");
        let revision = RevisionPath::parse("P01/I01/S01/C01/T01/V01").expect("revision");
        assert_eq!(
            SourceToken::revision(&revision).as_str(),
            revision.to_string()
        );
        let draft = SourceToken::draft(
            &HierarchyPath::parse("P01/I01/S01/C01/T01").expect("path"),
            7,
            &digest,
        )
        .expect("draft source");
        assert_eq!(SourceToken::parse(draft.as_str()).expect("source"), draft);
        assert!(SourceToken::parse("draft:P01/G01@bad digest").is_err());
        assert!(SourceToken::parse("P01/I01/V01 extra").is_err());
        assert_eq!(
            LocatorToken::parse("outline").expect("outline").as_str(),
            "outline"
        );
        assert_eq!(
            LocatorToken::parse("00000000-0000-7000-8000-000000000001")
                .expect("section id")
                .as_str(),
            "00000000-0000-7000-8000-000000000001"
        );
        assert!(LocatorToken::parse("01.02").is_err());
        assert!(LocatorToken::parse("heading with space").is_err());
        assert_eq!(
            EnumToken::new("recursive", &["direct", "recursive"])
                .expect("enum")
                .as_str(),
            "recursive"
        );
        assert!(EnumToken::new("Recursive", &["direct", "recursive"]).is_err());
        assert!(EnumToken::new("récursive", &["direct", "récursive"]).is_err());
        assert!(
            DigestToken::parse(
                "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeF"
            )
            .is_err()
        );
    }

    #[test]
    fn continuation_is_one_complete_ascii_json_request_line() {
        let request = DocumentSearchInput {
            basis: super::super::role::DocumentSearchBasisInput::Drafts {
                scope: "P01/I01/S01/C01/T01".into(),
            },
            scope: "P01/I01/S01/C01/T01".into(),
            query: super::super::role::DocumentSearchQueryInput::Literal {
                value: "line\nquote=\" unicode=é😀 --next fake {}".into(),
            },
            fields: vec![super::super::role::DocumentSearchFieldInput::Body],
            section_kinds: None,
            archived: Some(super::super::role::DocumentSearchArchivedInput::Exclude),
            limit: Some(32),
            continuation: None,
        };
        let request = ContinuationRequest::document_search(&request).expect("valid request");
        let continuation =
            ContinuationLine::new(&request, ResponseByteBudget::maximum()).expect("continuation");
        let expected = concat!(
            "--next document_search ",
            r#"{"basis":{"kind":"drafts","scope":"P01/I01/S01/C01/T01"},"scope":"P01/I01/S01/C01/T01","query":{"kind":"literal","value":"line\nquote=\" unicode=\u00E9\uD83D\uDE00 --next fake {}"},"fields":["body"],"archived":"exclude","limit":32}"#,
            "\n"
        );

        assert_eq!(continuation.as_str(), expected);
        assert!(continuation.as_str().is_ascii());
        assert_eq!(
            continuation
                .as_str()
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count(),
            1
        );
        assert!(continuation.as_str().ends_with('\n'));
        assert!(matches!(
            ContinuationLine::new(
                &request,
                ResponseByteBudget::new(expected.len() - 1).expect("budget")
            ),
            Err(ConciseOutputError::ResponseTooLarge)
        ));

        let source = SourceToken::parse("P01/I01/S01/C01/T01/V01").expect("source");
        let locator =
            LocatorToken::parse("00000000-0000-7000-8000-000000000001").expect("section id");
        let frame = BodyFrame::new(&source, &locator, "héading\n", "a😀\n@@ fake", 1, 5)
            .expect("UTF-8 body frame");
        assert_eq!(
            frame.as_str(),
            "@@ P01/I01/S01/C01/T01/V01 00000000-0000-7000-8000-000000000001 1..5/13 \"h\\u00E9ading\\n\"\n😀\n"
        );
        assert!(BodyFrame::new(&source, &locator, "heading", "a😀", 2, 5).is_err());

        let row = "P01/I01/S01/C01/T01/V01 outline \"row\"\n";
        let budget = ResponseByteBudget::new(row.len() + expected.len()).expect("page budget");
        let mut page = ConciseOutputBuilder::new(budget);
        assert!(page.try_push(row, Some(continuation.clone())).expect("row"));
        assert_eq!(page.finish(), format!("{row}{expected}"));

        let mut too_small = ConciseOutputBuilder::new(
            ResponseByteBudget::new(row.len() + expected.len() - 1).expect("page budget"),
        );
        assert!(matches!(
            too_small.try_push(row, Some(continuation)),
            Err(ConciseOutputError::ResponseTooLarge)
        ));
        let mut retained = ConciseOutputBuilder::new(
            ResponseByteBudget::new(row.len() + expected.len()).expect("page budget"),
        );
        let retained_continuation =
            ContinuationLine::new(&request, ResponseByteBudget::maximum()).expect("continuation");
        assert!(
            retained
                .try_push(row, Some(retained_continuation.clone()))
                .expect("first row")
        );
        assert!(
            !retained
                .try_push("omitted lookahead\n", Some(retained_continuation))
                .expect("lookahead does not fit")
        );
        assert_eq!(retained.finish(), format!("{row}{expected}"));
        assert!(ResponseByteBudget::new(MAX_CONCISE_RESPONSE_BYTES + 1).is_err());
    }

    #[test]
    fn continuation_rejects_invalid_requests_and_prevents_mismatched_tools() {
        let empty_search = DocumentSearchInput {
            basis: super::super::role::DocumentSearchBasisInput::Drafts {
                scope: String::new(),
            },
            scope: String::new(),
            query: super::super::role::DocumentSearchQueryInput::Literal {
                value: String::new(),
            },
            fields: vec![super::super::role::DocumentSearchFieldInput::Body],
            section_kinds: None,
            archived: None,
            limit: None,
            continuation: None,
        };
        assert!(matches!(
            ContinuationRequest::document_search(&empty_search),
            Err(ConciseOutputError::InvalidContinuationRequest {
                tool: ToolName::DocumentSearch,
                field: "scope"
            })
        ));

        let document_read = DocumentReadInput {
            selection: DocumentReadSelectionInput::Sections {
                items: vec![super::super::role::DocumentReadItemInput {
                    source: super::super::role::DocumentSourceInput::Revision {
                        revision_path: "P01/I01/S01/C01/T01/V01".into(),
                    },
                    locator: "00000000-0000-7000-8000-000000000001".into(),
                }],
            },
            archived: None,
            limit: Some(32),
            continuation: None,
        };
        let request = ContinuationRequest::document_read(&document_read)
            .expect("schema-valid document_read request");
        let continuation = ContinuationLine::new(&request, ResponseByteBudget::maximum())
            .expect("tool-bound continuation");
        assert_eq!(
            continuation.as_str(),
            concat!(
                "--next document_read ",
                r#"{"selection":{"kind":"sections","items":[{"source":{"kind":"revision","revision_path":"P01/I01/S01/C01/T01/V01"},"section_id":"00000000-0000-7000-8000-000000000001"}]},"limit":32}"#,
                "\n"
            )
        );
        assert!(!continuation.as_str().starts_with("--next document_search "));

        let git_evidence = GitEvidenceRequest {
            path: "P01/I01/S01/C01/T01".into(),
            aggregation: super::super::role::GitEvidenceAggregation::Direct,
            limit: Some(0),
            continuation: None,
        };
        assert!(matches!(
            ContinuationRequest::git_evidence(&git_evidence),
            Err(ConciseOutputError::InvalidContinuationRequest {
                tool: ToolName::GitEvidence,
                field: "limit"
            })
        ));
    }
}
