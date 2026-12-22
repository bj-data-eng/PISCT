//! Bounded, read-only Markdown checks, independent of workspace storage.

use pulldown_cmark::{BrokenLink, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::ExitCode,
};
use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_FILES: usize = 10_000;
const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

#[derive(Serialize)]
struct Diagnostic {
    path: String,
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
            path: String::new(),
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

pub(crate) fn execute(path: &Path, base: Option<&Path>, json: bool) -> ExitCode {
    match run(path, base, json) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(3),
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "markdown: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &Path, base: Option<&Path>, json: bool) -> io::Result<bool> {
    if let Some(base) = base
        && !std::fs::metadata(base)?.is_dir()
    {
        return Err(io::Error::other("--base must name a folder"));
    }
    let mut checker = Checker {
        base,
        remaining: MAX_TOTAL_BYTES,
        exhausted: false,
        charged: HashSet::new(),
        listings: HashMap::new(),
        anchors: HashMap::new(),
    };
    let mut diagnostics = Vec::new();
    let shown_root;
    if std::fs::metadata(path)?.is_dir() {
        shown_root = ".".to_owned();
        match markdown_files(path)? {
            Some(files) => {
                for relative in files {
                    let shown = relative
                        .components()
                        .map(|component| component.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/");
                    if !checker.check(&path.join(relative), &shown, &mut diagnostics)? {
                        break;
                    }
                }
            }
            None => {
                let mut diagnostic = Diagnostic::whole(
                    "validation_incomplete",
                    format!("the folder holds more than {MAX_FILES} Markdown files"),
                );
                diagnostic.path = ".".to_owned();
                diagnostics.push(diagnostic);
            }
        }
    } else {
        shown_root = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        checker.check(path, &shown_root, &mut diagnostics)?;
    }
    if checker.exhausted {
        let mut diagnostic = Diagnostic::whole(
            "validation_incomplete",
            "the Markdown files exceed 64 MiB in total",
        );
        diagnostic.path = shown_root;
        diagnostics.push(diagnostic);
    }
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
                    "{}:{line}:{column}: {}: {}",
                    diagnostic.path, diagnostic.code, diagnostic.message
                )?;
            } else {
                writeln!(
                    stderr,
                    "{}: {}: {}",
                    diagnostic.path, diagnostic.code, diagnostic.message
                )?;
            }
        }
        stderr.flush()?;
    }
    Ok(report.valid)
}

/// Lists the `.md` files below `root` in path order, relative to `root`.
/// Folders whose names start with `.` and symbolic links are skipped.
/// Returns `None` when the folder holds more than `MAX_FILES` such files.
fn markdown_files(root: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    let mut files = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let folder = root.join(&relative);
        let entries = std::fs::read_dir(&folder).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", folder.display()))
        })?;
        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name();
            if kind.is_dir() {
                if !name.to_string_lossy().starts_with('.') {
                    pending.push(relative.join(name));
                }
            } else if kind.is_file() && Path::new(&name).extension() == Some(OsStr::new("md")) {
                if files.len() == MAX_FILES {
                    return Ok(None);
                }
                files.push(relative.join(name));
            }
        }
    }
    files.sort_unstable();
    Ok(Some(files))
}

/// Shared state of one run: the byte budget and the folder and anchor caches.
struct Checker<'a> {
    base: Option<&'a Path>,
    remaining: usize,
    exhausted: bool,
    /// Files already counted against the byte budget, so each counts once.
    charged: HashSet<PathBuf>,
    listings: HashMap<PathBuf, Option<HashSet<OsString>>>,
    anchors: HashMap<PathBuf, Option<HashSet<String>>>,
}

