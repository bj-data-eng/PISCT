use super::transaction_boundary::StoreSql as _;

use std::{collections::BTreeMap, fmt, path::Path};

use turso::Value;

use super::sha256;

use super::{
    bootstrap::{
        BootstrapError, BootstrapPacket, BootstrapSection, ManifestDocument, ManifestSection,
        RetiredAllocation, RetiredDisposition, manifest_for_snapshot, planning_markdown, slugify,
    },
    document::{DocumentError, RevisionSnapshot},
    domain::{ContentDigest, WorkspaceId},
    path::{EntityKind, HierarchyPath},
    role::{
        FrozenSpecificationSectionTarget, GenerationApplyBasis, GenerationDriftFact,
        GenerationDriftKind,
    },
    search::ValidatedProjectSnapshotRead,
    sequence::{StoredSequenceDeclaration, StoredSequenceEdge},
    store::{CoordinationStore, CoordinationStoreError},
};

const CANDIDATE_DIGEST_FRAME: &[u8] = b"pisct:coordination:generated-project-candidate:v1";

pub(super) fn render_sequence_candidate_markdown(
    sequence_path: &HierarchyPath,
    generation: u64,
    revision_path: &super::path::RevisionPath,
    sequence_digest: &str,
    declarations: &[StoredSequenceDeclaration],
    edges: &[StoredSequenceEdge],
) -> String {
    let mut declarations = declarations.to_vec();
    declarations.sort_by(|left, right| left.path.cmp(&right.path));
    let mut edges = edges.to_vec();
    edges.sort();

    let mut output = format!(
        "# Reviewed sequence {sequence_path}\n\n\
         - Generation: {generation}\n\
         - Document revision: `{revision_path}`\n\
         - Graph digest: `{sequence_digest}`\n\n\
         ## Cycle declarations\n"
    );
    for declaration in declarations {
        output.push_str(&format!(
            "\n### `{}` — {}\n\n\
             - Outcome: {}\n\
             - Repository: {}\n\
             - Handoff: {}\n\n",
            declaration.path,
            json_text(&declaration.title),
            json_text(&declaration.outcome),
            json_text(&declaration.repository),
            json_text(&declaration.handoff),
        ));
        let specification_sections = declaration
            .specification_sections
            .iter()
            .map(render_frozen_specification_target)
            .collect::<Vec<_>>();
        append_numbered_values(
            &mut output,
            "Specification sections",
            &specification_sections,
        );
        append_numbered_values(
            &mut output,
            "Entry conditions",
            &declaration.entry_conditions,
        );
        append_numbered_values(&mut output, "Exit evidence", &declaration.exit_evidence);
    }
    output.push_str("\n## Explicit predecessor edges\n");
    if edges.is_empty() {
        output.push_str("\nNone.\n");
    } else {
        for (index, edge) in edges.iter().enumerate() {
            output.push_str(&format!(
                "\n{}. `{}` depends on `{}`\n",
                index + 1,
                edge.cycle_path,
                edge.depends_on,
            ));
        }
    }
    output
}

fn render_frozen_specification_target(target: &FrozenSpecificationSectionTarget) -> String {
    format!("{}#{}", target.revision_path, target.section_id)
}

fn append_numbered_values(output: &mut String, heading: &str, values: &[String]) {
    output.push_str(&format!("#### {heading}\n\n"));
    for (index, value) in values.iter().enumerate() {
        output.push_str(&format!("{}. {}\n", index + 1, json_text(value)));
    }
    output.push('\n');
}

