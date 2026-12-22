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
        for entry in std::fs::read_dir(root.join(&relative))? {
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
        let bytes = read_file(file)?;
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
        // GitHub renders neither a leading byte order mark nor front matter as
        // Markdown, so the structural checks read the text after them and their
        // offsets move back to the full source.
        let shift = rendered_start(source);
        let body = &source[shift..];
        let mut structural = Vec::new();
        check_fences(body, &mut structural);
        check_references(body, &mut structural);
        self.check_links(body, file, shown, &mut structural);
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

    /// Checks the local targets of inline links and reference definitions.
    fn check_links(
        &mut self,
        source: &str,
        file: &Path,
        shown: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let parser = Parser::new_ext(source, options());
        let mut links: Vec<(usize, String)> = parser
            .reference_definitions()
            .iter()
            // GitHub renders `[^label]: text` as a footnote, not a link definition.
            .filter(|(label, _)| !label.starts_with('^'))
            .map(|(_, definition)| (definition.span.start, definition.dest.to_string()))
            .collect();
        for (event, range) in parser.into_offset_iter() {
            if let Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) = event
            {
                links.push((range.start, dest_url.into_string()));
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
        for (offset, destination) in links {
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
                    format!("link target {location:?} does not exist"),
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

/// Returns the byte offset where GitHub starts to render a file as Markdown:
/// after a leading byte order mark, and after front matter that opens the file
/// with a `---` line and closes with a `---` or `...` line.
fn rendered_start(source: &str) -> usize {
    let start = if source.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    if let Some(after) = source[start..].strip_prefix("---\n")
        && !after.starts_with('\n')
    {
        let mut consumed = "---\n".len();
        for line in after.split_inclusive('\n') {
            consumed += line.len();
            if matches!(line.trim_end_matches('\n'), "---" | "...") {
                return start + consumed;
            }
        }
    }
    start
}

/// Collects the anchors that GitHub makes for the rendered Markdown of a
/// document: one slug for each Markdown or HTML heading, with `-1`, `-2` for
/// repeats, and each HTML `id` or `name` value outside comments.
fn anchors_of(source: &str) -> HashSet<String> {
    let mut anchors = Anchors::default();
    let mut heading: Option<String> = None;
    let mut images = 0_usize;
    let mut block: Option<String> = None;
    for event in Parser::new_ext(source, options()) {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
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
                // Markdown text inside an inline HTML heading is part of its text.
                if let Some(heading) = &mut anchors.html_heading {
                    heading.push_str(&text);
                }
            }
            // An HTML block arrives in pieces; scan it whole so a heading or a
            // comment that spans lines is read as one element.
            Event::Start(Tag::HtmlBlock) => block = Some(String::new()),
            Event::End(TagEnd::HtmlBlock) => {
                if let Some(html) = block.take() {
                    anchors.html(&html);
                }
            }
            Event::Html(html) => match &mut block {
                Some(block) => block.push_str(&html),
                None => anchors.html(&html),
            },
            Event::InlineHtml(html) => anchors.html(&html),
            _ => {}
        }
    }
    anchors.names
}

#[derive(Default)]
struct Anchors {
    names: HashSet<String>,
    counts: HashMap<String, usize>,
    in_comment: bool,
    /// The decoded text of an open HTML heading, carried across fragments.
    html_heading: Option<String>,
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

    /// Adds the `id` and `name` values of the start tags in an HTML fragment, and
    /// the slugs of its `h1` to `h6` elements. Comments are skipped. An open
    /// comment or heading carries over to the next fragment.
    fn html(&mut self, html: &str) {
        let bytes = html.as_bytes();
        let mut index = 0;
        let mut raw = String::new();
        while index < bytes.len() {
            if self.in_comment {
                let Some(end) = html[index..].find("-->") else {
                    break;
                };
                index += end + 3;
                self.in_comment = false;
                continue;
            }
            if html[index..].starts_with("<!--") {
                // `<!-->` and `<!--->` are complete comments, so the search for the
                // end starts inside the opening.
                self.in_comment = true;
                index += 2;
                continue;
            }
            let closing = bytes.get(index + 1) == Some(&b'/');
            let name_start = index + 1 + usize::from(closing);
            if bytes[index] == b'<' && bytes.get(name_start).is_some_and(u8::is_ascii_alphabetic) {
                self.flush_heading_text(&mut raw);
                let tag = HtmlTag::read(html, name_start);
                let is_heading =
                    matches!(tag.name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
                if closing {
                    if is_heading && let Some(text) = self.html_heading.take() {
                        self.heading(&text);
                    }
                } else {
                    for (name, value) in tag.attributes {
                        if (name == "id" || name == "name") && !value.is_empty() {
                            self.names.insert(decode_entities(&value));
                        }
                    }
                    if is_heading {
                        self.html_heading = Some(String::new());
                    }
                }
                index = tag.end;
                continue;
            }
            let character = html[index..].chars().next().unwrap_or_default();
            if self.html_heading.is_some() {
                raw.push(character);
            }
            index += character.len_utf8().max(1);
        }
        self.flush_heading_text(&mut raw);
    }

    /// Adds raw HTML text, with its character references decoded, to the open
    /// HTML heading.
    fn flush_heading_text(&mut self, raw: &mut String) {
        if let Some(heading) = &mut self.html_heading {
            heading.push_str(&decode_entities(raw));
        }
        raw.clear();
    }
}

/// One HTML start or end tag: its lowercase name, its attributes, and the byte
/// offset after it.
struct HtmlTag {
    name: String,
    attributes: Vec<(String, String)>,
    end: usize,
}

impl HtmlTag {
    /// Reads the tag whose name starts at `start`. Every stop is an ASCII byte,
    /// so each slice falls on a character boundary.
    fn read(html: &str, start: usize) -> Self {
        let bytes = html.as_bytes();
        let length = bytes.len();
        let mut index = start;
        while index < length && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-') {
            index += 1;
        }
        let name = html[start..index].to_ascii_lowercase();
        let mut attributes = Vec::new();
        loop {
            while index < length && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            match bytes.get(index) {
                None => break,
                Some(b'>') => {
                    index += 1;
                    break;
                }
                Some(b'/') => {
                    index += 1;
                    continue;
                }
                Some(_) => {}
            }
            let name_start = index;
            while index < length
                && !bytes[index].is_ascii_whitespace()
                && !matches!(bytes[index], b'=' | b'>' | b'/')
            {
                index += 1;
            }
            if index == name_start {
                index += 1;
                continue;
            }
            let attribute = html[name_start..index].to_ascii_lowercase();
            let mut next = index;
            while next < length && bytes[next].is_ascii_whitespace() {
                next += 1;
            }
            let mut value = String::new();
            if bytes.get(next) == Some(&b'=') {
                next += 1;
                while next < length && bytes[next].is_ascii_whitespace() {
                    next += 1;
                }
                if let Some(&quote @ (b'"' | b'\'')) = bytes.get(next) {
                    let value_start = next + 1;
                    let value_end = html[value_start..]
                        .find(char::from(quote))
                        .map_or(length, |found| value_start + found);
                    value = html[value_start..value_end].to_owned();
                    index = (value_end + 1).min(length);
                } else {
                    let value_start = next;
                    while next < length && !bytes[next].is_ascii_whitespace() && bytes[next] != b'>'
                    {
                        next += 1;
                    }
                    value = html[value_start..next].to_owned();
                    index = next;
                }
            }
            attributes.push((attribute, value));
        }
        Self {
            name,
            attributes,
            end: index,
        }
    }
}

/// Replaces the named and numeric character references in HTML text. The
/// Markdown parser decodes each candidate reference alone, so every name that
/// GitHub knows is covered and any other text stays as written.
fn decode_entities(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start..];
        let length = rest[1..]
            .find(';')
            .filter(|end| {
                (1..=32).contains(end)
                    && rest[1..=*end]
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'#')
            })
            .map(|end| end + 2);
        match length {
            Some(length) => {
                for event in Parser::new(&rest[..length]) {
                    if let Event::Text(text) = event {
                        decoded.push_str(&text);
                    }
                }
                rest = &rest[length..];
            }
            None => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }
    decoded.push_str(rest);
    decoded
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
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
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
