use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::sha256;

use super::{
    document::{
        CanonicalMarkdownSection, SectionContent, SectionKind, SectionPlacement, canonical_markdown,
    },
    domain::{Body, CanonicalRepositoryRoot, CommandId, ContentDigest, Title, WorkspaceId},
    path::{EntityKind, HierarchyPath},
};

#[derive(Debug)]
pub(super) enum BootstrapError {
    InvalidRoot,
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    Symlink(PathBuf),
    NonUtf8Path(PathBuf),
    InvalidRelativePath(String),
    UnknownEntry(String),
    InvalidFileName(String),
    InvalidUtf8(String),
    DuplicatePath(String),
    DuplicateEntity(HierarchyPath),
    GeneratedTreeMismatch(String),
    MissingProject,
    MultipleProjects,
    MissingAncestor(HierarchyPath),
    H1Mismatch {
        relative_path: String,
        expected: HierarchyPath,
    },
    NonCanonicalTitle(String),
    TextOutsideGrammar(String),
    MalformedHeading(String),
    SkippedDepth(String),
    NonContiguousOrdinal(String),
    EmptySections(String),
    NonCanonicalMarkdown(String),
}

impl fmt::Display for BootstrapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRoot => {
                formatter.write_str("bootstrap root must be one canonical Pxx project directory")
            }
            Self::Read { path, source } => {
                write!(
                    formatter,
                    "cannot read bootstrap path {}: {source}",
                    path.display()
                )
            }
            Self::Symlink(path) => {
                write!(
                    formatter,
                    "bootstrap packet contains symlink {}",
                    path.display()
                )
            }
            Self::NonUtf8Path(path) => {
                write!(formatter, "bootstrap path is not UTF-8: {}", path.display())
            }
            Self::InvalidRelativePath(path) => {
                write!(
                    formatter,
                    "bootstrap relative path is not normalized: {path}"
                )
            }
            Self::UnknownEntry(path) => write!(formatter, "unknown bootstrap entry: {path}"),
            Self::InvalidFileName(path) => {
                write!(formatter, "bootstrap file name is not canonical: {path}")
            }
            Self::InvalidUtf8(path) => write!(formatter, "bootstrap file is not UTF-8: {path}"),
            Self::DuplicatePath(path) => write!(formatter, "duplicate bootstrap path: {path}"),
            Self::DuplicateEntity(path) => {
                write!(formatter, "duplicate bootstrap entity: {path}")
            }
            Self::GeneratedTreeMismatch(reason) => {
                write!(
                    formatter,
                    "bootstrap packet does not match its generated tree: {reason}"
                )
            }
            Self::MissingProject => formatter.write_str("bootstrap packet has no project document"),
            Self::MultipleProjects => {
                formatter.write_str("bootstrap packet must contain exactly one project document")
            }
            Self::MissingAncestor(path) => {
                write!(
                    formatter,
                    "bootstrap entity '{path}' is missing its ancestor"
                )
            }
            Self::H1Mismatch {
                relative_path,
                expected,
            } => write!(
                formatter,
                "bootstrap H1 in '{relative_path}' must begin with exact path '{expected}'"
            ),
            Self::NonCanonicalTitle(path) => {
                write!(formatter, "bootstrap title is not canonical in '{path}'")
            }
            Self::TextOutsideGrammar(path) => {
                write!(
                    formatter,
                    "bootstrap text appears outside section grammar in '{path}'"
                )
            }
            Self::MalformedHeading(path) => {
                write!(formatter, "bootstrap heading is malformed in '{path}'")
            }
            Self::SkippedDepth(path) => {
                write!(formatter, "bootstrap heading depth is skipped in '{path}'")
            }
            Self::NonContiguousOrdinal(path) => {
                write!(
                    formatter,
                    "bootstrap section ordinals are not contiguous in '{path}'"
                )
            }
            Self::EmptySections(path) => {
                write!(
                    formatter,
                    "bootstrap document has no H2 sections in '{path}'"
                )
            }
            Self::NonCanonicalMarkdown(path) => {
                write!(
                    formatter,
                    "bootstrap Markdown is not in canonical LF form in '{path}'"
                )
            }
        }
    }
}