impl Checker<'_> {
    /// Counts the `bytes` of `file` against the run's byte budget, once for each
    /// file. Returns false once the budget is spent.
    fn spend(&mut self, file: &Path, bytes: usize) -> bool {
        let key = budget_key(file);
        if self.charged.contains(&key) {
            return true;
        }
        if self.exhausted || bytes > self.remaining {
            self.exhausted = true;
            return false;
        }
        self.remaining -= bytes;
        self.charged.insert(key);
        true
    }

    /// Validates one file. Returns false when the byte budget stops the run.
    fn check(
        &mut self,
        file: &Path,
        shown: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> io::Result<bool> {
        let bytes = read_file(file).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", file.display()))
        })?;
        if !self.spend(file, bytes.len()) {
            return Ok(false);
        }
        let mut found = if bytes.len() > MAX_BYTES {
            vec![Diagnostic::whole(
                "file_too_large",
                "Markdown exceeds 4 MiB",
            )]
        } else {
            match std::str::from_utf8(&bytes) {
                Ok(source) => self.validate(source, file, shown),
                Err(_) => vec![Diagnostic::whole("invalid_utf8", "Markdown must be UTF-8")],
            }
        };
        for diagnostic in &mut found {
            diagnostic.path = shown.to_owned();
        }
        diagnostics.append(&mut found);
        Ok(true)
    }

    fn validate(&mut self, source: &str, file: &Path, shown: &str) -> Vec<Diagnostic> {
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
        // The structural checks read the Markdown after a byte order mark and
        // after valid front matter; their offsets move back to the full source.
        let bom = if source.starts_with(BYTE_ORDER_MARK) {
            diagnostics.push(Diagnostic::at(
                0,
                "byte_order_mark",
                "remove the byte order mark",
            ));
            BYTE_ORDER_MARK.len_utf8()
        } else {
            0
        };
        let shift = match front_matter(&source[bom..]) {
            FrontMatter::Absent => bom,
            FrontMatter::Valid(length) => bom + length,
            FrontMatter::Invalid { offset, message } => {
                diagnostics.push(Diagnostic::at(
                    bom + offset,
                    "invalid_front_matter",
                    message,
                ));
                bom
            }
        };
        let body = &source[shift..];
        let mut structural = Vec::new();
        check_fences(body, &mut structural);
        check_markup(body, &mut structural);
        // A footnote reference inside a link's text hides the link from the
        // parser, so the link checks read the text with each footnote reference
        // replaced by filler of the same length.
        let linked = without_footnote_references(body);
        check_references(&linked, &mut structural);
        self.check_links(&linked, file, shown, &mut structural);
        for diagnostic in &mut structural {
            if let Some(offset) = &mut diagnostic.offset {
                *offset += shift;
            }
        }
        diagnostics.append(&mut structural);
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

    /// Checks the local targets of inline links, inline images and reference
    /// definitions.
    fn check_links(
        &mut self,
        source: &str,
        file: &Path,
        shown: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let parser = Parser::new_ext(source, options());
        let mut links: Vec<(usize, String, &str)> = parser
            .reference_definitions()
            .iter()
            .map(|(_, definition)| (definition.span.start, definition.dest.to_string(), "link"))
            .collect();
        for (event, range) in parser.into_offset_iter() {
            match event {
                Event::Start(Tag::Link {
                    link_type: LinkType::Inline,
                    dest_url,
                    ..
                }) => links.push((range.start, dest_url.into_string(), "link")),
                Event::Start(Tag::Image {
                    link_type: LinkType::Inline,
                    dest_url,
                    ..
                }) => links.push((range.start, dest_url.into_string(), "image")),
                _ => {}
            }
        }
        let directory = match self.base {
            Some(base) => base.to_path_buf(),
            None => match file.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
                _ => PathBuf::from("."),
            },
        };
        let mut own_anchors = None;
        for (offset, destination, kind) in links {
            if destination.is_empty() || destination.starts_with('/') || has_scheme(&destination) {
                continue;
            }
            let (location, fragment) = match destination.split_once('#') {
                Some((location, fragment)) => (location, fragment),
                None => (destination.as_str(), ""),
            };
            let location = location.split_once('?').map_or(location, |(path, _)| path);
            let target = if location.is_empty() {
                None
            } else if let Some(target) = self.resolve(&directory, &percent_decode(location)) {
                Some(target)
            } else {
                diagnostics.push(Diagnostic::at(
                    offset,
                    "missing_target",
                    format!("{kind} target {location:?} does not exist"),
                ));
                continue;
            };
            if fragment.is_empty() {
                continue;
            }
            let fragment = percent_decode(fragment);
            let (anchors, named) = match &target {
                None => (
                    Some(&*own_anchors.get_or_insert_with(|| anchors_of(source))),
                    shown,
                ),
                Some(target)
                    if target.extension() == Some(OsStr::new("md")) && target.is_file() =>
                {
                    match self.target_anchors(target) {
                        Some(anchors) => (anchors, location),
                        None => continue,
                    }
                }
                Some(_) => continue,
            };
            match anchors {
                Some(anchors) if anchors.contains(&fragment) => {}
                Some(_) => diagnostics.push(Diagnostic::at(
                    offset,
                    "missing_anchor",
                    format!("anchor {fragment:?} matches no heading in {named:?}"),
                )),
                None => diagnostics.push(Diagnostic::at(
                    offset,
                    "validation_incomplete",
                    format!("could not read the headings of {named:?}"),
                )),
            }
        }
    }

    /// Resolves `location` from `directory`, matching the case of each name exactly.
    fn resolve(&mut self, directory: &Path, location: &str) -> Option<PathBuf> {
        let mut current = directory.to_path_buf();
        for name in location.split('/') {
            match name {
                "" | "." => {}
                ".." => current.push(Component::ParentDir),
                name => {
                    let listing = self.listings.entry(current.clone()).or_insert_with(|| {
                        std::fs::read_dir(&current).ok().map(|entries| {
                            entries
                                .filter_map(|entry| entry.ok().map(|entry| entry.file_name()))
                                .collect()
                        })
                    });
                    if !listing
                        .as_ref()
                        .is_some_and(|names| names.contains(OsStr::new(name)))
                    {
                        return None;
                    }
                    current.push(name);
                }
            }
        }
        Some(current)
    }

    /// Returns the anchors of a Markdown target: `None` when the byte budget is
    /// spent, and `Some(None)` when the target cannot be read as Markdown.
    fn target_anchors(&mut self, target: &Path) -> Option<Option<&HashSet<String>>> {
        let key = budget_key(target);
        if !self.anchors.contains_key(&key) {
            if self.exhausted && !self.charged.contains(&key) {
                return None;
            }
            let bytes = read_file(target).ok();
            if let Some(bytes) = &bytes
                && !self.spend(target, bytes.len())
            {
                return None;
            }
            let anchors = bytes
                .filter(|bytes| bytes.len() <= MAX_BYTES)
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .map(|source| anchors_of(&source[rendered_start(&source)..]));
            self.anchors.insert(key.clone(), anchors);
        }
        Some(self.anchors[&key].as_ref())
    }
}

