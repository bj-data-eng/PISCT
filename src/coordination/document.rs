use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt,
};

use serde::{Deserialize, Serialize};

use super::sha256;

use super::{
    concise_output::{DigestToken, LocatorToken, SourceToken},
    domain::{
        Body, CommandId, ContentDigest, DocumentId, DocumentRevisionId, EntityId, FindingId,
        FindingSeverity, NormalizedCreateIntent, PlanningSnapshotId, RepositoryId, SectionId,
        Title, WorkspaceId,
    },
    path::{HierarchyPath, RevisionPath},
};

pub(super) use super::domain::SectionKind;

pub(super) const MAX_DOCUMENT_SECTIONS: usize = 512;
pub(super) const MAX_SECTION_DEPTH: usize = 8;
pub(super) const MAX_EDIT_OPERATIONS: usize = 128;
pub(super) const MAX_READ_SECTIONS: usize = 128;
pub(super) const MAX_BODY_READ_BYTES: usize = 16 * 1024;

#[derive(Debug)]
pub(super) enum DocumentError {
    EmptyBatch,
    TooManyOperations,
    GenerationMismatch { expected: u64, actual: u64 },
    DuplicateSection(SectionId),
    UnknownSection(SectionId),
    UnknownParent(SectionId),
    InvalidOrdinal { ordinal: u32, maximum: u32 },
    SectionCycle,
    SectionDepthExceeded,
    ArchivedParent,
    ArchivedAncestor,
    TooManySections,
    InvalidReadBound { field: &'static str },
    UnknownReadLocator(String),
    DuplicateRevisionSelection(RevisionPath),
    EmptyRevisionSelection,
    InvalidSequenceCandidate(String),
    SequenceCandidateRequiresSemanticEdit,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyBatch => formatter.write_str("document edit batch must not be empty"),
            Self::TooManyOperations => formatter.write_str("document edit batch is too large"),
            Self::GenerationMismatch { expected, actual } => write!(
                formatter,
                "document generation changed: expected {expected}, current generation is {actual}"
            ),
            Self::DuplicateSection(section_id) => {
                write!(formatter, "section '{section_id}' already exists")
            }
            Self::UnknownSection(section_id) => {
                write!(formatter, "section '{section_id}' does not exist")
            }
            Self::UnknownParent(section_id) => {
                write!(formatter, "parent section '{section_id}' does not exist")
            }
            Self::InvalidOrdinal { ordinal, maximum } => write!(
                formatter,
                "section ordinal {ordinal} is outside the one-indexed range 1..={maximum}"
            ),
            Self::SectionCycle => formatter.write_str("section move would create a cycle"),
            Self::SectionDepthExceeded => {
                formatter.write_str("section tree exceeds the supported depth")
            }
            Self::ArchivedParent => {
                formatter.write_str("an archived section cannot parent an active section")
            }
            Self::ArchivedAncestor => {
                formatter.write_str("a section cannot be restored beneath an archived ancestor")
            }
            Self::TooManySections => formatter.write_str("document contains too many sections"),
            Self::InvalidReadBound { field } => write!(formatter, "{field} is outside its bound"),
            Self::UnknownReadLocator(locator) => {
                write!(formatter, "document locator '{locator}' does not exist")
            }
            Self::DuplicateRevisionSelection(path) => {
                write!(formatter, "revision '{path}' was selected more than once")
            }
            Self::EmptyRevisionSelection => {
                formatter.write_str("planning snapshot selection must not be empty")
            }
            Self::InvalidSequenceCandidate(reason) => {
                write!(formatter, "sequence candidate is invalid: {reason}")
            }
            Self::SequenceCandidateRequiresSemanticEdit => formatter.write_str(
                "a rejected sequence candidate requires a semantic graph edit and new digest",
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ClosedDocumentReadSource {
    Revision {
        revision_path: RevisionPath,
    },
    Draft {
        path: HierarchyPath,
        generation: u64,
        basis_digest: ContentDigest,
    },
}

impl ClosedDocumentReadSource {
    pub(super) fn document_path(&self) -> &HierarchyPath {
        match self {
            Self::Revision { revision_path } => revision_path.document(),
            Self::Draft { path, .. } => path,
        }
    }

    pub(super) fn input(&self) -> super::role::DocumentSourceInput {
        match self {
            Self::Revision { revision_path } => super::role::DocumentSourceInput::Revision {
                revision_path: revision_path.to_string(),
            },
            Self::Draft {
                path,
                generation,
                basis_digest,
            } => super::role::DocumentSourceInput::Draft {
                path: path.to_string(),
                generation: *generation,
                basis_digest: basis_digest.as_str().to_owned(),
            },
        }
    }

    pub(super) fn token(&self) -> Result<SourceToken, DocumentError> {
        match self {
            Self::Revision { revision_path } => Ok(SourceToken::revision(revision_path)),
            Self::Draft {
                path,
                generation,
                basis_digest,
            } => SourceToken::draft(path, *generation, &DigestToken::from_content(basis_digest))
                .map_err(|_| DocumentError::InvalidReadBound { field: "source" }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ClosedDocumentReadLocator {
    Section(SectionId),
}

impl ClosedDocumentReadLocator {
    pub(super) fn token(&self) -> Result<LocatorToken, DocumentError> {
        match self {
            Self::Section(section_id) => Ok(LocatorToken::section(section_id)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClosedDocumentReadItem {
    pub(super) source: ClosedDocumentReadSource,
    pub(super) locator: ClosedDocumentReadLocator,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ClosedDocumentReadSelection {
    Outline(ClosedDocumentReadSource),
    Sections(Vec<ClosedDocumentReadItem>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClosedDocumentReadRequest {
    pub(super) workspace_id: WorkspaceId,
    pub(super) selection: ClosedDocumentReadSelection,
    pub(super) archived: super::role::DocumentSearchArchivedInput,
    pub(super) first_page_digest: ContentDigest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ResolvedDocumentReadRow {
    Outline {
        source: super::role::DocumentSourceInput,
        source_token: SourceToken,
        locator: LocatorToken,
        parent_section_id: Option<SectionId>,
        heading: String,
    },
    Section {
        source: super::role::DocumentSourceInput,
        source_token: SourceToken,
        locator: LocatorToken,
        heading: String,
        body: String,
        body_digest: ContentDigest,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedDocumentRead {
    pub(super) read_basis_digest: ContentDigest,
    pub(super) rows: Vec<ResolvedDocumentReadRow>,
}

impl std::error::Error for DocumentError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct SectionOrdinal(u32);

impl SectionOrdinal {
    pub(super) fn new(value: u32) -> Result<Self, DocumentError> {
        if value == 0 {
            return Err(DocumentError::InvalidOrdinal {
                ordinal: value,
                maximum: 0,
            });
        }
        Ok(Self(value))
    }

    pub(super) const fn get(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SectionPlacement {
    parent_id: Option<SectionId>,
    ordinal: SectionOrdinal,
}

impl SectionPlacement {
    #[cfg(test)]
    pub(super) fn root(ordinal: u32) -> Result<Self, DocumentError> {
        Ok(Self {
            parent_id: None,
            ordinal: SectionOrdinal::new(ordinal)?,
        })
    }

    #[cfg(test)]
    pub(super) fn child(parent_id: SectionId, ordinal: u32) -> Result<Self, DocumentError> {
        Ok(Self {
            parent_id: Some(parent_id),
            ordinal: SectionOrdinal::new(ordinal)?,
        })
    }

    pub(super) fn new(parent_id: Option<SectionId>, ordinal: u32) -> Result<Self, DocumentError> {
        Ok(Self {
            parent_id,
            ordinal: SectionOrdinal::new(ordinal)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SectionContent {
    heading: Title,
    body: Body,
    kind: SectionKind,
}

impl SectionContent {
    pub(super) const fn new(heading: Title, body: Body, kind: SectionKind) -> Self {
        Self {
            heading,
            body,
            kind,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SectionSnapshot {
    section_id: SectionId,
    parent_section_id: Option<SectionId>,
    ordinal: SectionOrdinal,
    heading: Title,
    body: Body,
    kind: SectionKind,
    archived: bool,
    last_sequence: u64,
}

impl SectionSnapshot {
    pub(super) fn new(
        section_id: SectionId,
        placement: SectionPlacement,
        content: SectionContent,
        archived: bool,
        last_sequence: u64,
    ) -> Self {
        Self {
            section_id,
            parent_section_id: placement.parent_id,
            ordinal: placement.ordinal,
            heading: content.heading,
            body: content.body,
            kind: content.kind,
            archived,
            last_sequence,
        }
    }

    pub(super) const fn section_id(&self) -> &SectionId {
        &self.section_id
    }

    pub(super) const fn parent_section_id(&self) -> Option<&SectionId> {
        self.parent_section_id.as_ref()
    }

    pub(super) const fn ordinal(&self) -> SectionOrdinal {
        self.ordinal
    }

    pub(super) const fn heading(&self) -> &Title {
        &self.heading
    }

    pub(super) const fn body(&self) -> &Body {
        &self.body
    }

    pub(super) const fn kind(&self) -> SectionKind {
        self.kind
    }

    pub(super) const fn archived(&self) -> bool {
        self.archived
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum DocumentEditOperation {
    Insert {
        section_id: SectionId,
        placement: SectionPlacement,
        content: SectionContent,
    },
    Replace {
        section_id: SectionId,
        content: SectionContent,
    },
    Move {
        section_id: SectionId,
        placement: SectionPlacement,
    },
    Archive {
        section_id: SectionId,
    },
    Restore {
        section_id: SectionId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DocumentEditBatch {
    expected_generation: u64,
    operations: Vec<DocumentEditOperation>,
}

impl DocumentEditBatch {
    pub(super) fn new(
        expected_generation: u64,
        operations: Vec<DocumentEditOperation>,
    ) -> Result<Self, DocumentError> {
        if operations.is_empty() {
            return Err(DocumentError::EmptyBatch);
        }
        if operations.len() > MAX_EDIT_OPERATIONS {
            return Err(DocumentError::TooManyOperations);
        }
        Ok(Self {
            expected_generation,
            operations,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DocumentDraft {
    title: Title,
    generation: u64,
    sections: Vec<SectionSnapshot>,
}

impl DocumentDraft {
    #[cfg(test)]
    pub(super) const fn empty(title: Title) -> Self {
        Self {
            title,
            generation: 0,
            sections: Vec::new(),
        }
    }

    pub(super) fn from_parts(
        title: Title,
        generation: u64,
        sections: Vec<SectionSnapshot>,
    ) -> Result<Self, DocumentError> {
        let draft = Self {
            title,
            generation,
            sections,
        };
        validate_document(&draft.sections)?;
        Ok(draft)
    }

    pub(super) fn edited(
        &self,
        batch: &DocumentEditBatch,
        event_sequence: u64,
    ) -> Result<Self, DocumentError> {
        self.edited_with_effects(batch, event_sequence)
            .map(|(candidate, _)| candidate)
    }

    pub(super) fn edited_with_effects(
        &self,
        batch: &DocumentEditBatch,
        event_sequence: u64,
    ) -> Result<(Self, Vec<SectionId>), DocumentError> {
        if batch.expected_generation != self.generation {
            return Err(DocumentError::GenerationMismatch {
                expected: batch.expected_generation,
                actual: self.generation,
            });
        }
        let mut candidate = self.clone();
        let mut affected_sections = Vec::new();
        for operation in &batch.operations {
            let before = candidate.clone();
            let reindexed_section_ids = candidate.apply(operation, event_sequence)?;
            affected_sections.extend(candidate.affected_section_ids(
                &before,
                operation,
                reindexed_section_ids,
            )?);
        }
        validate_document(&candidate.sections)?;
        candidate.generation =
            candidate
                .generation
                .checked_add(1)
                .ok_or(DocumentError::GenerationMismatch {
                    expected: batch.expected_generation,
                    actual: candidate.generation,
                })?;
        Ok((candidate, affected_sections))
    }

    fn affected_section_ids(
        &self,
        before: &Self,
        operation: &DocumentEditOperation,
        mut reindexed_section_ids: Vec<SectionId>,
    ) -> Result<Vec<SectionId>, DocumentError> {
        match operation {
            DocumentEditOperation::Insert { section_id, .. }
            | DocumentEditOperation::Replace { section_id, .. } => Ok(vec![section_id.clone()]),
            DocumentEditOperation::Archive { .. } | DocumentEditOperation::Restore { .. } => {
                let mut affected = self
                    .sections
                    .iter()
                    .filter(|section| {
                        before
                            .section(&section.section_id)
                            .is_ok_and(|prior| prior.archived != section.archived)
                    })
                    .map(|section| section.section_id.clone())
                    .collect::<Vec<_>>();
                affected.sort();
                Ok(affected)
            }
            DocumentEditOperation::Move { .. } => {
                reindexed_section_ids.sort();
                Ok(reindexed_section_ids)
            }
        }
    }

    fn apply(
        &mut self,
        operation: &DocumentEditOperation,
        event_sequence: u64,
    ) -> Result<Vec<SectionId>, DocumentError> {
        match operation {
            DocumentEditOperation::Insert {
                section_id,
                placement,
                content,
            } => {
                if self
                    .sections
                    .iter()
                    .any(|section| section.section_id == *section_id)
                {
                    return Err(DocumentError::DuplicateSection(section_id.clone()));
                }
                if self.sections.len() == MAX_DOCUMENT_SECTIONS {
                    return Err(DocumentError::TooManySections);
                }
                self.sections.push(SectionSnapshot::new(
                    section_id.clone(),
                    SectionPlacement::new(placement.parent_id.clone(), 1)?,
                    content.clone(),
                    false,
                    event_sequence,
                ));
                self.place(section_id, placement, event_sequence)?;
                Ok(Vec::new())
            }
            DocumentEditOperation::Replace {
                section_id,
                content,
            } => {
                let section = self.section_mut(section_id)?;
                section.heading = content.heading.clone();
                section.body = content.body.clone();
                section.kind = content.kind;
                section.last_sequence = event_sequence;
                Ok(Vec::new())
            }
            DocumentEditOperation::Move {
                section_id,
                placement,
            } => self.place(section_id, placement, event_sequence),
            DocumentEditOperation::Archive { section_id } => {
                let subtree = self.subtree(section_id)?;
                for section in &mut self.sections {
                    if subtree.contains(&section.section_id) {
                        section.archived = true;
                        section.last_sequence = event_sequence;
                    }
                }
                Ok(Vec::new())
            }
            DocumentEditOperation::Restore { section_id } => {
                let subtree = self.subtree(section_id)?;
                let root = self.section(section_id)?;
                if let Some(parent_id) = &root.parent_section_id
                    && !subtree.contains(parent_id)
                    && self.section(parent_id)?.archived
                {
                    return Err(DocumentError::ArchivedAncestor);
                }
                for section in &mut self.sections {
                    if subtree.contains(&section.section_id) {
                        section.archived = false;
                        section.last_sequence = event_sequence;
                    }
                }
                Ok(Vec::new())
            }
        }
    }

    fn place(
        &mut self,
        section_id: &SectionId,
        placement: &SectionPlacement,
        event_sequence: u64,
    ) -> Result<Vec<SectionId>, DocumentError> {
        let old_parent = self.section(section_id)?.parent_section_id.clone();
        let new_parent = placement.parent_id.clone();
        let mut siblings = self
            .sections
            .iter()
            .filter(|section| {
                section.section_id != *section_id && section.parent_section_id == new_parent
            })
            .map(|section| (section.ordinal, section.section_id.clone()))
            .collect::<Vec<_>>();
        siblings.sort();
        let maximum = u32::try_from(siblings.len() + 1).unwrap_or(u32::MAX);
        let desired = placement.ordinal.get();
        if desired > maximum {
            return Err(DocumentError::InvalidOrdinal {
                ordinal: desired,
                maximum,
            });
        }
        siblings.insert(
            usize::try_from(desired - 1).expect("u32 ordinal fits usize"),
            (placement.ordinal, section_id.clone()),
        );
        {
            let section = self.section_mut(section_id)?;
            section.parent_section_id.clone_from(&new_parent);
            section.last_sequence = event_sequence;
        }
        let mut reindexed_section_ids =
            self.reindex_siblings(new_parent.as_ref(), &siblings, event_sequence)?;
        if old_parent != new_parent {
            let mut old_siblings = self
                .sections
                .iter()
                .filter(|section| section.parent_section_id == old_parent)
                .map(|section| (section.ordinal, section.section_id.clone()))
                .collect::<Vec<_>>();
            old_siblings.sort();
            reindexed_section_ids.extend(self.reindex_siblings(
                old_parent.as_ref(),
                &old_siblings,
                event_sequence,
            )?);
        }
        Ok(reindexed_section_ids)
    }

    fn reindex_siblings(
        &mut self,
        parent_id: Option<&SectionId>,
        siblings: &[(SectionOrdinal, SectionId)],
        event_sequence: u64,
    ) -> Result<Vec<SectionId>, DocumentError> {
        let mut reindexed_section_ids = Vec::with_capacity(siblings.len());
        for (index, (_, section_id)) in siblings.iter().enumerate() {
            let section = self.section_mut(section_id)?;
            section.ordinal = SectionOrdinal::new(u32::try_from(index + 1).unwrap_or(u32::MAX))?;
            section.last_sequence = event_sequence;
            debug_assert_eq!(section.parent_section_id.as_ref(), parent_id);
            reindexed_section_ids.push(section_id.clone());
        }
        Ok(reindexed_section_ids)
    }

    fn section(&self, section_id: &SectionId) -> Result<&SectionSnapshot, DocumentError> {
        self.sections
            .iter()
            .find(|section| section.section_id == *section_id)
            .ok_or_else(|| DocumentError::UnknownSection(section_id.clone()))
    }

    fn section_mut(
        &mut self,
        section_id: &SectionId,
    ) -> Result<&mut SectionSnapshot, DocumentError> {
        self.sections
            .iter_mut()
            .find(|section| section.section_id == *section_id)
            .ok_or_else(|| DocumentError::UnknownSection(section_id.clone()))
    }

    fn subtree(&self, root: &SectionId) -> Result<HashSet<SectionId>, DocumentError> {
        self.section(root)?;
        let mut subtree = HashSet::from([root.clone()]);
        loop {
            let before = subtree.len();
            for section in &self.sections {
                if section
                    .parent_section_id
                    .as_ref()
                    .is_some_and(|parent| subtree.contains(parent))
                {
                    subtree.insert(section.section_id.clone());
                }
            }
            if subtree.len() == before {
                return Ok(subtree);
            }
        }
    }

    pub(super) const fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) const fn title(&self) -> &Title {
        &self.title
    }

    pub(super) fn sections(&self) -> &[SectionSnapshot] {
        &self.sections
    }

    pub(super) fn ordered_sections(&self) -> Result<Vec<&SectionSnapshot>, DocumentError> {
        ordered_sections(&self.sections)
    }

    pub(super) fn content_digest(&self) -> Result<ContentDigest, DocumentError> {
        #[derive(Serialize)]
        struct CanonicalDocument<'a> {
            framing: &'static str,
            title: &'a str,
            sections: Vec<CanonicalSection<'a>>,
        }

        #[derive(Serialize)]
        struct CanonicalSection<'a> {
            parent_index: Option<usize>,
            ordinal: u32,
            heading: &'a str,
            body: &'a str,
            kind: SectionKind,
            archived: bool,
        }

        let ordered = self.ordered_sections()?;
        let indexes = ordered
            .iter()
            .enumerate()
            .map(|(index, section)| (&section.section_id, index))
            .collect::<BTreeMap<_, _>>();
        let sections = ordered
            .into_iter()
            .map(|section| CanonicalSection {
                parent_index: section
                    .parent_section_id
                    .as_ref()
                    .and_then(|parent| indexes.get(parent).copied()),
                ordinal: section.ordinal.get(),
                heading: section.heading.as_str(),
                body: section.body.as_str(),
                kind: section.kind,
                archived: section.archived,
            })
            .collect();
        let bytes = serde_json::to_vec(&CanonicalDocument {
            framing: "pisct:coordination:document-content:v1",
            title: self.title.as_str(),
            sections,
        })
        .expect("canonical document serialization cannot fail");
        ContentDigest::parse(sha256::digest_hex(&bytes)).map_err(|_| {
            DocumentError::InvalidReadBound {
                field: "content digest",
            }
        })
    }
}

pub(super) struct CanonicalMarkdownSection<'a> {
    pub(super) number: String,
    pub(super) heading: &'a Title,
    pub(super) body: &'a Body,
}

pub(super) fn canonical_markdown(
    path: &HierarchyPath,
    title: &Title,
    sections: &[CanonicalMarkdownSection<'_>],
) -> String {
    let mut output = format!("# {path} {}\n", title.as_str());
    for section in sections {
        output.push('\n');
        let level = section.number.bytes().filter(|byte| *byte == b'.').count() + 2;
        output.push_str(&"#".repeat(level));
        output.push(' ');
        output.push_str(&section.number);
        output.push_str(". ");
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

fn validate_document(sections: &[SectionSnapshot]) -> Result<(), DocumentError> {
    if sections.len() > MAX_DOCUMENT_SECTIONS {
        return Err(DocumentError::TooManySections);
    }
    let by_id = sections
        .iter()
        .map(|section| (&section.section_id, section))
        .collect::<BTreeMap<_, _>>();
    if by_id.len() != sections.len() {
        let duplicate = sections
            .iter()
            .find(|section| {
                sections
                    .iter()
                    .filter(|candidate| candidate.section_id == section.section_id)
                    .count()
                    > 1
            })
            .expect("duplicate section exists");
        return Err(DocumentError::DuplicateSection(
            duplicate.section_id.clone(),
        ));
    }
    let mut sibling_ordinals: BTreeMap<Option<&SectionId>, BTreeSet<u32>> = BTreeMap::new();
    for section in sections {
        if let Some(parent_id) = &section.parent_section_id {
            let parent = by_id
                .get(parent_id)
                .ok_or_else(|| DocumentError::UnknownParent(parent_id.clone()))?;
            if parent.archived && !section.archived {
                return Err(DocumentError::ArchivedParent);
            }
        }
        sibling_ordinals
            .entry(section.parent_section_id.as_ref())
            .or_default()
            .insert(section.ordinal.get());
        let mut cursor = section.parent_section_id.as_ref();
        let mut depth = 1;
        let mut visited = HashSet::from([&section.section_id]);
        while let Some(parent_id) = cursor {
            if !visited.insert(parent_id) {
                return Err(DocumentError::SectionCycle);
            }
            depth += 1;
            if depth > MAX_SECTION_DEPTH {
                return Err(DocumentError::SectionDepthExceeded);
            }
            cursor = by_id
                .get(parent_id)
                .ok_or_else(|| DocumentError::UnknownParent(parent_id.clone()))?
                .parent_section_id
                .as_ref();
        }
    }
    for ordinals in sibling_ordinals.values() {
        let expected =
            (1..=u32::try_from(ordinals.len()).unwrap_or(u32::MAX)).collect::<BTreeSet<_>>();
        if *ordinals != expected {
            let ordinal = expected
                .symmetric_difference(ordinals)
                .next()
                .copied()
                .unwrap_or(0);
            return Err(DocumentError::InvalidOrdinal {
                ordinal,
                maximum: u32::try_from(ordinals.len()).unwrap_or(u32::MAX),
            });
        }
    }
    Ok(())
}

fn ordered_sections(sections: &[SectionSnapshot]) -> Result<Vec<&SectionSnapshot>, DocumentError> {
    validate_document(sections)?;
    let mut children: BTreeMap<Option<&SectionId>, Vec<&SectionSnapshot>> = BTreeMap::new();
    for section in sections {
        children
            .entry(section.parent_section_id.as_ref())
            .or_default()
            .push(section);
    }
    for siblings in children.values_mut() {
        siblings.sort_by_key(|section| section.ordinal);
    }
    let mut ordered = Vec::with_capacity(sections.len());
    visit_ordered(None, &children, &mut ordered);
    Ok(ordered)
}

pub(super) fn display_numbers(
    sections: &[SectionSnapshot],
) -> Result<BTreeMap<SectionId, String>, DocumentError> {
    validate_document(sections)?;
    let mut children: BTreeMap<Option<&SectionId>, Vec<&SectionSnapshot>> = BTreeMap::new();
    for section in sections.iter().filter(|section| !section.archived) {
        children
            .entry(section.parent_section_id.as_ref())
            .or_default()
            .push(section);
    }
    for siblings in children.values_mut() {
        siblings.sort_by_key(|section| section.ordinal);
    }
    let mut output = BTreeMap::new();
    visit_numbered(None, &[], &children, &mut output);
    Ok(output)
}

fn visit_ordered<'a>(
    parent: Option<&SectionId>,
    children: &BTreeMap<Option<&'a SectionId>, Vec<&'a SectionSnapshot>>,
    ordered: &mut Vec<&'a SectionSnapshot>,
) {
    if let Some(siblings) = children.get(&parent) {
        for section in siblings {
            ordered.push(section);
            visit_ordered(Some(&section.section_id), children, ordered);
        }
    }
}

fn visit_numbered(
    parent: Option<&SectionId>,
    prefix: &[u32],
    children: &BTreeMap<Option<&SectionId>, Vec<&SectionSnapshot>>,
    output: &mut BTreeMap<SectionId, String>,
) {
    if let Some(siblings) = children.get(&parent) {
        for (index, section) in siblings.iter().enumerate() {
            let mut number = prefix.to_vec();
            number.push(u32::try_from(index + 1).unwrap_or(u32::MAX));
            output.insert(
                section.section_id.clone(),
                number
                    .iter()
                    .map(|component| format!("{component:02}"))
                    .collect::<Vec<_>>()
                    .join("."),
            );
            visit_numbered(Some(&section.section_id), &number, children, output);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedEditDocument {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    expected_workspace_sequence: u64,
    path: HierarchyPath,
    batch: DocumentEditBatch,
}

impl NormalizedEditDocument {
    pub(super) const fn new(
        command_id: CommandId,
        workspace_id: WorkspaceId,
        expected_workspace_sequence: u64,
        path: HierarchyPath,
        batch: DocumentEditBatch,
    ) -> Self {
        Self {
            command_id,
            workspace_id,
            expected_workspace_sequence,
            path,
            batch,
        }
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

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn batch(&self) -> &DocumentEditBatch {
        &self.batch
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedPublishRevision {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    expected_workspace_sequence: u64,
    path: HierarchyPath,
    expected_document_generation: u64,
}

impl NormalizedPublishRevision {
    pub(super) const fn new(
        command_id: CommandId,
        workspace_id: WorkspaceId,
        expected_workspace_sequence: u64,
        path: HierarchyPath,
        expected_document_generation: u64,
    ) -> Self {
        Self {
            command_id,
            workspace_id,
            expected_workspace_sequence,
            path,
            expected_document_generation,
        }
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

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn expected_document_generation(&self) -> u64 {
        self.expected_document_generation
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedPublishSnapshot {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    expected_workspace_sequence: u64,
    scope: HierarchyPath,
    revisions: Vec<RevisionPath>,
}

impl NormalizedPublishSnapshot {
    pub(super) fn new(
        command_id: CommandId,
        workspace_id: WorkspaceId,
        expected_workspace_sequence: u64,
        scope: HierarchyPath,
        revisions: Vec<RevisionPath>,
    ) -> Result<Self, DocumentError> {
        if revisions.is_empty() {
            return Err(DocumentError::EmptyRevisionSelection);
        }
        let mut unique = BTreeSet::new();
        for revision in &revisions {
            if !unique.insert(revision.clone()) {
                return Err(DocumentError::DuplicateRevisionSelection(revision.clone()));
            }
        }
        Ok(Self {
            command_id,
            workspace_id,
            expected_workspace_sequence,
            scope,
            revisions,
        })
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

    pub(super) const fn scope(&self) -> &HierarchyPath {
        &self.scope
    }

    pub(super) fn revisions(&self) -> &[RevisionPath] {
        &self.revisions
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedRecordFinding {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    expected_workspace_sequence: u64,
    snapshot_id: PlanningSnapshotId,
    revision_path: RevisionPath,
    section_id: SectionId,
    severity: FindingSeverity,
    summary: Title,
    detail: Body,
}

impl NormalizedRecordFinding {
    #[expect(
        clippy::too_many_arguments,
        reason = "the normalized finding identity and content are one atomic command"
    )]
    #[cfg(test)]
    pub(super) const fn new(
        command_id: CommandId,
        workspace_id: WorkspaceId,
        expected_workspace_sequence: u64,
        snapshot_id: PlanningSnapshotId,
        revision_path: RevisionPath,
        section_id: SectionId,
        severity: FindingSeverity,
        summary: Title,
        detail: Body,
    ) -> Self {
        Self {
            command_id,
            workspace_id,
            expected_workspace_sequence,
            snapshot_id,
            revision_path,
            section_id,
            severity,
            summary,
            detail,
        }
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

    pub(super) const fn snapshot_id(&self) -> &PlanningSnapshotId {
        &self.snapshot_id
    }

    pub(super) const fn revision_path(&self) -> &RevisionPath {
        &self.revision_path
    }

    pub(super) const fn section_id(&self) -> &SectionId {
        &self.section_id
    }

    pub(super) const fn severity(&self) -> FindingSeverity {
        self.severity
    }

    pub(super) const fn summary(&self) -> &Title {
        &self.summary
    }

    pub(super) const fn detail(&self) -> &Body {
        &self.detail
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CanonicalEntityCreatedEvent {
    intent: NormalizedCreateIntent,
    entity_id: EntityId,
    document_id: DocumentId,
    path: HierarchyPath,
    repository_id: Option<RepositoryId>,
}

impl CanonicalEntityCreatedEvent {
    pub(super) fn new(
        intent: NormalizedCreateIntent,
        entity_id: EntityId,
        document_id: DocumentId,
        path: HierarchyPath,
        repository_id: Option<RepositoryId>,
    ) -> Self {
        Self {
            intent,
            entity_id,
            document_id,
            path,
            repository_id,
        }
    }

    pub(super) const fn intent(&self) -> &NormalizedCreateIntent {
        &self.intent
    }

    pub(super) const fn entity_id(&self) -> &EntityId {
        &self.entity_id
    }

    pub(super) const fn document_id(&self) -> &DocumentId {
        &self.document_id
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn repository_id(&self) -> Option<&RepositoryId> {
        self.repository_id.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DocumentEditedEvent {
    pub(super) workspace_id: WorkspaceId,
    pub(super) document_id: DocumentId,
    pub(super) path: HierarchyPath,
    pub(super) draft: DocumentDraft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RevisionSnapshot {
    pub(super) revision_id: DocumentRevisionId,
    pub(super) document_id: DocumentId,
    pub(super) revision_path: RevisionPath,
    pub(super) entity_path: HierarchyPath,
    pub(super) title: Title,
    pub(super) content_digest: ContentDigest,
    pub(super) sections: Vec<SectionSnapshot>,
}

impl RevisionSnapshot {
    pub(super) fn ordered_sections(&self) -> Result<Vec<&SectionSnapshot>, DocumentError> {
        ordered_sections(&self.sections)
    }

    pub(super) fn validated_content_digest(&self) -> Result<ContentDigest, DocumentError> {
        DocumentDraft::from_parts(self.title.clone(), 0, self.sections.clone())?.content_digest()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RevisionPublishedEvent {
    pub(super) workspace_id: WorkspaceId,
    pub(super) revision: RevisionSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) sequence_candidate: Option<super::sequence::FrozenSequenceCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SnapshotPublishedEvent {
    pub(super) workspace_id: WorkspaceId,
    pub(super) snapshot_id: PlanningSnapshotId,
    pub(super) scope: HierarchyPath,
    pub(super) content_digest: ContentDigest,
    pub(super) revisions: Vec<(HierarchyPath, DocumentRevisionId)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FindingRecordedEvent {
    pub(super) workspace_id: WorkspaceId,
    pub(super) finding_id: FindingId,
    pub(super) snapshot_id: PlanningSnapshotId,
    pub(super) revision_id: DocumentRevisionId,
    pub(super) revision_path: RevisionPath,
    pub(super) section_id: SectionId,
    pub(super) severity: FindingSeverity,
    pub(super) summary: Title,
    pub(super) detail: Body,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct SectionRead {
    section_id: SectionId,
    parent_section_id: Option<SectionId>,
    display_number: Option<String>,
    heading: Title,
    body: Body,
    kind: SectionKind,
    archived: bool,
}

impl SectionRead {
    pub(super) fn from_snapshot(
        section: &SectionSnapshot,
        display_number: Option<String>,
        body_limit: usize,
    ) -> Result<Self, DocumentError> {
        if body_limit == 0 || body_limit > MAX_BODY_READ_BYTES {
            return Err(DocumentError::InvalidReadBound {
                field: "body_limit",
            });
        }
        Ok(Self {
            section_id: section.section_id.clone(),
            parent_section_id: section.parent_section_id.clone(),
            display_number,
            heading: section.heading.clone(),
            body: Body::normalize(truncate_utf8(section.body.as_str(), body_limit))
                .expect("truncated normalized body remains valid"),
            kind: section.kind,
            archived: section.archived,
        })
    }

    pub(super) const fn section_id(&self) -> &SectionId {
        &self.section_id
    }

    pub(super) const fn display_number(&self) -> Option<&String> {
        self.display_number.as_ref()
    }

    pub(super) const fn parent_section_id(&self) -> Option<&SectionId> {
        self.parent_section_id.as_ref()
    }

    pub(super) const fn heading(&self) -> &Title {
        &self.heading
    }

    pub(super) const fn body(&self) -> &Body {
        &self.body
    }

    pub(super) const fn kind(&self) -> SectionKind {
        self.kind
    }

    pub(super) const fn archived(&self) -> bool {
        self.archived
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct DocumentRead {
    path: HierarchyPath,
    revision_path: Option<RevisionPath>,
    title: Title,
    generation: Option<u64>,
    total_sections: usize,
    sections: Vec<SectionRead>,
}

impl DocumentRead {
    pub(super) fn from_draft(
        path: HierarchyPath,
        draft: &DocumentDraft,
        offset: usize,
        limit: usize,
        body_limit: usize,
    ) -> Result<Self, DocumentError> {
        Self::from_sections(
            path,
            None,
            draft.title.clone(),
            Some(draft.generation),
            &draft.sections,
            offset,
            limit,
            body_limit,
        )
    }

    pub(super) fn from_revision(
        revision: &RevisionSnapshot,
        offset: usize,
        limit: usize,
        body_limit: usize,
    ) -> Result<Self, DocumentError> {
        Self::from_sections(
            revision.entity_path.clone(),
            Some(revision.revision_path.clone()),
            revision.title.clone(),
            None,
            &revision.sections,
            offset,
            limit,
            body_limit,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the bounded read constructor receives one complete persisted document view"
    )]
    fn from_sections(
        path: HierarchyPath,
        revision_path: Option<RevisionPath>,
        title: Title,
        generation: Option<u64>,
        sections: &[SectionSnapshot],
        offset: usize,
        limit: usize,
        body_limit: usize,
    ) -> Result<Self, DocumentError> {
        if limit == 0 || limit > MAX_READ_SECTIONS {
            return Err(DocumentError::InvalidReadBound { field: "limit" });
        }
        if body_limit == 0 || body_limit > MAX_BODY_READ_BYTES {
            return Err(DocumentError::InvalidReadBound {
                field: "body_limit",
            });
        }
        let numbers = display_numbers(sections)?;
        let ordered = ordered_sections(sections)?;
        let reads = ordered
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|section| {
                SectionRead::from_snapshot(
                    section,
                    numbers.get(&section.section_id).cloned(),
                    body_limit,
                )
                .expect("document read bounds were validated")
            })
            .collect();
        Ok(Self {
            path,
            revision_path,
            title,
            generation,
            total_sections: sections.len(),
            sections: reads,
        })
    }

    pub(super) fn sections(&self) -> &[SectionRead] {
        &self.sections
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn revision_path(&self) -> Option<&RevisionPath> {
        self.revision_path.as_ref()
    }

    pub(super) const fn title(&self) -> &Title {
        &self.title
    }

    pub(super) const fn generation(&self) -> Option<u64> {
        self.generation
    }

    pub(super) const fn total_sections(&self) -> usize {
        self.total_sections
    }
}

pub(super) fn truncate_utf8(value: &str, byte_limit: usize) -> String {
    if value.len() <= byte_limit {
        return value.to_owned();
    }
    let mut end = byte_limit;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_read_sources_reuse_copyable_search_tokens() {
        let revision = ClosedDocumentReadSource::Revision {
            revision_path: RevisionPath::parse("P01/I01/S01/C01/T01/V01").expect("revision"),
        };
        assert_eq!(
            revision.token().expect("revision token").as_str(),
            "P01/I01/S01/C01/T01/V01"
        );
        let draft = ClosedDocumentReadSource::Draft {
            path: HierarchyPath::parse("P01/I01/S01/C01/T01").expect("path"),
            generation: 7,
            basis_digest: ContentDigest::parse(
                "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            )
            .expect("digest"),
        };
        assert_eq!(
            draft.token().expect("draft token").as_str(),
            "draft:P01/I01/S01/C01/T01/G7@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        );
    }

    #[test]
    fn closed_read_selector_preserves_section_identity() {
        let section_id =
            SectionId::parse("00000000-0000-7000-8000-000000000001").expect("section id");
        let selector = ClosedDocumentReadLocator::Section(section_id.clone());
        assert_eq!(
            selector.token().expect("section selector").as_str(),
            section_id.to_string()
        );
    }

    #[test]
    fn truncate_utf8_stops_only_at_scalar_boundaries() {
        assert_eq!(truncate_utf8("aé😀z", 2), "a");
        assert_eq!(truncate_utf8("aé😀z", 3), "aé");
        assert_eq!(truncate_utf8("aé😀z", 7), "aé😀");
    }
}