impl std::error::Error for BootstrapError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BootstrapSection {
    parent_index: Option<usize>,
    ordinal: u32,
    heading: Title,
    body: Body,
    kind: SectionKind,
}

impl BootstrapSection {
    pub(super) fn placement(
        &self,
        parent_id: Option<super::domain::SectionId>,
    ) -> Result<SectionPlacement, super::document::DocumentError> {
        SectionPlacement::new(parent_id, self.ordinal)
    }

    pub(super) fn content(&self) -> SectionContent {
        SectionContent::new(self.heading.clone(), self.body.clone(), self.kind)
    }

    pub(super) const fn parent_index(&self) -> Option<usize> {
        self.parent_index
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BootstrapDocument {
    relative_path: String,
    entity_path: HierarchyPath,
    title: Title,
    sections: Vec<BootstrapSection>,
    normalized_content: String,
}

impl BootstrapDocument {
    #[cfg(test)]
    pub(super) fn relative_path(&self) -> &str {
        &self.relative_path
    }

    pub(super) const fn entity_path(&self) -> &HierarchyPath {
        &self.entity_path
    }

    pub(super) const fn title(&self) -> &Title {
        &self.title
    }

    pub(super) fn sections(&self) -> &[BootstrapSection] {
        &self.sections
    }

    pub(super) fn canonical_markdown(&self) -> String {
        let mut numbers = Vec::with_capacity(self.sections.len());
        let mut rendered = Vec::with_capacity(self.sections.len());
        for section in &self.sections {
            let number = section.parent_index.map_or_else(
                || format!("{:02}", section.ordinal),
                |parent| format!("{}.{:02}", numbers[parent], section.ordinal),
            );
            numbers.push(number.clone());
            rendered.push(CanonicalMarkdownSection {
                number,
                heading: &section.heading,
                body: &section.body,
            });
        }
        canonical_markdown(&self.entity_path, &self.title, &rendered)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BootstrapPacket {
    project_path: HierarchyPath,
    project_folder_name: String,
    packet_digest: ContentDigest,
    documents: Vec<BootstrapDocument>,
    manifest_content: Option<String>,
}

impl BootstrapPacket {
    pub(super) fn read(project_folder: &Path) -> Result<Self, BootstrapError> {
        let metadata =
            fs::symlink_metadata(project_folder).map_err(|source| BootstrapError::Read {
                path: project_folder.to_path_buf(),
                source,
            })?;
        if metadata.file_type().is_symlink() {
            return Err(BootstrapError::Symlink(project_folder.to_path_buf()));
        }
        if !metadata.is_dir() {
            return Err(BootstrapError::InvalidRoot);
        }
        let folder_name = project_folder
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or(BootstrapError::InvalidRoot)?;
        let (project_path, _) = parse_project_folder(folder_name)?;
        let mut entries = Vec::new();
        collect_entries(project_folder, project_folder, &mut entries)?;
        Self::from_entries(folder_name.to_owned(), project_path, entries)
    }

    pub(super) fn from_entries(
        project_folder_name: String,
        project_path: HierarchyPath,
        mut entries: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, BootstrapError> {
        let (parsed_project, _) = parse_project_folder(&project_folder_name)?;
        if parsed_project != project_path {
            return Err(BootstrapError::InvalidRoot);
        }
        entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        let mut seen_paths = BTreeSet::new();
        let mut seen_entities = BTreeSet::new();
        let mut documents = Vec::with_capacity(entries.len());
        let mut digest_input = Vec::new();
        let mut manifest_content = None;
        for (relative_path, bytes) in entries {
            validate_relative_path(&relative_path)?;
            if !seen_paths.insert(relative_path.clone()) {
                return Err(BootstrapError::DuplicatePath(relative_path));
            }
            append_digest_part(&mut digest_input, relative_path.as_bytes());
            append_digest_part(&mut digest_input, &bytes);
            if relative_path == "manifest.json" {
                manifest_content = Some(
                    String::from_utf8(bytes)
                        .map_err(|_| BootstrapError::InvalidUtf8(relative_path))?,
                );
                continue;
            }
            let entity_path =
                parse_document_file(&project_folder_name, &project_path, &relative_path)?;
            if !seen_entities.insert(entity_path.clone()) {
                return Err(BootstrapError::DuplicateEntity(entity_path));
            }
            let content = String::from_utf8(bytes.clone())
                .map_err(|_| BootstrapError::InvalidUtf8(relative_path.clone()))?;
            let (title, sections) =
                parse_markdown_document(&relative_path, &entity_path, &content)?;
            if entity_path.kind() != EntityKind::Project {
                let expected_slug = slugify(title.as_str());
                let actual_slug = file_slug(&relative_path, entity_path.kind())?;
                if actual_slug != expected_slug {
                    return Err(BootstrapError::InvalidFileName(relative_path));
                }
            }
            let document = BootstrapDocument {
                relative_path,
                entity_path,
                title,
                sections,
                normalized_content: content,
            };
            if document.normalized_content != document.canonical_markdown() {
                return Err(BootstrapError::NonCanonicalMarkdown(
                    document.relative_path.clone(),
                ));
            }
            documents.push(document);
        }
        let project_count = documents
            .iter()
            .filter(|document| document.entity_path.kind() == EntityKind::Project)
            .count();
        match project_count {
            0 => return Err(BootstrapError::MissingProject),
            1 => {}
            _ => return Err(BootstrapError::MultipleProjects),
        }
        let all_paths = documents
            .iter()
            .map(|document| document.entity_path.clone())
            .collect::<BTreeSet<_>>();
        for document in &documents {
            if document.entity_path != project_path
                && document
                    .entity_path
                    .parent()
                    .is_none_or(|parent| !all_paths.contains(&parent))
            {
                return Err(BootstrapError::MissingAncestor(
                    document.entity_path.clone(),
                ));
            }
        }
        Ok(Self {
            project_path,
            project_folder_name,
            packet_digest: ContentDigest::parse(sha256::digest_hex(&digest_input))
                .expect("sha256 helper emits a canonical digest"),
            documents,
            manifest_content,
        })
    }

    pub(super) const fn project_path(&self) -> &HierarchyPath {
        &self.project_path
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.packet_digest
    }

    pub(super) fn documents(&self) -> &[BootstrapDocument] {
        &self.documents
    }

    pub(super) fn project_folder_name(&self) -> &str {
        &self.project_folder_name
    }

    pub(super) fn entries(&self) -> Vec<(String, Vec<u8>)> {
        let mut entries = self
            .documents
            .iter()
            .map(|document| {
                (
                    document.relative_path.clone(),
                    document.normalized_content.as_bytes().to_vec(),
                )
            })
            .collect::<Vec<_>>();
        if let Some(manifest_content) = &self.manifest_content {
            entries.push((
                "manifest.json".to_owned(),
                manifest_content.as_bytes().to_vec(),
            ));
        }
        entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        entries
    }

    pub(super) fn manifest_bytes(&self) -> Option<&[u8]> {
        self.manifest_content.as_deref().map(str::as_bytes)
    }

    #[cfg(test)]
    pub(super) fn reparse_canonical(&self) -> Result<Self, BootstrapError> {
        Self::from_entries(
            self.project_folder_name.clone(),
            self.project_path.clone(),
            self.entries(),
        )
    }
}

fn append_digest_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

fn collect_entries(
    root: &Path,
    directory: &Path,
    output: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), BootstrapError> {
    let entries = fs::read_dir(directory).map_err(|source| BootstrapError::Read {
        path: directory.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| BootstrapError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|source| BootstrapError::Read {
            path: path.clone(),
            source,
        })?;
        if metadata.file_type().is_symlink() {
            return Err(BootstrapError::Symlink(path));
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| BootstrapError::InvalidRoot)?;
        let relative = relative
            .to_str()
            .ok_or_else(|| BootstrapError::NonUtf8Path(relative.to_path_buf()))?
            .replace(std::path::MAIN_SEPARATOR, "/");
        validate_relative_path(&relative)?;
        if metadata.is_dir() {
            if !matches!(
                relative.as_str(),
                "initiatives" | "sequences" | "cycles" | "tasks"
            ) {
                return Err(BootstrapError::UnknownEntry(relative));
            }
            collect_entries(root, &path, output)?;
        } else if metadata.is_file() {
            let bytes = fs::read(&path).map_err(|source| BootstrapError::Read {
                path: path.clone(),
                source,
            })?;
            output.push((relative, bytes));
        } else {
            return Err(BootstrapError::UnknownEntry(relative));
        }
    }
    Ok(())
}

fn validate_relative_path(path: &str) -> Result<(), BootstrapError> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.split('/').any(|component| {
            component.is_empty() || matches!(component, "." | "..") || component.contains('\0')
        })
    {
        return Err(BootstrapError::InvalidRelativePath(path.to_owned()));
    }
    Ok(())
}

fn parse_project_folder(folder: &str) -> Result<(HierarchyPath, &str), BootstrapError> {
    let (project, slug) = folder.split_once('-').ok_or(BootstrapError::InvalidRoot)?;
    if !canonical_slug(slug) {
        return Err(BootstrapError::InvalidRoot);
    }
    let path = HierarchyPath::parse(project).map_err(|_| BootstrapError::InvalidRoot)?;
    if path.kind() != EntityKind::Project {
        return Err(BootstrapError::InvalidRoot);
    }
    Ok((path, slug))
}

fn canonical_slug(slug: &str) -> bool {
    !slug.is_empty()
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && !slug.contains("--")
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub(super) fn parse_document_file(
    folder_name: &str,
    project_path: &HierarchyPath,
    relative_path: &str,
) -> Result<HierarchyPath, BootstrapError> {
    if relative_path == format!("{folder_name}-directive.md") {
        return Ok(project_path.clone());
    }
    let (directory, file_name) = relative_path
        .split_once('/')
        .ok_or_else(|| BootstrapError::UnknownEntry(relative_path.to_owned()))?;
    if file_name.contains('/')
        || Path::new(file_name).extension() != Some(std::ffi::OsStr::new("md"))
    {
        return Err(BootstrapError::UnknownEntry(relative_path.to_owned()));
    }
    let (kind, component_count) = match directory {
        "initiatives" => (EntityKind::Initiative, 2),
        "sequences" => (EntityKind::Sequence, 3),
        "cycles" => (EntityKind::Cycle, 4),
        "tasks" => (EntityKind::Task, 5),
        _ => return Err(BootstrapError::UnknownEntry(relative_path.to_owned())),
    };
    let stem = file_name
        .strip_suffix(".md")
        .ok_or_else(|| BootstrapError::InvalidFileName(relative_path.to_owned()))?;
    let tokens = stem.split('-').collect::<Vec<_>>();
    if tokens.len() <= component_count {
        return Err(BootstrapError::InvalidFileName(relative_path.to_owned()));
    }
    let slug = tokens[component_count..].join("-");
    if !canonical_slug(&slug) {
        return Err(BootstrapError::InvalidFileName(relative_path.to_owned()));
    }
    let path = HierarchyPath::parse(&tokens[..component_count].join("/"))
        .map_err(|_| BootstrapError::InvalidFileName(relative_path.to_owned()))?;
    if path.kind() != kind
        || path
            .to_string()
            .split('/')
            .next()
            .is_none_or(|project| project != project_path.to_string())
    {
        return Err(BootstrapError::InvalidFileName(relative_path.to_owned()));
    }
    Ok(path)
}

fn file_slug(path: &str, kind: EntityKind) -> Result<String, BootstrapError> {
    let file = path
        .rsplit('/')
        .next()
        .and_then(|file| file.strip_suffix(".md"))
        .ok_or_else(|| BootstrapError::InvalidFileName(path.to_owned()))?;
    let component_count = match kind {
        EntityKind::Project => 1,
        EntityKind::Initiative => 2,
        EntityKind::Sequence => 3,
        EntityKind::Cycle => 4,
        EntityKind::Task => 5,
    };
    Ok(file
        .split('-')
        .skip(component_count)
        .collect::<Vec<_>>()
        .join("-"))
}

pub(super) fn slugify(title: &str) -> String {
    let mut output = String::new();
    let mut separator = false;
    for character in title.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            if separator && !output.is_empty() {
                output.push('-');
            }
            output.push(character);
            separator = false;
        } else {
            separator = true;
        }
    }
    output
}

fn parse_markdown_document(
    relative_path: &str,
    entity_path: &HierarchyPath,
    content: &str,
) -> Result<(Title, Vec<BootstrapSection>), BootstrapError> {
    if content.contains('\r') {
        return Err(BootstrapError::NonCanonicalMarkdown(
            relative_path.to_owned(),
        ));
    }
    let lines = content.split('\n').collect::<Vec<_>>();
    let first = lines.first().ok_or_else(|| BootstrapError::H1Mismatch {
        relative_path: relative_path.to_owned(),
        expected: entity_path.clone(),
    })?;
    let h1_prefix = format!("# {entity_path} ");
    let authored_title =
        first
            .strip_prefix(&h1_prefix)
            .ok_or_else(|| BootstrapError::H1Mismatch {
                relative_path: relative_path.to_owned(),
                expected: entity_path.clone(),
            })?;
    let title = Title::normalize(authored_title.to_owned())
        .map_err(|_| BootstrapError::NonCanonicalTitle(relative_path.to_owned()))?;
    if title.as_str() != authored_title {
        return Err(BootstrapError::NonCanonicalTitle(relative_path.to_owned()));
    }

    let mut sections = Vec::new();
    let mut current: Option<ParsedOpenSection> = None;
    let mut section_stack: Vec<usize> = Vec::new();
    let mut section_numbers: Vec<Vec<u32>> = Vec::new();
    let mut next_ordinal: BTreeMap<Vec<u32>, u32> = BTreeMap::new();
    let mut in_fence = false;
    for (index, line) in lines.iter().enumerate().skip(1) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
        let heading = if in_fence {
            None
        } else {
            parse_section_heading(line, relative_path)?
        };
        let Some((depth, number, heading)) = heading else {
            if current.is_none() && !line.trim().is_empty() {
                return Err(BootstrapError::TextOutsideGrammar(relative_path.to_owned()));
            }
            continue;
        };
        if let Some(open) = current.take() {
            sections.push(finish_section(&open, &lines, index));
        }
        if depth > section_stack.len() + 1 {
            return Err(BootstrapError::SkippedDepth(relative_path.to_owned()));
        }
        section_stack.truncate(depth.saturating_sub(1));
        let parent_index = if depth == 1 {
            None
        } else {
            section_stack.get(depth - 2).copied()
        };
        let parent_number = parent_index
            .and_then(|parent| section_numbers.get(parent))
            .cloned()
            .unwrap_or_default();
        if number.get(..number.len().saturating_sub(1)) != Some(parent_number.as_slice()) {
            return Err(BootstrapError::NonContiguousOrdinal(
                relative_path.to_owned(),
            ));
        }
        let ordinal = *number
            .last()
            .ok_or_else(|| BootstrapError::MalformedHeading(relative_path.to_owned()))?;
        let expected = next_ordinal.entry(parent_number).or_insert(1);
        if ordinal != *expected {
            return Err(BootstrapError::NonContiguousOrdinal(
                relative_path.to_owned(),
            ));
        }
        *expected += 1;
        let section_index = sections.len();
        if section_stack.len() == depth - 1 {
            section_stack.push(section_index);
        } else {
            section_stack[depth - 1] = section_index;
        }
        section_numbers.push(number.clone());
        current = Some(ParsedOpenSection {
            heading,
            parent_index,
            ordinal,
            body_start: index + 1,
        });
    }
    if in_fence {
        return Err(BootstrapError::TextOutsideGrammar(relative_path.to_owned()));
    }
    if let Some(open) = current {
        sections.push(finish_section(&open, &lines, lines.len()));
    }
    if sections.is_empty() {
        return Err(BootstrapError::EmptySections(relative_path.to_owned()));
    }
    Ok((title, sections))
}

#[derive(Debug)]
struct ParsedOpenSection {
    heading: Title,
    parent_index: Option<usize>,
    ordinal: u32,
    body_start: usize,
}

fn parse_section_heading(
    line: &str,
    relative_path: &str,
) -> Result<Option<(usize, Vec<u32>, Title)>, BootstrapError> {
    if !line.starts_with('#') {
        return Ok(None);
    }
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    if level < 2 || line.as_bytes().get(level) != Some(&b' ') {
        return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
    }
    let authored = &line[level + 1..];
    let (number, heading) = authored
        .split_once(". ")
        .ok_or_else(|| BootstrapError::MalformedHeading(relative_path.to_owned()))?;
    let components = number
        .split('.')
        .map(|component| {
            if component.len() != 2 || !component.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
            }
            let value = component
                .parse::<u32>()
                .map_err(|_| BootstrapError::MalformedHeading(relative_path.to_owned()))?;
            if value == 0 || format!("{value:02}") != component {
                return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
            }
            Ok(value)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if components.len() != level - 1 {
        return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
    }
    let normalized = Title::normalize(heading.to_owned())
        .map_err(|_| BootstrapError::NonCanonicalTitle(relative_path.to_owned()))?;
    if normalized.as_str() != heading {
        return Err(BootstrapError::NonCanonicalTitle(relative_path.to_owned()));
    }
    Ok(Some((level - 1, components, normalized)))
}

fn finish_section(open: &ParsedOpenSection, lines: &[&str], body_end: usize) -> BootstrapSection {
    let mut start = open.body_start;
    let mut end = body_end;
    while start < end && lines[start].trim().is_empty() {
        start += 1;
    }
    while end > start && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let body = Body::normalize(lines[start..end].join("\n"))
        .expect("UTF-8 Markdown body contains only permitted controls");
    BootstrapSection {
        parent_index: open.parent_index,
        ordinal: open.ordinal,
        heading: open.heading.clone(),
        body,
        kind: infer_section_kind(open.heading.as_str()),
    }
}

fn infer_section_kind(heading: &str) -> SectionKind {
    match heading.to_ascii_lowercase().as_str() {
        value if value.contains("purpose") => SectionKind::Purpose,
        value if value.contains("objective") || value.contains("outcome") => SectionKind::Objective,
        value if value.contains("scope") || value.contains("work") => SectionKind::Scope,
        value if value.contains("constraint") || value.contains("invariant") => {
            SectionKind::Constraint
        }
        value if value.contains("acceptance") || value.contains("completion") => {
            SectionKind::Acceptance
        }
        value if value.contains("evidence") || value.contains("verification") => {
            SectionKind::Evidence
        }
        value if value.contains("dependenc") => SectionKind::Dependency,
        value if value.contains("return") => SectionKind::ReturnContract,
        _ => SectionKind::Narrative,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedBootstrapImport {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    expected_workspace_sequence: u64,
    packet: BootstrapPacket,
    repository_root: CanonicalRepositoryRoot,
}

impl NormalizedBootstrapImport {
    pub(super) const fn new(
        command_id: CommandId,
        workspace_id: WorkspaceId,
        expected_workspace_sequence: u64,
        packet: BootstrapPacket,
        repository_root: CanonicalRepositoryRoot,
    ) -> Self {
        Self {
            command_id,
            workspace_id,
            expected_workspace_sequence,
            packet,
            repository_root,
        }
    }

    #[cfg(test)]
    pub(super) fn for_test(
        command_id: CommandId,
        workspace_id: WorkspaceId,
        expected_workspace_sequence: u64,
        packet: BootstrapPacket,
    ) -> Self {
        Self::new(
            command_id,
            workspace_id,
            expected_workspace_sequence,
            packet,
            CanonicalRepositoryRoot::normalize("/test/surgeist-repository")
                .expect("test repository root"),
        )
    }

    pub(super) const fn command_id(&self) -> &CommandId {
        &self.command_id
    }

    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub(super) const fn expected_workspace_sequence(&self) -> u64 {
        self.expected_workspace_sequence
    }

    pub(super) const fn packet(&self) -> &BootstrapPacket {
        &self.packet
    }

    pub(super) const fn repository_root(&self) -> &CanonicalRepositoryRoot {
        &self.repository_root
    }
}
