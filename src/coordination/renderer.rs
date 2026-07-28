use std::{collections::BTreeMap, fmt};

use serde::Serialize;

use super::sha256;

use super::{
    bootstrap::{BootstrapError, BootstrapPacket, slugify},
    document::{
        CanonicalMarkdownSection, DocumentError, RevisionSnapshot, canonical_markdown,
        display_numbers,
    },
    domain::{ContentDigest, SectionKind, WorkspaceId},
    path::{EntityKind, HierarchyPath, RevisionPath},
    search::ValidatedProjectSnapshotRead,
    store::{CoordinationStore, CoordinationStoreError},
};

const MANIFEST_SCHEMA_VERSION: &str = "surgeist-agent:coordination:generated-plans-manifest:v1";
const RENDERER_VERSION: &str = "surgeist-agent:coordination:planning-renderer:v1";
const CANDIDATE_DIGEST_FRAME: &[u8] = b"surgeist-agent:coordination:generated-project-candidate:v1";

#[derive(Debug)]
pub(super) enum RenderError {
    Store(CoordinationStoreError),
    Document(DocumentError),
    InvalidProjectTitle,
    InvalidTitleSlug(HierarchyPath),
    InvalidGeneratedPath(String),
    EscapesProjectFolder(String),
    PathCollision(String),
    Serialize(serde_json::Error),
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(formatter),
            Self::Document(error) => error.fmt(formatter),
            Self::InvalidProjectTitle => {
                formatter.write_str("project title has no content before trailing 'Directive'")
            }
            Self::InvalidTitleSlug(path) => {
                write!(
                    formatter,
                    "document title for '{path}' has no canonical slug"
                )
            }
            Self::InvalidGeneratedPath(path) => {
                write!(formatter, "generated path '{path}' is not normalized")
            }
            Self::EscapesProjectFolder(path) => {
                write!(
                    formatter,
                    "generated path '{path}' escapes the owned project folder"
                )
            }
            Self::PathCollision(path) => {
                write!(formatter, "generated path collision at '{path}'")
            }
            Self::Serialize(error) => write!(formatter, "cannot serialize plans manifest: {error}"),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<CoordinationStoreError> for RenderError {
    fn from(error: CoordinationStoreError) -> Self {
        Self::Store(error)
    }
}

impl From<DocumentError> for RenderError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<serde_json::Error> for RenderError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct GeneratedPath(String);

impl GeneratedPath {
    fn new(path: String, project_folder: &str) -> Result<Self, RenderError> {
        if path.is_empty()
            || path.starts_with('/')
            || path.contains('\\')
            || path.split('/').any(|component| {
                component.is_empty() || matches!(component, "." | "..") || component.contains('\0')
            })
        {
            return Err(RenderError::InvalidGeneratedPath(path));
        }
        let owned_prefix = format!("{project_folder}/");
        if !path.starts_with(&owned_prefix) {
            return Err(RenderError::EscapesProjectFolder(path));
        }
        Ok(Self(path))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GeneratedFile {
    path: GeneratedPath,
    bytes: Vec<u8>,
    digest: ContentDigest,
}

impl GeneratedFile {
    fn new(path: GeneratedPath, bytes: Vec<u8>) -> Self {
        let digest = digest(&bytes);
        Self {
            path,
            bytes,
            digest,
        }
    }

    pub(super) const fn path(&self) -> &GeneratedPath {
        &self.path
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GeneratedProjectCandidate {
    project_path: HierarchyPath,
    project_folder: String,
    snapshot_digest: ContentDigest,
    files: Vec<GeneratedFile>,
    digest: ContentDigest,
}

impl GeneratedProjectCandidate {
    fn new(
        project_path: HierarchyPath,
        project_folder: String,
        snapshot_digest: ContentDigest,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, RenderError> {
        let mut ordered = BTreeMap::new();
        for (path, bytes) in files {
            let path = GeneratedPath::new(path, &project_folder)?;
            let path_text = path.as_str().to_owned();
            if ordered
                .insert(path_text.clone(), GeneratedFile::new(path, bytes))
                .is_some()
            {
                return Err(RenderError::PathCollision(path_text));
            }
        }
        let files = ordered.into_values().collect::<Vec<_>>();
        let digest = candidate_digest(&project_path, &project_folder, &snapshot_digest, &files);
        Ok(Self {
            project_path,
            project_folder,
            snapshot_digest,
            files,
            digest,
        })
    }

    pub(super) const fn project_path(&self) -> &HierarchyPath {
        &self.project_path
    }

    pub(super) fn project_folder(&self) -> &str {
        &self.project_folder
    }

    pub(super) const fn snapshot_digest(&self) -> &ContentDigest {
        &self.snapshot_digest
    }

    pub(super) fn files(&self) -> &[GeneratedFile] {
        &self.files
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }
}

#[derive(Debug, Serialize)]
struct GeneratedManifest<'a> {
    schema_version: &'static str,
    renderer_version: &'static str,
    project_path: &'a HierarchyPath,
    project_folder: &'a str,
    snapshot_content_digest: &'a ContentDigest,
    documents: Vec<ManifestDocument>,
    files: Vec<ManifestFile>,
}

#[derive(Debug, Serialize)]
struct ManifestDocument {
    path: HierarchyPath,
    revision_path: RevisionPath,
    revision_content_digest: ContentDigest,
    generated_path: String,
    generated_digest: ContentDigest,
    sections: Vec<ManifestSection>,
}

#[derive(Debug, Serialize)]
struct ManifestSection {
    number: String,
    kind: SectionKind,
    heading: String,
    body: String,
}

#[derive(Debug, Serialize)]
struct ManifestFile {
    path: String,
    digest: ContentDigest,
}

struct RenderedDocument {
    manifest: ManifestDocument,
    bytes: Vec<u8>,
}

impl CoordinationStore {
    pub(super) async fn render_project_candidate(
        &self,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) -> Result<GeneratedProjectCandidate, RenderError> {
        let snapshot = self.resolve_project_snapshot(workspace_id, project).await?;
        render_project_snapshot(&snapshot)
    }

    #[cfg(test)]
    pub(super) async fn render_latest_project_candidate(
        &self,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) -> Result<GeneratedProjectCandidate, RenderError> {
        let snapshot = self
            .resolve_latest_project_snapshot(workspace_id, project)
            .await?;
        render_project_snapshot(&snapshot)
    }
}

fn render_project_snapshot(
    snapshot: &ValidatedProjectSnapshotRead,
) -> Result<GeneratedProjectCandidate, RenderError> {
    let project_revision = snapshot
        .revisions()
        .iter()
        .find(|revision| revision.entity_path == *snapshot.scope())
        .ok_or_else(|| {
            RenderError::Store(CoordinationStoreError::MissingSnapshotRevision(
                snapshot.scope().clone(),
            ))
        })?;
    let project_slug = project_slug(project_revision.title.as_str())?;
    let project_folder = format!("plans/{}-{project_slug}", snapshot.scope());

    let mut documents = Vec::with_capacity(snapshot.revisions().len());
    for revision in snapshot.revisions() {
        documents.push(render_document(
            snapshot.scope(),
            &project_folder,
            revision,
        )?);
    }
    documents.sort_by(|left, right| {
        left.manifest
            .generated_path
            .as_bytes()
            .cmp(right.manifest.generated_path.as_bytes())
    });

    let manifest_files = documents
        .iter()
        .map(|document| ManifestFile {
            path: document.manifest.generated_path.clone(),
            digest: document.manifest.generated_digest.clone(),
        })
        .collect::<Vec<_>>();
    let mut candidate_files = documents
        .iter()
        .map(|document| {
            (
                document.manifest.generated_path.clone(),
                document.bytes.clone(),
            )
        })
        .collect::<Vec<_>>();
    let manifest = GeneratedManifest {
        schema_version: MANIFEST_SCHEMA_VERSION,
        renderer_version: RENDERER_VERSION,
        project_path: snapshot.scope(),
        project_folder: &project_folder,
        snapshot_content_digest: snapshot.digest(),
        documents: documents
            .into_iter()
            .map(|document| document.manifest)
            .collect(),
        files: manifest_files,
    };
    candidate_files.push((
        format!("{project_folder}/manifest.json"),
        serde_json::to_vec(&manifest)?,
    ));

    GeneratedProjectCandidate::new(
        snapshot.scope().clone(),
        project_folder,
        snapshot.digest().clone(),
        candidate_files,
    )
}

pub(super) fn validate_bootstrap_candidate(
    packet: &BootstrapPacket,
    snapshot: &ValidatedProjectSnapshotRead,
) -> Result<(), BootstrapError> {
    let candidate = render_project_snapshot(snapshot)
        .map_err(|error| BootstrapError::GeneratedTreeMismatch(error.to_string()))?;
    let expected_folder = format!("plans/{}", packet.project_folder_name());
    if candidate.project_folder() != expected_folder {
        return Err(BootstrapError::GeneratedTreeMismatch(format!(
            "project folder is '{}', expected '{expected_folder}'",
            candidate.project_folder()
        )));
    }
    let prefix = format!("{expected_folder}/");
    let mut actual = BTreeMap::new();
    for file in candidate.files() {
        let relative = file.path().as_str().strip_prefix(&prefix).ok_or_else(|| {
            BootstrapError::GeneratedTreeMismatch(format!(
                "generated path '{}' is outside '{expected_folder}'",
                file.path().as_str()
            ))
        })?;
        actual.insert(relative.to_owned(), file.bytes().to_vec());
    }
    let expected = packet.entries().into_iter().collect::<BTreeMap<_, _>>();
    for (path, bytes) in &expected {
        match actual.get(path) {
            Some(actual_bytes) if actual_bytes == bytes => {}
            Some(_) => {
                return Err(BootstrapError::GeneratedTreeMismatch(format!(
                    "generated bytes differ at '{path}'"
                )));
            }
            None => {
                return Err(BootstrapError::GeneratedTreeMismatch(format!(
                    "generated file '{path}' is missing"
                )));
            }
        }
    }
    if let Some(path) = actual.keys().find(|path| {
        !expected.contains_key(*path)
            && !(path.as_str() == "manifest.json" && packet.manifest_bytes().is_none())
    }) {
        return Err(BootstrapError::GeneratedTreeMismatch(format!(
            "generated file '{path}' is unexpected"
        )));
    }
    Ok(())
}

fn render_document(
    project: &HierarchyPath,
    project_folder: &str,
    revision: &RevisionSnapshot,
) -> Result<RenderedDocument, RenderError> {
    let generated_path = document_path(project, project_folder, revision)?;
    let numbers = display_numbers(&revision.sections)?;
    let mut markdown_sections = Vec::new();
    let mut manifest_sections = Vec::new();
    for section in revision.ordered_sections()? {
        if section.archived() {
            continue;
        }
        let number = numbers.get(section.section_id()).cloned().ok_or_else(|| {
            RenderError::Store(CoordinationStoreError::CorruptPlanningData(format!(
                "active section in '{}' has no ISO 2145 number",
                revision.revision_path
            )))
        })?;
        markdown_sections.push(CanonicalMarkdownSection {
            number: number.clone(),
            heading: section.heading(),
            body: section.body(),
        });
        manifest_sections.push(ManifestSection {
            number,
            kind: section.kind(),
            heading: section.heading().as_str().to_owned(),
            body: section.body().as_str().to_owned(),
        });
    }
    let bytes =
        canonical_markdown(&revision.entity_path, &revision.title, &markdown_sections).into_bytes();
    let generated_digest = digest(&bytes);
    Ok(RenderedDocument {
        manifest: ManifestDocument {
            path: revision.entity_path.clone(),
            revision_path: revision.revision_path.clone(),
            revision_content_digest: revision.content_digest.clone(),
            generated_path,
            generated_digest,
            sections: manifest_sections,
        },
        bytes,
    })
}

fn document_path(
    project: &HierarchyPath,
    project_folder: &str,
    revision: &RevisionSnapshot,
) -> Result<String, RenderError> {
    if revision.entity_path == *project {
        return Ok(format!(
            "{project_folder}/{}-directive.md",
            project_folder
                .rsplit_once('/')
                .map_or(project_folder, |(_, folder)| folder)
        ));
    }
    if !revision.entity_path.is_descendant_of(project) {
        return Err(RenderError::EscapesProjectFolder(
            revision.entity_path.to_string(),
        ));
    }
    let slug = slugify(revision.title.as_str());
    if slug.is_empty() {
        return Err(RenderError::InvalidTitleSlug(revision.entity_path.clone()));
    }
    let directory = match revision.entity_path.kind() {
        EntityKind::Project => unreachable!("the project path was handled above"),
        EntityKind::Initiative => "initiatives",
        EntityKind::Sequence => "sequences",
        EntityKind::Cycle => "cycles",
        EntityKind::Task => "tasks",
    };
    Ok(format!(
        "{project_folder}/{directory}/{}-{slug}.md",
        revision.entity_path.to_string().replace('/', "-")
    ))
}

fn project_slug(title: &str) -> Result<String, RenderError> {
    let title = title
        .strip_suffix(" Directive")
        .or_else(|| (title == "Directive").then_some(""))
        .unwrap_or(title);
    let slug = slugify(title);
    if slug.is_empty() {
        return Err(RenderError::InvalidProjectTitle);
    }
    Ok(slug)
}

fn candidate_digest(
    project_path: &HierarchyPath,
    project_folder: &str,
    snapshot_digest: &ContentDigest,
    files: &[GeneratedFile],
) -> ContentDigest {
    let mut framed = Vec::new();
    append_digest_part(&mut framed, CANDIDATE_DIGEST_FRAME);
    append_digest_part(&mut framed, project_path.to_string().as_bytes());
    append_digest_part(&mut framed, project_folder.as_bytes());
    append_digest_part(&mut framed, snapshot_digest.as_str().as_bytes());
    framed.extend_from_slice(&u64::try_from(files.len()).unwrap_or(u64::MAX).to_be_bytes());
    for file in files {
        append_digest_part(&mut framed, file.path.as_str().as_bytes());
        append_digest_part(&mut framed, file.bytes());
    }
    digest(&framed)
}

fn digest(bytes: &[u8]) -> ContentDigest {
    ContentDigest::parse(sha256::digest_hex(bytes)).expect("sha256 helper emits a canonical digest")
}

fn append_digest_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

#[cfg(test)]
pub(super) fn candidate_rejects_paths(
    project_folder: &str,
    paths: Vec<String>,
) -> Result<(), RenderError> {
    GeneratedProjectCandidate::new(
        HierarchyPath::parse("P02").expect("test project path"),
        project_folder.to_owned(),
        digest(b"snapshot"),
        paths.into_iter().map(|path| (path, Vec::new())).collect(),
    )
    .map(|_| ())
}

#[cfg(test)]
pub(super) fn test_candidate(
    project_folder: &str,
    files: Vec<(String, Vec<u8>)>,
) -> GeneratedProjectCandidate {
    GeneratedProjectCandidate::new(
        HierarchyPath::parse("P02").expect("test project path"),
        project_folder.to_owned(),
        digest(b"test snapshot"),
        files,
    )
    .expect("test generated candidate")
}
