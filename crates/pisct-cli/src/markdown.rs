//! Bounded, read-only Markdown checks, independent of workspace storage.

use pulldown_cmark::{BrokenLink, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::ExitCode,
};

const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize)]
struct Diagnostic {
    code: &'static str,
    message: String,
    line: Option<usize>,
    column: Option<usize>,
    #[serde(skip)]
    offset: Option<usize>,
}

impl Diagnostic {
    fn whole(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            line: None,
            column: None,
            offset: None,
        }
    }

    fn at(offset: usize, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            offset: Some(offset),
            ..Self::whole(code, message)
        }
    }
}

#[derive(Serialize)]
struct Report {
    valid: bool,
    diagnostics: Vec<Diagnostic>,
}

pub(crate) fn execute(path: &Path, json: bool) -> ExitCode {
    match run(path, json) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(3),
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "markdown: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &Path, json: bool) -> io::Result<bool> {
    let bytes = read_file(path)?;
    let diagnostics = if bytes.len() > MAX_BYTES {
        vec![Diagnostic::whole(
            "file_too_large",
            "Markdown exceeds 4 MiB",
        )]
    } else {
        match std::str::from_utf8(&bytes) {
            Ok(source) => validate(source),
            Err(_) => vec![Diagnostic::whole("invalid_utf8", "Markdown must be UTF-8")],
        }
    };
    let report = Report {
        valid: diagnostics.is_empty(),
        diagnostics,
    };
    if json {
        let mut stdout = io::stdout().lock();
        serde_json::to_writer(&mut stdout, &report)?;
        writeln!(stdout)?;
        stdout.flush()?;
    } else if report.valid {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "valid")?;
        stdout.flush()?;
    } else {
        let mut stderr = io::stderr().lock();
        for diagnostic in &report.diagnostics {
            if let (Some(line), Some(column)) = (diagnostic.line, diagnostic.column) {
                writeln!(
                    stderr,
                    "{} {line}:{column}: {}",
                    diagnostic.code, diagnostic.message
                )?;
            } else {
                writeln!(stderr, "{}: {}", diagnostic.code, diagnostic.message)?;
            }
        }
        stderr.flush()?;
    }
    Ok(report.valid)
}

fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    // Nonblocking open also protects against a regular file being replaced by a FIFO.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let file = File::from(rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let file = {
        if !std::fs::metadata(path)?.is_file() {
            return Err(io::Error::other("Markdown input must be a regular file"));
        }
        File::open(path)?
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Markdown input must be a regular file"));
    }
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

fn validate(source: &str) -> Vec<Diagnostic> {
    let mut diagnostics: Vec<_> = source
        .char_indices()
        .filter(|(_, character)| character.is_control() && *character != '\n')
        .map(|(offset, character)| {
            Diagnostic::at(
                offset,
                "invalid_control",
                format!(
                    "control character U+{:04X} is not allowed; use LF for line breaks",
                    u32::from(character)
                ),
            )
        })
        .collect();
    check_fences(source, &mut diagnostics);
    check_references(source, &mut diagnostics);
    diagnostics.sort_by_key(|diagnostic| (diagnostic.offset, diagnostic.code));
    // Resolve sorted byte positions in one pass, avoiding quadratic rescans when
    // a document contains many invalid characters or unresolved references.
    let mut consumed = 0;
    let mut line = 1;
    let mut column = 1;
    for diagnostic in &mut diagnostics {
        if let Some(offset) = diagnostic.offset {
            for character in source[consumed..offset].chars() {
                if character == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
            }
            consumed = offset;
            diagnostic.line = Some(line);
            diagnostic.column = Some(column);
        }
    }
    diagnostics
}

fn check_fences(source: &str, diagnostics: &mut Vec<Diagnostic>) {
    let mut fence = None;
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                fence = Some((range.clone(), range.start));
            }
            Event::Text(_) if fence.is_some() => {
                if let Some((_, content_end)) = &mut fence {
                    *content_end = range.end;
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((block, content_end)) = fence.take() {
                    // A closed parser block ends after the closing delimiter and spaces.
                    // Content ranges exclude that delimiter, even in nested containers.
                    let bytes = source.as_bytes();
                    let delimiter = bytes[block.start];
                    let opening = bytes[block.start..]
                        .iter()
                        .take_while(|byte| **byte == delimiter)
                        .count();
                    let delimiter_end = block.end
                        - bytes[..block.end]
                            .iter()
                            .rev()
                            .take_while(|byte| **byte == b' ')
                            .count();
                    let closing = bytes[..delimiter_end]
                        .iter()
                        .rev()
                        .take_while(|byte| **byte == delimiter)
                        .count();
                    let closing_start = delimiter_end - closing;
                    let has_newline =
                        source[block.start..closing_start.max(block.start)].contains('\n');
                    if closing < opening || closing_start < content_end || !has_newline {
                        diagnostics.push(Diagnostic::at(
                            block.start,
                            "unclosed_fence",
                            "fenced code block requires an explicit closing fence",
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

fn check_references(source: &str, diagnostics: &mut Vec<Diagnostic>) {
    let mut labels: Vec<_> = Parser::new_ext(source, options())
        .reference_definitions()
        .iter()
        .map(|(label, _)| label.to_owned())
        .collect();
    labels.sort_unstable();
    // The parser spends reference-expansion fuel on URLs and titles. Prefixing
    // zero-length definitions makes every existing reference free, so a long URL
    // repeated earlier cannot prevent later broken-reference callbacks. The source
    // itself remains intact and offsets are translated by this one prefix length.
    let mut prefixed = String::new();
    for label in &labels {
        prefixed.push('[');
        prefixed.push_str(label);
        prefixed.push_str("]: <>\n");
    }
    prefixed.push('\n');
    let prefix_len = prefixed.len();
    prefixed.push_str(source);
    let probe = Parser::new_ext(&prefixed, options());
    let effective = probe.reference_definitions();
    if effective.iter().count() != labels.len()
        || labels.iter().any(|label| {
            effective.get(label).is_none_or(|definition| {
                !definition.dest.is_empty()
                    || definition
                        .title
                        .as_ref()
                        .is_some_and(|title| !title.is_empty())
            })
        })
    {
        diagnostics.push(Diagnostic::whole(
            "validation_incomplete",
            "could not establish bounded reference validation",
        ));
        return;
    }
    drop(probe);
    let mut callback = |link: BrokenLink<'_>| {
        if matches!(link.link_type, LinkType::Reference | LinkType::Collapsed)
            && let Some(offset) = link.span.start.checked_sub(prefix_len)
        {
            diagnostics.push(Diagnostic::at(
                offset,
                "unresolved_reference",
                format!(
                    "reference label {:?} has no definition",
                    link.reference.as_ref()
                ),
            ));
        }
        None
    };
    // Exhaust the parser: callbacks are performed lazily during inline parsing.
    Parser::new_with_broken_link_callback(&prefixed, options(), Some(&mut callback)).for_each(drop);
}