fn json_text(value: &str) -> String {
    serde_json::to_string(value).expect("sequence text is always JSON serializable")
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GenerationPreview {
    basis: GenerationApplyBasis,
}

impl GenerationPreview {
    pub(super) const fn basis(&self) -> &GenerationApplyBasis {
        &self.basis
    }

    pub(super) fn drift(&self) -> &[GenerationDriftFact] {
        &self.basis.drift
    }
}

impl GeneratedProjectCandidate {
    pub(super) fn new(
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

    pub(super) fn generation_preview(
        &self,
        existing_project_folder: Option<&Path>,
    ) -> Result<GenerationPreview, super::drift::DriftError> {
        let preview = self.preview_drift(existing_project_folder)?;
        Ok(self.generation_preview_from_drift(&preview))
    }

    pub(super) fn generation_preview_from_drift(
        &self,
        preview: &super::drift::DriftPreview,
    ) -> GenerationPreview {
        let drift_digest = preview.digest();
        let mut drift = BTreeMap::new();
        for (kind, entries) in [
            (GenerationDriftKind::Added, preview.added()),
            (GenerationDriftKind::Modified, preview.changed()),
            (GenerationDriftKind::Deleted, preview.removed()),
            (GenerationDriftKind::Unexpected, preview.unexpected()),
        ] {
            for entry in entries {
                drift.insert(entry.path().to_owned(), kind);
            }
        }
        let drift = drift
            .into_iter()
            .map(|(path, kind)| GenerationDriftFact { kind, path })
            .collect();
        GenerationPreview {
            basis: GenerationApplyBasis {
                snapshot_digest: self.snapshot_digest.as_str().to_owned(),
                candidate_digest: self.digest.as_str().to_owned(),
                drift_digest: drift_digest.as_str().to_owned(),
                drift,
            },
        }
    }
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
        let retired = self.retired_allocations(workspace_id, project).await?;
        let sequence_candidates = self
            .sequence_candidate_markdown(workspace_id, &snapshot)
            .await?;
        render_project_snapshot(&snapshot, retired, &sequence_candidates)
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
        let retired = self.retired_allocations(workspace_id, project).await?;
        let sequence_candidates = self
            .sequence_candidate_markdown(workspace_id, &snapshot)
            .await?;
        render_project_snapshot(&snapshot, retired, &sequence_candidates)
    }

    async fn retired_allocations(
        &self,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) -> Result<Vec<RetiredAllocation>, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT history.canonical_path, history.disposition
                 FROM coordination_allocation_history history
                 JOIN coordination_workspace_runtime runtime
                   ON runtime.workspace_id = history.workspace_id
                  AND runtime.incarnation = history.incarnation
                 WHERE history.workspace_id = ?
                   AND history.disposition IN ('archived', 'planning_rejected')
                   AND (history.kind = 'project' OR history.canonical_path LIKE ?)
                 ORDER BY history.canonical_path",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(format!("{project}/%")),
                ],
            )
            .await?;
        let mut retired = Vec::new();
        while let Some(row) = rows.next().await? {
            let path = HierarchyPath::parse(&row.get::<String>(0)?).map_err(|error| {
                CoordinationStoreError::CorruptPlanningData(format!(
                    "retired allocation path is invalid: {error}"
                ))
            })?;
            let disposition = match row.get::<String>(1)?.as_str() {
                "archived" => RetiredDisposition::Archived,
                "planning_rejected" => RetiredDisposition::PlanningRejected,
                value => {
                    return Err(CoordinationStoreError::CorruptPlanningData(format!(
                        "retired allocation disposition '{value}' is invalid"
                    )));
                }
            };
            retired.push(RetiredAllocation::new(path, disposition));
        }
        retired.sort();
        Ok(retired)
    }

    async fn sequence_candidate_markdown(
        &self,
        workspace_id: &WorkspaceId,
        snapshot: &ValidatedProjectSnapshotRead,
    ) -> Result<BTreeMap<String, String>, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let mut markdown = BTreeMap::new();
        for revision in snapshot.revisions() {
            let mut rows = connection
                .sql_query(
                    "SELECT candidate_json
                     FROM coordination_sequence_candidate_projection
                     WHERE workspace_id = ? AND revision_id = ? LIMIT 2",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(revision.revision_id.to_string()),
                    ],
                )
                .await?;
            if let Some(row) = rows.next().await? {
                let candidate = serde_json::from_str::<super::sequence::FrozenSequenceCandidate>(
                    &row.get::<String>(0)?,
                )?;
                if rows.next().await?.is_some() {
                    return Err(CoordinationStoreError::CorruptPlanningData(
                        "revision has ambiguous sequence candidates".into(),
                    ));
                }
                let expected = render_sequence_candidate_markdown(
                    &candidate.sequence_path,
                    candidate.generation,
                    &candidate.revision_path,
                    &candidate.sequence_digest,
                    &candidate.declarations,
                    &candidate.edges,
                );
                candidate.validate(&expected).map_err(|error| {
                    CoordinationStoreError::CorruptPlanningData(error.to_string())
                })?;
                if candidate.sequence_path != revision.entity_path
                    || candidate.revision_path != revision.revision_path
                {
                    return Err(CoordinationStoreError::CorruptPlanningData(
                        "sequence candidate disagrees with its selected revision".into(),
                    ));
                }
                markdown.insert(revision.revision_id.to_string(), candidate.markdown);
            }
        }
        Ok(markdown)
    }
}