fn budget_key(file: &Path) -> PathBuf {
    std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf())
}

fn has_scheme(destination: &str) -> bool {
    let mut characters = destination.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && characters
            .take_while(|character| *character != ':')
            .all(|character| character.is_ascii_alphanumeric() || "+.-".contains(character))
        && destination.contains(':')
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(byte) = bytes
                .get(index + 1..index + 3)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

const BYTE_ORDER_MARK: char = '\u{feff}';

/// The front matter at the start of a file, after any byte order mark.
enum FrontMatter {
    Absent,
    /// Valid front matter of this many bytes, closing line included.
    Valid(usize),
    /// A block that opens like front matter but breaks the accepted form.
    Invalid {
        offset: usize,
        message: &'static str,
    },
}

/// Reads front matter in the accepted form: a first line of exactly `---`, a
/// non-blank next line, and a closing line of exactly `---`. A first line of
/// `---` with trailing spaces or tabs, a blank first line, a closing `---` or
/// `...` with other text, and an unclosed block are invalid.
fn front_matter(text: &str) -> FrontMatter {
    let first_end = text.find('\n').unwrap_or(text.len());
    let first = &text[..first_end];
    if first.trim_end_matches([' ', '\t']) != "---" {
        return FrontMatter::Absent;
    }
    if first != "---" {
        return FrontMatter::Invalid {
            offset: 0,
            message: "front matter must open with a line of exactly ---",
        };
    }
    let mut offset = (first_end + 1).min(text.len());
    for (index, line) in text[offset..].split_inclusive('\n').enumerate() {
        let content = line.strip_suffix('\n').unwrap_or(line);
        if index == 0 && content.trim().is_empty() {
            return FrontMatter::Invalid {
                offset,
                message: "front matter may not start with a blank line",
            };
        }
        if matches!(content.trim_end_matches([' ', '\t']), "---" | "...") {
            if content == "---" {
                return FrontMatter::Valid(offset + line.len());
            }
            return FrontMatter::Invalid {
                offset,
                message: "front matter must close with a line of exactly ---",
            };
        }
        offset += line.len();
    }
    FrontMatter::Invalid {
        offset: 0,
        message: "front matter has no closing --- line",
    }
}

/// Returns the byte offset of the Markdown that a link target's anchors come
/// from: after a byte order mark and after valid front matter.
fn rendered_start(source: &str) -> usize {
    let bom = if source.starts_with(BYTE_ORDER_MARK) {
        BYTE_ORDER_MARK.len_utf8()
    } else {
        0
    };
    match front_matter(&source[bom..]) {
        FrontMatter::Valid(length) => bom + length,
        FrontMatter::Absent | FrontMatter::Invalid { .. } => bom,
    }
}

/// Replaces each footnote reference with `x` filler of the same byte length,
/// so that offsets stay the same.
fn without_footnote_references(source: &str) -> String {
    let mut text = source.to_owned();
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        if let Event::FootnoteReference(_) = event {
            text.replace_range(range.clone(), &"x".repeat(range.len()));
        }
    }
    text
}

