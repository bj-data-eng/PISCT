use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::sha256;

use super::{
    document::{DocumentDraft, SectionContent, SectionKind, SectionPlacement, SectionSnapshot},
    domain::{
        Body, CanonicalRepositoryRoot, CommandId, ContentDigest, SectionId, Title,
        WorkspaceAllocationCursor, WorkspaceDisplayLabel, WorkspaceId, WorkspaceIncarnationId,
        WorkspaceProvenanceKey,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
};

pub(super) const MANIFEST_SCHEMA_VERSION: &str = "pisct:coordination:generated-plans-manifest:v3";
pub(super) const RENDERER_VERSION: &str = "pisct:coordination:planning-renderer:v2";
const SECTION_ID_METADATA_PREFIX: &str = "<!-- pisct:section-id:";
const SECTION_ID_METADATA_SUFFIX: &str = " -->";
const SNAPSHOT_DIGEST_FRAME: &[u8] = b"pisct:coordination:planning-snapshot:v1";
const MAX_PACKET_ENTRIES: usize = 4_096;
const MAX_PACKET_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PACKET_BYTES: u64 = 64 * 1024 * 1024;
const MAX_RELATIVE_PATH_BYTES: usize = 4_096;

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
    MissingManifest,
    InvalidManifest(String),
    ManifestMismatch(String),
    TooManyEntries,
    FileTooLarge(String),
    PacketTooLarge,
    GeneratedTreeMismatch(String),
    MissingProject,
    MultipleProjects,
    H1Mismatch {
        relative_path: String,
        expected: HierarchyPath,
    },
    NonCanonicalTitle(String),
    TextOutsideGrammar(String),
    MalformedHeading(String),
    SkippedDepth(String),
    #[cfg(test)]
    NonContiguousOrdinal(String),
    EmptySections(String),
    NonCanonicalMarkdown(String),
    AllocationContinuity(String),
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
            Self::MissingManifest => {
                formatter.write_str("bootstrap packet is missing required manifest.json")
            }
            Self::InvalidManifest(reason) => {
                write!(formatter, "bootstrap manifest is invalid: {reason}")
            }
            Self::ManifestMismatch(reason) => {
                write!(
                    formatter,
                    "bootstrap manifest does not match its packet: {reason}"
                )
            }
            Self::TooManyEntries => formatter.write_str("bootstrap packet has too many entries"),
            Self::FileTooLarge(path) => {
                write!(formatter, "bootstrap file exceeds its byte bound: {path}")
            }
            Self::PacketTooLarge => {
                formatter.write_str("bootstrap packet exceeds its total byte bound")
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
            #[cfg(test)]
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
            Self::AllocationContinuity(reason) => {
                write!(
                    formatter,
                    "bootstrap allocations do not form a complete allocation prefix: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for BootstrapError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum RetiredDisposition {
    Archived,
    PlanningRejected,
}

impl RetiredDisposition {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Archived => "archived",
            Self::PlanningRejected => "planning_rejected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RetiredAllocation {
    path: HierarchyPath,
    disposition: RetiredDisposition,
}

impl RetiredAllocation {
    pub(super) const fn new(path: HierarchyPath, disposition: RetiredDisposition) -> Self {
        Self { path, disposition }
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn disposition(&self) -> RetiredDisposition {
        self.disposition
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GeneratedPlansManifest {
    pub(super) schema_version: String,
    pub(super) renderer_version: String,
    pub(super) project_path: HierarchyPath,
    pub(super) project_folder: String,
    pub(super) snapshot_content_digest: ContentDigest,
    pub(super) retired_allocations: Vec<RetiredAllocation>,
    pub(super) documents: Vec<ManifestDocument>,
    pub(super) files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestDocument {
    pub(super) path: HierarchyPath,
    pub(super) revision_path: RevisionPath,
    pub(super) revision_content_digest: ContentDigest,
    pub(super) generated_path: String,
    pub(super) generated_digest: ContentDigest,
    pub(super) sections: Vec<ManifestSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestSection {
    pub(super) section_id: String,
    pub(super) kind: SectionKind,
    pub(super) heading: String,
    pub(super) body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestFile {
    pub(super) path: String,
    pub(super) digest: ContentDigest,
}

impl GeneratedPlansManifest {
    fn parse(bytes: &[u8]) -> Result<Self, BootstrapError> {
        let manifest = serde_json::from_slice::<Self>(bytes)
            .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?;
        if manifest.schema_version != MANIFEST_SCHEMA_VERSION {
            return Err(BootstrapError::InvalidManifest(format!(
                "schema_version must be exactly '{MANIFEST_SCHEMA_VERSION}'"
            )));
        }
        if manifest.renderer_version != RENDERER_VERSION {
            return Err(BootstrapError::InvalidManifest(format!(
                "renderer_version must be exactly '{RENDERER_VERSION}'"
            )));
        }
        if !manifest
            .retired_allocations
            .windows(2)
            .all(|entries| entries[0].path < entries[1].path)
        {
            return Err(BootstrapError::InvalidManifest(
                "retired_allocations must be strictly sorted by canonical path".into(),
            ));
        }
        if !manifest.documents.windows(2).all(|documents| {
            documents[0].generated_path.as_bytes() < documents[1].generated_path.as_bytes()
        }) {
            return Err(BootstrapError::InvalidManifest(
                "documents must be strictly sorted by generated_path".into(),
            ));
        }
        if !manifest
            .files
            .windows(2)
            .all(|files| files[0].path.as_bytes() < files[1].path.as_bytes())
        {
            return Err(BootstrapError::InvalidManifest(
                "files must be strictly sorted by path".into(),
            ));
        }
        Ok(manifest)
    }

    pub(super) fn retired_allocations(&self) -> &[RetiredAllocation] {
        &self.retired_allocations
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BootstrapSection {
    section_id: SectionId,
    parent_index: Option<usize>,
    ordinal: u32,
    heading: Title,
    body: Body,
    kind: SectionKind,
}

impl BootstrapSection {
    pub(super) fn for_rendering(
        section_id: SectionId,
        parent_index: Option<usize>,
        ordinal: u32,
        heading: Title,
        body: Body,
        kind: SectionKind,
    ) -> Self {
        Self {
            section_id,
            parent_index,
            ordinal,
            heading,
            body,
            kind,
        }
    }

    pub(super) const fn section_id(&self) -> &SectionId {
        &self.section_id
    }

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
        planning_markdown(&self.entity_path, &self.title, &self.sections)
    }
}

pub(super) fn planning_markdown(
    path: &HierarchyPath,
    title: &Title,
    sections: &[BootstrapSection],
) -> String {
    let mut output = format!("# {path} {}\n", title.as_str());
    let mut depths = Vec::with_capacity(sections.len());
    for section in sections {
        let depth = section.parent_index.map_or(1, |parent| depths[parent] + 1);
        depths.push(depth);
        output.push('\n');
        output.push_str(SECTION_ID_METADATA_PREFIX);
        output.push_str(section.section_id.as_str());
        output.push_str(SECTION_ID_METADATA_SUFFIX);
        output.push('\n');
        output.push_str(&"#".repeat(depth + 1));
        output.push(' ');
        output.push_str(section.heading.as_str());
        output.push('\n');
        if !section.body.as_str().is_empty() {
            output.push('\n');
            output.push_str(section.body.as_str());
            output.push('\n');
        }
    }
    output
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BootstrapPacket {
    project_path: HierarchyPath,
    project_folder_name: String,
    packet_digest: ContentDigest,
    documents: Vec<BootstrapDocument>,
    manifest_content: String,
    manifest: GeneratedPlansManifest,
    // Only the manifest-less unit-fixture constructor can set this; production
    // packets always arrive through strict manifest-v3 normalization.
    #[cfg(test)]
    #[serde(default)]
    synthesized_test_manifest: bool,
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
        let mut total_bytes = 0;
        collect_entries(
            project_folder,
            project_folder,
            &mut entries,
            &mut total_bytes,
        )?;
        Self::normalize_entries(folder_name.to_owned(), project_path, entries)
    }

    #[cfg(test)]
    pub(super) fn from_entries(
        project_folder_name: String,
        project_path: HierarchyPath,
        mut entries: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, BootstrapError> {
        let synthesized_test_manifest = !entries
            .iter()
            .any(|(relative_path, _)| relative_path == "manifest.json");
        if synthesized_test_manifest {
            let documents = normalize_documents_for_manifest(
                &project_folder_name,
                &project_path,
                entries.clone(),
            )?;
            entries = documents
                .iter()
                .map(|document| {
                    let rendered = document.canonical_markdown();
                    (document.relative_path.clone(), rendered.into_bytes())
                })
                .collect();
            let manifest = manifest_for_bootstrap_documents(
                &project_folder_name,
                &project_path,
                &documents,
                Vec::new(),
            )?;
            entries.push((
                "manifest.json".to_owned(),
                serde_json::to_vec(&manifest)
                    .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?,
            ));
        }
        let mut packet = Self::normalize_entries(project_folder_name, project_path, entries)?;
        packet.synthesized_test_manifest = synthesized_test_manifest;
        Ok(packet)
    }

    fn normalize_entries(
        project_folder_name: String,
        project_path: HierarchyPath,
        mut entries: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, BootstrapError> {
        let (parsed_project, _) = parse_project_folder(&project_folder_name)?;
        if parsed_project != project_path {
            return Err(BootstrapError::InvalidRoot);
        }
        if entries.len() > MAX_PACKET_ENTRIES {
            return Err(BootstrapError::TooManyEntries);
        }
        entries.iter().try_fold(0_u64, |total, (path, bytes)| {
            if path.len() > MAX_RELATIVE_PATH_BYTES {
                return Err(BootstrapError::InvalidRelativePath(path.clone()));
            }
            let file_bytes = u64::try_from(bytes.len())
                .map_err(|_| BootstrapError::FileTooLarge(path.clone()))?;
            if file_bytes > MAX_PACKET_FILE_BYTES {
                return Err(BootstrapError::FileTooLarge(path.clone()));
            }
            total
                .checked_add(file_bytes)
                .filter(|value| *value <= MAX_PACKET_BYTES)
                .ok_or(BootstrapError::PacketTooLarge)
        })?;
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
        let manifest_content = manifest_content.ok_or(BootstrapError::MissingManifest)?;
        let manifest = GeneratedPlansManifest::parse(manifest_content.as_bytes())?;
        let all_paths = documents
            .iter()
            .map(|document| document.entity_path.clone())
            .collect::<BTreeSet<_>>();
        let retired_paths = manifest
            .retired_allocations
            .iter()
            .map(|allocation| allocation.path.clone())
            .collect::<BTreeSet<_>>();
        if let Some(path) = all_paths.intersection(&retired_paths).next() {
            return Err(BootstrapError::InvalidManifest(format!(
                "path '{path}' is both an active document and a retired allocation"
            )));
        }
        validate_packet_manifest(
            &project_folder_name,
            &project_path,
            &documents,
            &manifest_content,
            &manifest,
        )?;
        Ok(Self {
            project_path,
            project_folder_name,
            packet_digest: ContentDigest::parse(sha256::digest_hex(&digest_input))
                .expect("sha256 helper emits a canonical digest"),
            documents,
            manifest_content,
            manifest,
            #[cfg(test)]
            synthesized_test_manifest: false,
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
        entries.push((
            "manifest.json".to_owned(),
            self.manifest_content.as_bytes().to_vec(),
        ));
        entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        entries
    }

    #[cfg(test)]
    pub(super) fn manifest_bytes(&self) -> &[u8] {
        self.manifest_content.as_bytes()
    }

    pub(super) fn retired_allocations(&self) -> &[RetiredAllocation] {
        self.manifest.retired_allocations()
    }

    #[cfg(test)]
    pub(super) const fn has_synthesized_test_manifest(&self) -> bool {
        self.synthesized_test_manifest
    }

    pub(super) fn reparse_canonical(&self) -> Result<Self, BootstrapError> {
        let packet = Self::normalize_entries(
            self.project_folder_name.clone(),
            self.project_path.clone(),
            self.entries(),
        )?;
        #[cfg(test)]
        let packet = {
            let mut packet = packet;
            packet.synthesized_test_manifest = self.synthesized_test_manifest;
            packet
        };
        Ok(packet)
    }
}

fn validate_packet_manifest(
    project_folder_name: &str,
    project_path: &HierarchyPath,
    documents: &[BootstrapDocument],
    manifest_content: &str,
    manifest: &GeneratedPlansManifest,
) -> Result<(), BootstrapError> {
    let expected = manifest_for_bootstrap_documents(
        project_folder_name,
        project_path,
        documents,
        manifest.retired_allocations.clone(),
    )?;
    if manifest != &expected {
        return Err(BootstrapError::ManifestMismatch(
            "typed document, revision, section, file, path, digest, or snapshot evidence differs"
                .into(),
        ));
    }
    let canonical = serde_json::to_vec(&expected)
        .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?;
    if canonical != manifest_content.as_bytes() {
        return Err(BootstrapError::ManifestMismatch(
            "manifest JSON is not in canonical generated form".into(),
        ));
    }
    Ok(())
}

pub(super) fn manifest_for_snapshot(
    project_path: &HierarchyPath,
    project_folder: String,
    snapshot_content_digest: ContentDigest,
    retired_allocations: Vec<RetiredAllocation>,
    documents: Vec<ManifestDocument>,
) -> GeneratedPlansManifest {
    let files = documents
        .iter()
        .map(|document| ManifestFile {
            path: document.generated_path.clone(),
            digest: document.generated_digest.clone(),
        })
        .collect();
    GeneratedPlansManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_owned(),
        renderer_version: RENDERER_VERSION.to_owned(),
        project_path: project_path.clone(),
        project_folder,
        snapshot_content_digest,
        retired_allocations,
        documents,
        files,
    }
}

fn manifest_for_bootstrap_documents(
    project_folder_name: &str,
    project_path: &HierarchyPath,
    documents: &[BootstrapDocument],
    retired_allocations: Vec<RetiredAllocation>,
) -> Result<GeneratedPlansManifest, BootstrapError> {
    let project_document = documents
        .iter()
        .find(|document| document.entity_path == *project_path)
        .ok_or(BootstrapError::MissingProject)?;
    let expected_slug = project_title_slug(project_document.title.as_str())?;
    let expected_folder_name = format!("{project_path}-{expected_slug}");
    if project_folder_name != expected_folder_name {
        return Err(BootstrapError::ManifestMismatch(format!(
            "project folder is '{project_folder_name}', expected '{expected_folder_name}'"
        )));
    }
    let project_folder = format!("plans/{project_folder_name}");
    let mut manifest_documents = Vec::with_capacity(documents.len());
    let mut selections = Vec::with_capacity(documents.len());
    for document in documents {
        let draft = bootstrap_document_draft(document, 0)?;
        let revision_path = RevisionPath::parse(&format!("{}/V01", document.entity_path))
            .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?;
        let revision_content_digest = draft
            .content_digest()
            .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?;
        let generated_path = format!("{project_folder}/{}", document.relative_path);
        let generated_digest =
            ContentDigest::parse(sha256::digest_hex(document.normalized_content.as_bytes()))
                .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?;
        let sections = draft
            .ordered_sections()
            .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?
            .into_iter()
            .map(|section| ManifestSection {
                section_id: section.section_id().to_string(),
                kind: section.kind(),
                heading: section.heading().as_str().to_owned(),
                body: section.body().as_str().to_owned(),
            })
            .collect();
        selections.push((
            document.entity_path.clone(),
            revision_path.clone(),
            revision_content_digest.clone(),
        ));
        manifest_documents.push(ManifestDocument {
            path: document.entity_path.clone(),
            revision_path,
            revision_content_digest,
            generated_path,
            generated_digest,
            sections,
        });
    }
    manifest_documents.sort_by(|left, right| {
        left.generated_path
            .as_bytes()
            .cmp(right.generated_path.as_bytes())
    });
    let snapshot_content_digest = planning_snapshot_digest(project_path, &mut selections);
    Ok(manifest_for_snapshot(
        project_path,
        project_folder,
        snapshot_content_digest,
        retired_allocations,
        manifest_documents,
    ))
}

pub(super) fn planning_snapshot_digest(
    scope: &HierarchyPath,
    revisions: &mut [(HierarchyPath, RevisionPath, ContentDigest)],
) -> ContentDigest {
    revisions
        .sort_by(|left, right| (&left.0, &left.1, &left.2).cmp(&(&right.0, &right.1, &right.2)));
    let mut framed = Vec::new();
    append_digest_part(&mut framed, SNAPSHOT_DIGEST_FRAME);
    append_digest_part(&mut framed, scope.to_string().as_bytes());
    framed.extend_from_slice(
        &u64::try_from(revisions.len())
            .unwrap_or(u64::MAX)
            .to_be_bytes(),
    );
    for (entity_path, revision_path, content_digest) in revisions {
        append_digest_part(&mut framed, entity_path.to_string().as_bytes());
        append_digest_part(&mut framed, revision_path.to_string().as_bytes());
        append_digest_part(&mut framed, content_digest.as_str().as_bytes());
    }
    ContentDigest::parse(sha256::digest_hex(&framed))
        .expect("sha256 helper emits a canonical digest")
}

fn bootstrap_document_draft(
    document: &BootstrapDocument,
    event_sequence: u64,
) -> Result<DocumentDraft, BootstrapError> {
    let mut section_ids = Vec::with_capacity(document.sections.len());
    let mut sections = Vec::with_capacity(document.sections.len());
    for section in &document.sections {
        let section_id = section.section_id.clone();
        let parent_id = section
            .parent_index
            .and_then(|index| section_ids.get(index).cloned());
        sections.push(SectionSnapshot::new(
            section_id.clone(),
            section
                .placement(parent_id)
                .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))?,
            section.content(),
            false,
            event_sequence,
        ));
        section_ids.push(section_id);
    }
    DocumentDraft::from_parts(document.title.clone(), 0, sections)
        .map_err(|error| BootstrapError::InvalidManifest(error.to_string()))
}

fn project_title_slug(title: &str) -> Result<String, BootstrapError> {
    let title = title
        .strip_suffix(" Directive")
        .or_else(|| (title == "Directive").then_some(""))
        .unwrap_or(title);
    let slug = slugify(title);
    if slug.is_empty() {
        return Err(BootstrapError::ManifestMismatch(
            "project title has no canonical folder slug".into(),
        ));
    }
    Ok(slug)
}

#[cfg(test)]
fn normalize_documents_for_manifest(
    project_folder_name: &str,
    project_path: &HierarchyPath,
    mut entries: Vec<(String, Vec<u8>)>,
) -> Result<Vec<BootstrapDocument>, BootstrapError> {
    entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    let mut seen_paths = BTreeSet::new();
    let mut seen_entities = BTreeSet::new();
    let mut documents = Vec::new();
    for (relative_path, bytes) in entries {
        validate_relative_path(&relative_path)?;
        if relative_path == "manifest.json" {
            continue;
        }
        if !seen_paths.insert(relative_path.clone()) {
            return Err(BootstrapError::DuplicatePath(relative_path));
        }
        let entity_path = parse_document_file(project_folder_name, project_path, &relative_path)?;
        if !seen_entities.insert(entity_path.clone()) {
            return Err(BootstrapError::DuplicateEntity(entity_path));
        }
        let content = String::from_utf8(bytes)
            .map_err(|_| BootstrapError::InvalidUtf8(relative_path.clone()))?;
        let typed_markdown = content.contains(SECTION_ID_METADATA_PREFIX);
        let (title, sections) = if typed_markdown {
            parse_markdown_document(&relative_path, &entity_path, &content)?
        } else {
            parse_numbered_test_markdown_document(&relative_path, &entity_path, &content)?
        };
        if entity_path.kind() != EntityKind::Project
            && file_slug(&relative_path, entity_path.kind())? != slugify(title.as_str())
        {
            return Err(BootstrapError::InvalidFileName(relative_path));
        }
        let mut document = BootstrapDocument {
            relative_path,
            entity_path,
            title,
            sections,
            normalized_content: content,
        };
        if !typed_markdown {
            document.normalized_content = document.canonical_markdown();
        }
        if typed_markdown && document.normalized_content != document.canonical_markdown() {
            return Err(BootstrapError::NonCanonicalMarkdown(
                document.relative_path.clone(),
            ));
        }
        documents.push(document);
    }
    Ok(documents)
}

#[cfg(test)]
fn parse_numbered_test_markdown_document(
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
    let mut current: Option<TestOpenSection> = None;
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
            parse_numbered_test_heading(line, relative_path)?
        };
        let Some((depth, number, heading)) = heading else {
            if current.is_none() && !line.trim().is_empty() {
                return Err(BootstrapError::TextOutsideGrammar(relative_path.to_owned()));
            }
            continue;
        };
        if let Some(open) = current.take() {
            sections.push(finish_test_source_section(
                relative_path,
                &open,
                &lines,
                index,
                sections.len(),
            ));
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
        section_numbers.push(number);
        current = Some(TestOpenSection {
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
        sections.push(finish_test_source_section(
            relative_path,
            &open,
            &lines,
            lines.len(),
            sections.len(),
        ));
    }
    if sections.is_empty() {
        return Err(BootstrapError::EmptySections(relative_path.to_owned()));
    }
    Ok((title, sections))
}

#[cfg(test)]
struct TestOpenSection {
    heading: Title,
    parent_index: Option<usize>,
    ordinal: u32,
    body_start: usize,
}

#[cfg(test)]
fn parse_numbered_test_heading(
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

#[cfg(test)]
fn finish_test_source_section(
    relative_path: &str,
    open: &TestOpenSection,
    lines: &[&str],
    body_end: usize,
    section_index: usize,
) -> BootstrapSection {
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
        section_id: deterministic_test_section_id(
            relative_path,
            section_index,
            open.heading.as_str(),
            body.as_str(),
        ),
        parent_index: open.parent_index,
        ordinal: open.ordinal,
        heading: open.heading.clone(),
        body,
        kind: infer_section_kind(open.heading.as_str()),
    }
}

#[cfg(test)]
fn deterministic_test_section_id(
    relative_path: &str,
    section_index: usize,
    heading: &str,
    body: &str,
) -> SectionId {
    let digest = sha256::digest_hex(
        format!("{relative_path}\0{section_index}\0{heading}\0{body}").as_bytes(),
    );
    let digest = digest
        .strip_prefix("sha256:")
        .expect("sha256 helper emits its canonical prefix");
    let value = format!(
        "{}-{}-7{}-8{}-{}",
        &digest[0..8],
        &digest[8..12],
        &digest[12..15],
        &digest[15..18],
        &digest[18..30],
    );
    SectionId::parse(value).expect("derived test section identity is canonical UUIDv7")
}

fn append_digest_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

fn collect_entries(
    root: &Path,
    directory: &Path,
    output: &mut Vec<(String, Vec<u8>)>,
    total_bytes: &mut u64,
) -> Result<(), BootstrapError> {
    let directory_metadata =
        fs::symlink_metadata(directory).map_err(|source| BootstrapError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
    if directory_metadata.file_type().is_symlink() {
        return Err(BootstrapError::Symlink(directory.to_path_buf()));
    }
    if !directory_metadata.is_dir() {
        return Err(BootstrapError::InvalidRoot);
    }
    #[cfg(unix)]
    let directory_handle = {
        let handle = fs::File::open(directory).map_err(|source| BootstrapError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
        let opened = handle.metadata().map_err(|source| BootstrapError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
        if !same_file_identity(&directory_metadata, &opened) {
            return Err(changed_path(directory));
        }
        handle
    };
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
        if relative.len() > MAX_RELATIVE_PATH_BYTES {
            return Err(BootstrapError::InvalidRelativePath(relative));
        }
        if metadata.is_dir() {
            if !matches!(
                relative.as_str(),
                "initiatives" | "sequences" | "cycles" | "tasks"
            ) {
                return Err(BootstrapError::UnknownEntry(relative));
            }
            collect_entries(root, &path, output, total_bytes)?;
        } else if metadata.is_file() {
            if output.len() == MAX_PACKET_ENTRIES {
                return Err(BootstrapError::TooManyEntries);
            }
            if metadata.len() > MAX_PACKET_FILE_BYTES {
                return Err(BootstrapError::FileTooLarge(relative));
            }
            let file = fs::File::open(&path).map_err(|source| BootstrapError::Read {
                path: path.clone(),
                source,
            })?;
            let opened_metadata = file.metadata().map_err(|source| BootstrapError::Read {
                path: path.clone(),
                source,
            })?;
            if !opened_metadata.is_file() || !same_file_identity(&metadata, &opened_metadata) {
                return Err(changed_path(&path));
            }
            let remaining_packet_bytes = MAX_PACKET_BYTES.saturating_sub(*total_bytes);
            let read_bound = MAX_PACKET_FILE_BYTES
                .min(remaining_packet_bytes)
                .saturating_add(1);
            let initial_capacity = usize::try_from(metadata.len().min(read_bound))
                .map_err(|_| BootstrapError::FileTooLarge(relative.clone()))?;
            let mut bytes = Vec::with_capacity(initial_capacity);
            file.take(read_bound)
                .read_to_end(&mut bytes)
                .map_err(|source| BootstrapError::Read {
                    path: path.clone(),
                    source,
                })?;
            let bytes_read = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            if bytes_read > MAX_PACKET_FILE_BYTES {
                return Err(BootstrapError::FileTooLarge(relative));
            }
            if bytes_read > remaining_packet_bytes {
                return Err(BootstrapError::PacketTooLarge);
            }
            let final_metadata =
                fs::symlink_metadata(&path).map_err(|source| BootstrapError::Read {
                    path: path.clone(),
                    source,
                })?;
            if final_metadata.file_type().is_symlink()
                || !same_file_identity(&metadata, &final_metadata)
                || bytes_read != metadata.len()
            {
                return Err(changed_path(&path));
            }
            *total_bytes += bytes_read;
            output.push((relative, bytes));
        } else {
            return Err(BootstrapError::UnknownEntry(relative));
        }
    }
    let final_directory_metadata =
        fs::symlink_metadata(directory).map_err(|source| BootstrapError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
    if final_directory_metadata.file_type().is_symlink()
        || !same_file_identity(&directory_metadata, &final_directory_metadata)
    {
        return Err(changed_path(directory));
    }
    #[cfg(unix)]
    if !same_file_identity(
        &directory_handle
            .metadata()
            .map_err(|source| BootstrapError::Read {
                path: directory.to_path_buf(),
                source,
            })?,
        &final_directory_metadata,
    ) {
        return Err(changed_path(directory));
    }
    Ok(())
}

#[cfg(unix)]
fn same_file_identity(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    left.dev() == right.dev() && left.ino() == right.ino()
}

#[cfg(not(unix))]
fn same_file_identity(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    left.file_type() == right.file_type()
        && left.len() == right.len()
        && left.modified().ok() == right.modified().ok()
}

fn changed_path(path: &Path) -> BootstrapError {
    BootstrapError::Read {
        path: path.to_path_buf(),
        source: std::io::Error::other("bootstrap path changed while it was being read"),
    }
}

fn validate_relative_path(path: &str) -> Result<(), BootstrapError> {
    if path.is_empty()
        || path.len() > MAX_RELATIVE_PATH_BYTES
        || path.starts_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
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
    let mut next_ordinal: BTreeMap<Option<usize>, u32> = BTreeMap::new();
    let mut pending_section_id: Option<SectionId> = None;
    let mut in_fence = false;
    for (index, line) in lines.iter().enumerate().skip(1) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
        if !in_fence && let Some(section_id) = parse_section_metadata(line, relative_path)? {
            if pending_section_id.is_some() {
                return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
            }
            if let Some(open) = current.take() {
                sections.push(finish_section(&open, &lines, index));
            }
            pending_section_id = Some(section_id);
            continue;
        }
        let heading = if in_fence {
            None
        } else {
            parse_section_heading(line, relative_path)?
        };
        let Some((depth, heading)) = heading else {
            if pending_section_id.is_some() {
                return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
            }
            if current.is_none() && !line.trim().is_empty() {
                return Err(BootstrapError::TextOutsideGrammar(relative_path.to_owned()));
            }
            continue;
        };
        let section_id = pending_section_id
            .take()
            .ok_or_else(|| BootstrapError::MalformedHeading(relative_path.to_owned()))?;
        if depth > section_stack.len() + 1 {
            return Err(BootstrapError::SkippedDepth(relative_path.to_owned()));
        }
        section_stack.truncate(depth.saturating_sub(1));
        let parent_index = if depth == 1 {
            None
        } else {
            section_stack.get(depth - 2).copied()
        };
        let ordinal = next_ordinal.entry(parent_index).or_insert(1);
        let section_ordinal = *ordinal;
        *ordinal += 1;
        let section_index = sections.len();
        if section_stack.len() == depth - 1 {
            section_stack.push(section_index);
        } else {
            section_stack[depth - 1] = section_index;
        }
        current = Some(ParsedOpenSection {
            section_id,
            heading,
            parent_index,
            ordinal: section_ordinal,
            body_start: index + 1,
        });
    }
    if in_fence {
        return Err(BootstrapError::TextOutsideGrammar(relative_path.to_owned()));
    }
    if pending_section_id.is_some() {
        return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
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
    section_id: SectionId,
    heading: Title,
    parent_index: Option<usize>,
    ordinal: u32,
    body_start: usize,
}

fn parse_section_heading(
    line: &str,
    relative_path: &str,
) -> Result<Option<(usize, Title)>, BootstrapError> {
    if !line.starts_with('#') {
        return Ok(None);
    }
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    if level < 2 || line.as_bytes().get(level) != Some(&b' ') {
        return Err(BootstrapError::MalformedHeading(relative_path.to_owned()));
    }
    let authored = &line[level + 1..];
    let normalized = Title::normalize(authored.to_owned())
        .map_err(|_| BootstrapError::NonCanonicalTitle(relative_path.to_owned()))?;
    if normalized.as_str() != authored {
        return Err(BootstrapError::NonCanonicalTitle(relative_path.to_owned()));
    }
    Ok(Some((level - 1, normalized)))
}

fn parse_section_metadata(
    line: &str,
    relative_path: &str,
) -> Result<Option<SectionId>, BootstrapError> {
    let Some(value) = line
        .strip_prefix(SECTION_ID_METADATA_PREFIX)
        .and_then(|value| value.strip_suffix(SECTION_ID_METADATA_SUFFIX))
    else {
        return Ok(None);
    };
    SectionId::parse(value.to_owned())
        .map(Some)
        .map_err(|_| BootstrapError::MalformedHeading(relative_path.to_owned()))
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
        section_id: open.section_id.clone(),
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
pub(super) struct ImportWorkspaceBootstrap {
    workspace_id: WorkspaceId,
    title: Title,
    display_label: WorkspaceDisplayLabel,
    incarnation: WorkspaceIncarnationId,
    provenance_key: WorkspaceProvenanceKey,
    canonical_repository: CanonicalRepositoryRoot,
}

impl ImportWorkspaceBootstrap {
    pub(super) fn new(
        title: Title,
        display_label: WorkspaceDisplayLabel,
        provenance_key: WorkspaceProvenanceKey,
        canonical_repository: CanonicalRepositoryRoot,
    ) -> Self {
        Self {
            workspace_id: WorkspaceId::generate(),
            title,
            display_label,
            incarnation: WorkspaceIncarnationId::generate(),
            provenance_key,
            canonical_repository,
        }
    }

    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub(super) const fn title(&self) -> &Title {
        &self.title
    }

    pub(super) const fn display_label(&self) -> &WorkspaceDisplayLabel {
        &self.display_label
    }

    pub(super) const fn incarnation(&self) -> &WorkspaceIncarnationId {
        &self.incarnation
    }

    pub(super) const fn provenance_key(&self) -> &WorkspaceProvenanceKey {
        &self.provenance_key
    }

    pub(super) const fn canonical_repository(&self) -> &CanonicalRepositoryRoot {
        &self.canonical_repository
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedBootstrapImport {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    expected_workspace_sequence: u64,
    expected_workspace_cursor: WorkspaceAllocationCursor,
    packet: Box<BootstrapPacket>,
    provenance_key: WorkspaceProvenanceKey,
    canonical_repository: CanonicalRepositoryRoot,
    repository_root: CanonicalRepositoryRoot,
    workspace_bootstrap: Option<Box<ImportWorkspaceBootstrap>>,
}

impl NormalizedBootstrapImport {
    #[cfg(test)]
    pub(super) fn new(
        command_id: CommandId,
        workspace_id: WorkspaceId,
        expected_workspace_cursor: u64,
        packet: BootstrapPacket,
        repository_root: CanonicalRepositoryRoot,
    ) -> Self {
        let incarnation = WorkspaceIncarnationId::parse(workspace_id.to_string())
            .expect("workspace and incarnation identities use the same UUID representation");
        Self {
            command_id,
            workspace_id,
            incarnation,
            expected_workspace_sequence: expected_workspace_cursor,
            expected_workspace_cursor: WorkspaceAllocationCursor::new(expected_workspace_cursor)
                .expect("normalized import cursor is in the public domain"),
            packet: Box::new(packet),
            provenance_key: WorkspaceProvenanceKey::for_repository(&repository_root),
            canonical_repository: repository_root.clone(),
            repository_root,
            workspace_bootstrap: None,
        }
    }

    pub(super) fn for_caller(
        command_id: CommandId,
        expected_workspace_cursor: WorkspaceAllocationCursor,
        packet: BootstrapPacket,
        title: Title,
        display_label: WorkspaceDisplayLabel,
        provenance_key: WorkspaceProvenanceKey,
        repository_root: CanonicalRepositoryRoot,
    ) -> Self {
        let bootstrap = ImportWorkspaceBootstrap::new(
            title,
            display_label,
            provenance_key.clone(),
            repository_root.clone(),
        );
        Self {
            command_id,
            workspace_id: bootstrap.workspace_id.clone(),
            incarnation: bootstrap.incarnation.clone(),
            expected_workspace_sequence: 0,
            expected_workspace_cursor,
            packet: Box::new(packet),
            provenance_key,
            canonical_repository: repository_root.clone(),
            repository_root,
            workspace_bootstrap: Some(Box::new(bootstrap)),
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
            workspace_id.clone(),
            expected_workspace_sequence,
            packet,
            CanonicalRepositoryRoot::normalize(format!(
                "/test/repositories/{}",
                workspace_id.as_str()
            ))
            .expect("test repository root"),
        )
    }

    pub(super) const fn command_id(&self) -> &CommandId {
        &self.command_id
    }

    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub(super) const fn incarnation(&self) -> &WorkspaceIncarnationId {
        &self.incarnation
    }

    pub(super) const fn expected_workspace_sequence(&self) -> u64 {
        self.expected_workspace_sequence
    }

    pub(super) const fn expected_workspace_cursor(&self) -> WorkspaceAllocationCursor {
        self.expected_workspace_cursor
    }

    pub(super) fn packet(&self) -> &BootstrapPacket {
        self.packet.as_ref()
    }

    pub(super) const fn provenance_key(&self) -> &WorkspaceProvenanceKey {
        &self.provenance_key
    }

    pub(super) const fn repository_root(&self) -> &CanonicalRepositoryRoot {
        &self.repository_root
    }

    pub(super) const fn canonical_repository(&self) -> &CanonicalRepositoryRoot {
        &self.canonical_repository
    }

    pub(super) fn workspace_bootstrap(&self) -> Option<&ImportWorkspaceBootstrap> {
        self.workspace_bootstrap.as_deref()
    }

    pub(super) fn bind_existing(
        &self,
        workspace_id: WorkspaceId,
        incarnation: WorkspaceIncarnationId,
        expected_workspace_sequence: u64,
        expected_workspace_cursor: WorkspaceAllocationCursor,
        provenance_key: WorkspaceProvenanceKey,
        canonical_repository: CanonicalRepositoryRoot,
    ) -> Self {
        Self {
            command_id: self.command_id.clone(),
            workspace_id,
            incarnation,
            expected_workspace_sequence,
            expected_workspace_cursor,
            packet: self.packet.clone(),
            provenance_key,
            canonical_repository,
            repository_root: self.repository_root.clone(),
            workspace_bootstrap: None,
        }
    }

    pub(super) fn bind_bootstrap(&self) -> Result<Self, BootstrapError> {
        let bootstrap = self.workspace_bootstrap.as_deref().ok_or_else(|| {
            BootstrapError::InvalidManifest(
                "missing workspace import has no private bootstrap".into(),
            )
        })?;
        Ok(Self {
            command_id: self.command_id.clone(),
            workspace_id: bootstrap.workspace_id.clone(),
            incarnation: bootstrap.incarnation.clone(),
            expected_workspace_sequence: 0,
            expected_workspace_cursor: self.expected_workspace_cursor,
            packet: self.packet.clone(),
            provenance_key: self.provenance_key.clone(),
            canonical_repository: self.canonical_repository.clone(),
            repository_root: self.repository_root.clone(),
            workspace_bootstrap: Some(Box::new(bootstrap.clone())),
        })
    }

    pub(super) fn request_key(&self) -> String {
        let mut framed = Vec::new();
        append_digest_part(&mut framed, b"pisct:coordination:import-request:v1");
        append_digest_part(&mut framed, self.provenance_key.as_str().as_bytes());
        append_digest_part(&mut framed, self.canonical_repository.as_str().as_bytes());
        append_digest_part(&mut framed, self.packet.digest().as_str().as_bytes());
        framed.extend_from_slice(&self.expected_workspace_cursor.get().to_be_bytes());
        sha256::digest_hex(&framed)
    }
}