fn render_project_snapshot(
    snapshot: &ValidatedProjectSnapshotRead,
    retired_allocations: Vec<RetiredAllocation>,
    sequence_candidates: &BTreeMap<String, String>,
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
        let mut rendered = render_document(snapshot.scope(), &project_folder, revision)?;
        if let Some(markdown) = sequence_candidates.get(&revision.revision_id.to_string()) {
            rendered.bytes = markdown.as_bytes().to_vec();
            rendered.manifest.generated_digest = digest(&rendered.bytes);
            rendered.manifest.sections.clear();
        }
        documents.push(rendered);
    }
    documents.sort_by(|left, right| {
        left.manifest
            .generated_path
            .as_bytes()
            .cmp(right.manifest.generated_path.as_bytes())
    });

    let mut candidate_files = documents
        .iter()
        .map(|document| {
            (
                document.manifest.generated_path.clone(),
                document.bytes.clone(),
            )
        })
        .collect::<Vec<_>>();
    let manifest = manifest_for_snapshot(
        snapshot.scope(),
        project_folder.clone(),
        snapshot.digest().clone(),
        retired_allocations,
        documents
            .into_iter()
            .map(|document| document.manifest)
            .collect(),
    );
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
    let candidate = render_project_snapshot(
        snapshot,
        packet.retired_allocations().to_vec(),
        &BTreeMap::new(),
    )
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
    if let Some(path) = actual.keys().find(|path| !expected.contains_key(*path)) {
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
    let mut rendered_indexes = BTreeMap::new();
    let mut markdown_sections = Vec::new();
    let mut manifest_sections = Vec::new();
    for section in revision.ordered_sections()? {
        if section.archived() {
            continue;
        }
        let parent_index = section
            .parent_section_id()
            .map(|parent| {
                rendered_indexes.get(parent).copied().ok_or_else(|| {
                    RenderError::Store(CoordinationStoreError::CorruptPlanningData(format!(
                        "active section in '{}' has no active rendered parent",
                        revision.revision_path
                    )))
                })
            })
            .transpose()?;
        rendered_indexes.insert(section.section_id().clone(), markdown_sections.len());
        markdown_sections.push(BootstrapSection::for_rendering(
            section.section_id().clone(),
            parent_index,
            section.ordinal().get(),
            section.heading().clone(),
            section.body().clone(),
            section.kind(),
        ));
        manifest_sections.push(ManifestSection {
            section_id: section.section_id().to_string(),
            kind: section.kind(),
            heading: section.heading().as_str().to_owned(),
            body: section.body().as_str().to_owned(),
        });
    }
    let bytes =
        planning_markdown(&revision.entity_path, &revision.title, &markdown_sections).into_bytes();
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