const FOOTNOTE_LABEL: &str = "a label that starts with ^ must name a defined footnote with only ASCII letters, digits, - and _";

/// Reports raw HTML, one diagnostic for each HTML block and each inline tag;
/// Markdown headings that hold an image or a footnote reference; headings in a
/// footnote; and labels that start with `^` outside the footnote subset.
/// Autolinks, escaped text, and code are not raw HTML.
fn check_markup(source: &str, diagnostics: &mut Vec<Diagnostic>) {
    // The heading's start, and whether it holds an image and a footnote reference.
    let mut heading: Option<(usize, bool, bool)> = None;
    let mut footnotes = 0_usize;
    let mut footnote_starts = HashSet::new();
    let mut code = Vec::new();
    let mut labels = HashSet::new();
    let parser = Parser::new_ext(source, options());
    // A link definition such as `[ ^a]:` has a label that starts with `^`
    // without a `[^` in the source.
    for (label, definition) in parser.reference_definitions().iter() {
        if label.starts_with('^') {
            labels.insert(definition.span.start);
        }
    }
    for (event, range) in parser.into_offset_iter() {
        match &event {
            Event::Start(Tag::FootnoteDefinition(_)) | Event::FootnoteReference(_) => {
                footnote_starts.insert(range.start);
            }
            Event::Code(_) | Event::Start(Tag::CodeBlock(_)) => code.push(range.clone()),
            _ => {}
        }
        match event {
            Event::Start(Tag::FootnoteDefinition(_)) => footnotes += 1,
            Event::End(TagEnd::FootnoteDefinition) => footnotes = footnotes.saturating_sub(1),
            Event::Start(Tag::HtmlBlock) | Event::InlineHtml(_) => {
                diagnostics.push(Diagnostic::at(
                    range.start,
                    "raw_html",
                    "raw HTML is not allowed; use Markdown",
                ));
            }
            Event::Start(Tag::Heading { .. }) => {
                if footnotes > 0 {
                    diagnostics.push(Diagnostic::at(
                        range.start,
                        "footnote_heading",
                        "a footnote may not contain a heading",
                    ));
                }
                heading = Some((range.start, false, false));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((start, image, footnote)) = heading.take() {
                    if image {
                        diagnostics.push(Diagnostic::at(
                            start,
                            "heading_image",
                            "a heading may not contain an image",
                        ));
                    }
                    if footnote {
                        diagnostics.push(Diagnostic::at(
                            start,
                            "heading_footnote",
                            "a heading may not contain a footnote reference",
                        ));
                    }
                }
            }
            Event::Start(Tag::Image { .. }) => {
                if let Some((_, image, _)) = &mut heading {
                    *image = true;
                }
            }
            Event::FootnoteReference(_) => {
                if let Some((_, _, footnote)) = &mut heading {
                    *footnote = true;
                }
            }
            _ => {}
        }
    }
    // Each `[^` outside code and not escaped must start a footnote that the
    // parser reads, with a label of ASCII letters, digits, `-` and `_` only. The
    // raw label is read from the source, because the parser trims it. The code
    // ranges are searched in order and each label is read only while its bytes
    // are permitted, so the scan stays linear.
    code.sort_unstable_by_key(|range| range.start);
    let bytes = source.as_bytes();
    for (index, _) in source.match_indices("[^") {
        let escaped = bytes[..index]
            .iter()
            .rev()
            .take_while(|byte| **byte == b'\\')
            .count()
            % 2
            == 1;
        let after = code.partition_point(|range| range.start <= index);
        let in_code = after > 0 && code[after - 1].contains(&index);
        if escaped || in_code {
            continue;
        }
        let rest = &bytes[index + 2..];
        let length = rest
            .iter()
            .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            .count();
        let plain = length > 0 && rest.get(length) == Some(&b']');
        if !(footnote_starts.contains(&index) && plain) {
            labels.insert(index);
        }
    }
    for offset in labels {
        diagnostics.push(Diagnostic::at(offset, "footnote_label", FOOTNOTE_LABEL));
    }
}

/// Collects the anchors of the Markdown headings of a document, as GitHub
/// makes them, with `-1`, `-2` for repeats.
fn anchors_of(source: &str) -> HashSet<String> {
    let mut anchors = Anchors::default();
    let mut heading: Option<String> = None;
    let mut images = 0_usize;
    let mut footnotes = 0_usize;
    for event in Parser::new_ext(source, options()) {
        match event {
            // GitHub shows a footnote only where it is referenced, so a heading
            // inside a footnote is not a dependable anchor.
            Event::Start(Tag::FootnoteDefinition(_)) => footnotes += 1,
            Event::End(TagEnd::FootnoteDefinition) => footnotes = footnotes.saturating_sub(1),
            Event::Start(Tag::Heading { .. }) if footnotes == 0 => heading = Some(String::new()),
            Event::End(TagEnd::Heading(_)) => {
                if let Some(text) = heading.take() {
                    anchors.heading(&text);
                }
            }
            // An image's alternative text is not part of the heading's rendered text.
            Event::Start(Tag::Image { .. }) => images += 1,
            Event::End(TagEnd::Image) => images = images.saturating_sub(1),
            Event::Text(text) | Event::Code(text) => {
                if let Some(heading) = &mut heading
                    && images == 0
                {
                    heading.push_str(&text);
                }
            }
            _ => {}
        }
    }
    anchors.names
}

#[derive(Default)]
struct Anchors {
    names: HashSet<String>,
    counts: HashMap<String, usize>,
}

impl Anchors {
    /// Adds the slug of a heading, with the next free `-N` suffix for a repeat.
    fn heading(&mut self, text: &str) {
        let base = slug(text);
        let mut slug = base.clone();
        if self.counts.contains_key(&slug) {
            loop {
                let count = self.counts.entry(base.clone()).or_default();
                *count += 1;
                slug = format!("{base}-{count}");
                if !self.counts.contains_key(&slug) {
                    break;
                }
            }
        }
        self.counts.insert(slug.clone(), 0);
        self.names.insert(slug);
    }
}

/// Makes GitHub's slug of a heading: each character lowercased on its own,
/// spaces as hyphens, and only alphabetic characters, marks, decimal digits,
/// connector punctuation, hyphens, and the zero-width joiners kept.
fn slug(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|character| match character {
            ' ' => Some('-'),
            '-' | '\u{200c}' | '\u{200d}' => Some(character),
            _ if character.is_alphabetic()
                || character.general_category_group() == GeneralCategoryGroup::Mark
                || matches!(
                    character.general_category(),
                    GeneralCategory::DecimalNumber | GeneralCategory::ConnectorPunctuation
                ) =>
            {
                Some(character)
            }
            _ => None,
        })
        .collect()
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
    // Footnotes are parsed so that their bodies get every check, as GitHub
    // renders them as Markdown.
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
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
    // Labels that start with `^` are reported as `footnote_label`, and a probe
    // definition for one would read as a footnote, so the probe leaves them out.
    let mut labels: Vec<_> = Parser::new_ext(source, options())
        .reference_definitions()
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| !label.starts_with('^'))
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
    if effective
        .iter()
        .filter(|(label, _)| !label.starts_with('^'))
        .count()
        != labels.len()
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
