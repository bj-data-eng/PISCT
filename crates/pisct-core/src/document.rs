//! Structured planning documents and exact immutable section references.

use std::{fmt, num::NonZeroU32};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{
    limits::CoreLimits,
    model::DraftRevision,
    path::{ClauseNumber, RevisionLocator},
};

/// A failure to construct, resolve, or edit a structured planning document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DocumentError {
    /// A title, heading, or reference name was empty after normalization.
    EmptyText,
    /// Text contained a NUL or unsupported control character.
    InvalidText,
    /// The document contains more sections than its configured limit.
    TooManySections,
    /// The document section tree exceeds its configured depth.
    DepthExceeded,
    /// The normalized document exceeds its configured byte limit.
    DocumentTooLarge,
    /// A clause does not resolve in this exact document revision.
    UnknownClause,
    /// A one-indexed insertion position was zero or outside its contextual range.
    InvalidPosition,
    /// An edit was based on an older or newer draft revision.
    StaleDraft,
    /// The draft revision number cannot advance without wrapping.
    RevisionExhausted,
    /// A section cannot be moved beneath itself or one of its descendants.
    SectionCycle,
    /// Named references were duplicated or not in canonical lexical order.
    NonCanonicalReferences,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::EmptyText => "document text must not be empty after normalization",
            Self::InvalidText => "document text contains an unsupported control character",
            Self::TooManySections => "document contains too many sections",
            Self::DepthExceeded => "document section tree exceeds its configured depth",
            Self::DocumentTooLarge => "document exceeds its configured byte limit",
            Self::UnknownClause => "ISO 2145 clause does not exist in this document",
            Self::InvalidPosition => "section positions are one-indexed and must be in range",
            Self::StaleDraft => "draft revision is no longer current",
            Self::RevisionExhausted => "draft revision range is exhausted",
            Self::SectionCycle => "section move would create a cycle",
            Self::NonCanonicalReferences => {
                "named references must be unique and in canonical lexical order"
            }
        })
    }
}

impl std::error::Error for DocumentError {}

/// Canonical single-line text used for an H1 title or section heading.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Heading(Box<str>);

impl Heading {
    /// Normalizes surrounding and repeated whitespace into one ASCII space.
    pub fn new(value: impl AsRef<str>) -> Result<Self, DocumentError> {
        normalize_inline(value.as_ref()).map(Self)
    }

    /// Borrows the canonical heading text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Heading {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Heading {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Heading {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let value = Self::new(&authored).map_err(de::Error::custom)?;
        if value.as_str() != authored {
            return Err(de::Error::custom("heading text is not canonical"));
        }
        Ok(value)
    }
}

/// Canonical UTF-8 Markdown source with LF line endings.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MarkdownBody(Box<str>);

impl MarkdownBody {
    /// Normalizes CRLF and lone CR line endings and rejects unsupported controls.
    pub fn new(value: impl AsRef<str>) -> Result<Self, DocumentError> {
        let value = value.as_ref();
        if value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
        {
            return Err(DocumentError::InvalidText);
        }
        Ok(Self(value.replace("\r\n", "\n").replace('\r', "\n").into()))
    }

    /// Borrows the canonical Markdown source.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for MarkdownBody {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for MarkdownBody {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let value = Self::new(&authored).map_err(de::Error::custom)?;
        if value.as_str() != authored {
            return Err(de::Error::custom("Markdown body is not LF-canonical"));
        }
        Ok(value)
    }
}

/// One ordered planning-document section and its ordered children.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentSection {
    heading: Heading,
    body: MarkdownBody,
    children: Vec<Self>,
}

impl DocumentSection {
    /// Constructs a section from intrinsically valid content and children.
    #[must_use]
    pub fn new(heading: Heading, body: MarkdownBody, children: Vec<Self>) -> Self {
        Self {
            heading,
            body,
            children,
        }
    }

    /// Borrows the canonical heading.
    #[must_use]
    pub const fn heading(&self) -> &Heading {
        &self.heading
    }

    /// Borrows the canonical Markdown body.
    #[must_use]
    pub const fn body(&self) -> &MarkdownBody {
        &self.body
    }

    /// Borrows the ordered child sections.
    #[must_use]
    pub fn children(&self) -> &[Self] {
        &self.children
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SectionWire {
    heading: Heading,
    body: MarkdownBody,
    children: Vec<SectionWire>,
}

impl From<&DocumentSection> for SectionWire {
    fn from(value: &DocumentSection) -> Self {
        Self {
            heading: value.heading.clone(),
            body: value.body.clone(),
            children: value.children.iter().map(Self::from).collect(),
        }
    }
}

impl From<SectionWire> for DocumentSection {
    fn from(value: SectionWire) -> Self {
        Self::new(
            value.heading,
            value.body,
            value.children.into_iter().map(Self::from).collect(),
        )
    }
}

impl Serialize for DocumentSection {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        SectionWire::from(self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DocumentSection {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(SectionWire::deserialize(deserializer)?.into())
    }
}

/// An H1 title and ordered H2-and-deeper section tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanningDocument {
    title: Heading,
    sections: Vec<DocumentSection>,
}

impl PlanningDocument {
    /// Constructs and contextually validates a document.
    pub fn new(
        title: Heading,
        sections: Vec<DocumentSection>,
        limits: &CoreLimits,
    ) -> Result<Self, DocumentError> {
        let document = Self { title, sections };
        document.validate(limits)?;
        Ok(document)
    }

    /// Borrows the unnumbered H1 title.
    #[must_use]
    pub const fn title(&self) -> &Heading {
        &self.title
    }

    /// Borrows the ordered top-level sections, numbered 1, 2, and so on.
    #[must_use]
    pub fn sections(&self) -> &[DocumentSection] {
        &self.sections
    }

    /// Resolves one current ISO 2145 clause without exposing storage identities.
    #[must_use]
    pub fn section(&self, clause: &ClauseNumber) -> Option<&DocumentSection> {
        section_at(&self.sections, &clause.zero_based_indices())
    }

    /// Revalidates this normalized document against persisted limits.
    pub fn validate(&self, limits: &CoreLimits) -> Result<(), DocumentError> {
        let mut section_count = 0usize;
        let mut bytes = self.title.as_str().len();
        validate_sections(&self.sections, 1, limits, &mut section_count, &mut bytes)?;
        if bytes > limits.max_document_bytes() {
            return Err(DocumentError::DocumentTooLarge);
        }
        Ok(())
    }

    fn apply(&mut self, edit: SectionEdit) -> Result<(), DocumentError> {
        match edit.kind {
            SectionEditKind::Insert {
                parent,
                position,
                section,
            } => {
                let children = children_at_mut(
                    &mut self.sections,
                    parent
                        .as_ref()
                        .map(ClauseNumber::zero_based_indices)
                        .as_deref(),
                )?;
                insert_at(children, position, section)
            }
            SectionEditKind::ReplaceContent {
                clause,
                heading,
                body,
            } => {
                let section = section_at_mut(&mut self.sections, &clause.zero_based_indices())
                    .ok_or(DocumentError::UnknownClause)?;
                section.heading = heading;
                section.body = body;
                Ok(())
            }
            SectionEditKind::Remove { clause } => {
                remove_at(&mut self.sections, &clause.zero_based_indices())?;
                Ok(())
            }
            SectionEditKind::Move {
                clause,
                parent,
                position,
            } => {
                let source = clause.zero_based_indices();
                let mut destination = parent.as_ref().map(ClauseNumber::zero_based_indices);
                if destination
                    .as_ref()
                    .is_some_and(|destination| destination.starts_with(&source))
                {
                    return Err(DocumentError::SectionCycle);
                }
                let section = remove_at(&mut self.sections, &source)?;
                if let Some(destination) = destination.as_mut() {
                    adjust_after_removal(destination, &source);
                }
                let children = children_at_mut(&mut self.sections, destination.as_deref())?;
                insert_at(children, position, section)
            }
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DocumentWire {
    title: Heading,
    sections: Vec<DocumentSection>,
}

impl Serialize for PlanningDocument {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DocumentWire {
            title: self.title.clone(),
            sections: self.sections.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PlanningDocument {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DocumentWire::deserialize(deserializer)?;
        Self::new(wire.title, wire.sections, &CoreLimits::intrinsic_decode())
            .map_err(de::Error::custom)
    }
}

/// A mutable planning-document phase guarded by an exact draft revision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentDraft {
    revision: DraftRevision,
    document: PlanningDocument,
}

impl DocumentDraft {
    /// Starts a new draft at the supplied exact revision.
    #[must_use]
    pub const fn new(revision: DraftRevision, document: PlanningDocument) -> Self {
        Self { revision, document }
    }

    /// Returns the current stale-guard revision.
    #[must_use]
    pub const fn revision(&self) -> DraftRevision {
        self.revision
    }

    /// Borrows the current normalized document.
    #[must_use]
    pub const fn document(&self) -> &PlanningDocument {
        &self.document
    }

    /// Resolves a clause only when the caller holds the current draft revision.
    pub fn section(
        &self,
        expected: DraftRevision,
        clause: &ClauseNumber,
    ) -> Result<&DocumentSection, DocumentError> {
        if expected != self.revision {
            return Err(DocumentError::StaleDraft);
        }
        self.document
            .section(clause)
            .ok_or(DocumentError::UnknownClause)
    }

    /// Applies one clause-addressed edit and advances the draft revision atomically.
    pub fn edited(
        &self,
        expected: DraftRevision,
        edit: SectionEdit,
        limits: &CoreLimits,
    ) -> Result<Self, DocumentError> {
        if expected != self.revision {
            return Err(DocumentError::StaleDraft);
        }
        let revision = self
            .revision
            .checked_next()
            .ok_or(DocumentError::RevisionExhausted)?;
        let mut document = self.document.clone();
        document.apply(edit)?;
        document.validate(limits)?;
        Ok(Self { revision, document })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DraftWire {
    revision: DraftRevision,
    document: PlanningDocument,
}

impl Serialize for DocumentDraft {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftWire {
            revision: self.revision,
            document: self.document.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DocumentDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftWire::deserialize(deserializer)?;
        wire.document
            .validate(&CoreLimits::intrinsic_decode())
            .map_err(de::Error::custom)?;
        Ok(Self::new(wire.revision, wire.document))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
struct SectionPosition(NonZeroU32);

impl SectionPosition {
    fn new(position: u32) -> Result<Self, DocumentError> {
        NonZeroU32::new(position)
            .map(Self)
            .ok_or(DocumentError::InvalidPosition)
    }

    fn index(self) -> Result<usize, DocumentError> {
        usize::try_from(self.0.get() - 1).map_err(|_| DocumentError::InvalidPosition)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum SectionEditKind {
    Insert {
        parent: Option<ClauseNumber>,
        position: SectionPosition,
        section: DocumentSection,
    },
    ReplaceContent {
        clause: ClauseNumber,
        heading: Heading,
        body: MarkdownBody,
    },
    Remove {
        clause: ClauseNumber,
    },
    Move {
        clause: ClauseNumber,
        parent: Option<ClauseNumber>,
        position: SectionPosition,
    },
}

/// One stale-guarded edit addressed entirely by current ISO 2145 clauses.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct SectionEdit {
    kind: SectionEditKind,
}

impl SectionEdit {
    /// Inserts `section` at a one-indexed position under `parent` or H1.
    pub fn insert(
        parent: Option<ClauseNumber>,
        position: u32,
        section: DocumentSection,
    ) -> Result<Self, DocumentError> {
        Ok(Self {
            kind: SectionEditKind::Insert {
                parent,
                position: SectionPosition::new(position)?,
                section,
            },
        })
    }

    /// Replaces heading and Markdown while retaining the section's descendants.
    #[must_use]
    pub const fn replace_content(
        clause: ClauseNumber,
        heading: Heading,
        body: MarkdownBody,
    ) -> Self {
        Self {
            kind: SectionEditKind::ReplaceContent {
                clause,
                heading,
                body,
            },
        }
    }

    /// Removes the addressed section and its complete subtree.
    #[must_use]
    pub const fn remove(clause: ClauseNumber) -> Self {
        Self {
            kind: SectionEditKind::Remove { clause },
        }
    }

    /// Moves a complete subtree to a final one-indexed position.
    pub fn move_to(
        clause: ClauseNumber,
        parent: Option<ClauseNumber>,
        position: u32,
    ) -> Result<Self, DocumentError> {
        Ok(Self {
            kind: SectionEditKind::Move {
                clause,
                parent,
                position: SectionPosition::new(position)?,
            },
        })
    }
}

/// A normalized project-scoped reference name.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ReferenceName(Box<str>);

impl ReferenceName {
    /// Constructs a name after canonical inline-whitespace normalization.
    pub fn new(value: impl AsRef<str>) -> Result<Self, DocumentError> {
        normalize_inline(value.as_ref()).map(Self)
    }

    /// Borrows the canonical reference name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for ReferenceName {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ReferenceName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let value = Self::new(&authored).map_err(de::Error::custom)?;
        if value.as_str() != authored {
            return Err(de::Error::custom("reference name is not canonical"));
        }
        Ok(value)
    }
}

/// One project-scoped name resolved to an exact immutable planning clause.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NamedReference {
    name: ReferenceName,
    target: RevisionLocator,
}

impl NamedReference {
    /// Constructs an exact named planning reference.
    #[must_use]
    pub const fn new(name: ReferenceName, target: RevisionLocator) -> Self {
        Self { name, target }
    }

    /// Borrows the project-scoped name.
    #[must_use]
    pub const fn name(&self) -> &ReferenceName {
        &self.name
    }

    /// Borrows the immutable target.
    #[must_use]
    pub const fn target(&self) -> &RevisionLocator {
        &self.target
    }
}

/// A deterministic, duplicate-free list of named project references.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedReferenceSet(Box<[NamedReference]>);

impl NamedReferenceSet {
    /// Accepts only a strictly name-sorted, duplicate-free list.
    pub fn new(references: Vec<NamedReference>) -> Result<Self, DocumentError> {
        if references
            .windows(2)
            .any(|pair| pair[0].name() >= pair[1].name())
        {
            return Err(DocumentError::NonCanonicalReferences);
        }
        Ok(Self(references.into_boxed_slice()))
    }

    /// Borrows the canonical reference list.
    #[must_use]
    pub fn as_slice(&self) -> &[NamedReference] {
        &self.0
    }

    /// Returns the number of references.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Reports whether the set contains no references.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Resolves an exact normalized name without repository or document lookup.
    #[must_use]
    pub fn get(&self, name: &ReferenceName) -> Option<&RevisionLocator> {
        self.0
            .binary_search_by(|reference| reference.name().cmp(name))
            .ok()
            .map(|index| self.0[index].target())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NamedReferencesWire {
    references: Vec<NamedReference>,
}

impl Serialize for NamedReferenceSet {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        NamedReferencesWire {
            references: self.0.to_vec(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NamedReferenceSet {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = NamedReferencesWire::deserialize(deserializer)?;
        Self::new(wire.references).map_err(de::Error::custom)
    }
}

fn normalize_inline(value: &str) -> Result<Box<str>, DocumentError> {
    if value
        .chars()
        .any(|character| character.is_control() && !character.is_whitespace())
    {
        return Err(DocumentError::InvalidText);
    }
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return Err(DocumentError::EmptyText);
    }
    Ok(normalized.into_boxed_str())
}

fn validate_sections(
    sections: &[DocumentSection],
    depth: usize,
    limits: &CoreLimits,
    section_count: &mut usize,
    bytes: &mut usize,
) -> Result<(), DocumentError> {
    if !sections.is_empty() && depth > limits.max_document_depth() {
        return Err(DocumentError::DepthExceeded);
    }
    for section in sections {
        *section_count = section_count
            .checked_add(1)
            .ok_or(DocumentError::TooManySections)?;
        if *section_count > limits.max_sections_per_document() {
            return Err(DocumentError::TooManySections);
        }
        *bytes = bytes
            .checked_add(section.heading.as_str().len())
            .and_then(|total| total.checked_add(section.body.as_str().len()))
            .ok_or(DocumentError::DocumentTooLarge)?;
        if *bytes > limits.max_document_bytes() {
            return Err(DocumentError::DocumentTooLarge);
        }
        validate_sections(
            &section.children,
            depth.checked_add(1).ok_or(DocumentError::DepthExceeded)?,
            limits,
            section_count,
            bytes,
        )?;
    }
    Ok(())
}

fn section_at<'a>(
    sections: &'a [DocumentSection],
    indices: &[usize],
) -> Option<&'a DocumentSection> {
    let (first, remaining) = indices.split_first()?;
    let section = sections.get(*first)?;
    if remaining.is_empty() {
        Some(section)
    } else {
        section_at(&section.children, remaining)
    }
}

fn section_at_mut<'a>(
    sections: &'a mut [DocumentSection],
    indices: &[usize],
) -> Option<&'a mut DocumentSection> {
    let (first, remaining) = indices.split_first()?;
    let section = sections.get_mut(*first)?;
    if remaining.is_empty() {
        Some(section)
    } else {
        section_at_mut(&mut section.children, remaining)
    }
}

fn children_at_mut<'a>(
    sections: &'a mut Vec<DocumentSection>,
    parent: Option<&[usize]>,
) -> Result<&'a mut Vec<DocumentSection>, DocumentError> {
    match parent {
        None => Ok(sections),
        Some(parent) => section_at_mut(sections, parent)
            .map(|section| &mut section.children)
            .ok_or(DocumentError::UnknownClause),
    }
}

fn insert_at(
    sections: &mut Vec<DocumentSection>,
    position: SectionPosition,
    section: DocumentSection,
) -> Result<(), DocumentError> {
    let index = position.index()?;
    if index > sections.len() {
        return Err(DocumentError::InvalidPosition);
    }
    sections.insert(index, section);
    Ok(())
}

fn remove_at(
    sections: &mut Vec<DocumentSection>,
    indices: &[usize],
) -> Result<DocumentSection, DocumentError> {
    let (last, parent) = indices.split_last().ok_or(DocumentError::UnknownClause)?;
    let siblings = children_at_mut(sections, (!parent.is_empty()).then_some(parent))?;
    if *last >= siblings.len() {
        return Err(DocumentError::UnknownClause);
    }
    Ok(siblings.remove(*last))
}

fn adjust_after_removal(destination: &mut [usize], source: &[usize]) {
    let Some((removed_index, removed_parent)) = source.split_last() else {
        return;
    };
    if destination.len() > removed_parent.len()
        && destination[..removed_parent.len()] == *removed_parent
        && destination[removed_parent.len()] > *removed_index
    {
        destination[removed_parent.len()] -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading(value: &str) -> Heading {
        Heading::new(value).expect("valid heading")
    }

    fn body(value: &str) -> MarkdownBody {
        MarkdownBody::new(value).expect("valid body")
    }

    fn section(value: &str, children: Vec<DocumentSection>) -> DocumentSection {
        DocumentSection::new(heading(value), body("body"), children)
    }

    fn document() -> PlanningDocument {
        PlanningDocument::new(
            heading("Project title"),
            vec![section(
                "First",
                vec![section("Nested", Vec::new()), section("Other", Vec::new())],
            )],
            &CoreLimits::default(),
        )
        .expect("valid document")
    }

    #[test]
    fn headings_and_markdown_are_canonicalized() {
        assert_eq!(heading("  one\n  two ").as_str(), "one two");
        assert_eq!(body("a\r\nb\rc").as_str(), "a\nb\nc");
        assert!(Heading::new(" \t ").is_err());
        assert!(MarkdownBody::new("bad\0text").is_err());
    }

    #[test]
    fn iso_clauses_resolve_deterministically_without_section_ids() {
        let document = document();
        assert_eq!(
            document
                .section(&ClauseNumber::parse("1.2").expect("clause"))
                .expect("section")
                .heading()
                .as_str(),
            "Other"
        );
        assert!(
            document
                .section(&ClauseNumber::parse("2").expect("clause"))
                .is_none()
        );
    }

    #[test]
    fn stale_guarded_edits_reindex_clauses() {
        let draft = DocumentDraft::new(DraftRevision::INITIAL, document());
        let inserted = draft
            .edited(
                DraftRevision::INITIAL,
                SectionEdit::insert(None, 1, section("Inserted", Vec::new())).expect("edit"),
                &CoreLimits::default(),
            )
            .expect("edited");
        assert_eq!(
            inserted
                .document()
                .section(&ClauseNumber::parse("1").expect("clause"))
                .expect("section")
                .heading()
                .as_str(),
            "Inserted"
        );
        assert!(
            inserted
                .edited(
                    DraftRevision::INITIAL,
                    SectionEdit::remove(ClauseNumber::parse("1").expect("clause")),
                    &CoreLimits::default(),
                )
                .is_err()
        );
    }

    #[test]
    fn moves_preserve_subtrees_and_reject_cycles() {
        let draft = DocumentDraft::new(DraftRevision::INITIAL, document());
        let moved = draft
            .edited(
                DraftRevision::INITIAL,
                SectionEdit::move_to(ClauseNumber::parse("1.2").expect("source"), None, 2)
                    .expect("move"),
                &CoreLimits::default(),
            )
            .expect("edited");
        assert_eq!(
            moved
                .document()
                .section(&ClauseNumber::parse("2").expect("clause"))
                .expect("moved section")
                .heading()
                .as_str(),
            "Other"
        );
        assert!(
            draft
                .edited(
                    DraftRevision::INITIAL,
                    SectionEdit::move_to(
                        ClauseNumber::parse("1").expect("source"),
                        Some(ClauseNumber::parse("1.1").expect("parent")),
                        1,
                    )
                    .expect("move"),
                    &CoreLimits::default(),
                )
                .is_err()
        );
    }

    #[test]
    fn limits_are_enforced_at_document_boundary() {
        let limits = CoreLimits::new(1, 1, 1, 1, 64, 1, 1, 1, 1, 1, 1).expect("limits");
        let too_many = PlanningDocument::new(
            heading("title"),
            vec![section("one", Vec::new()), section("two", Vec::new())],
            &limits,
        );
        assert_eq!(
            too_many.expect_err("too many"),
            DocumentError::TooManySections
        );
        let too_deep = PlanningDocument::new(
            heading("title"),
            vec![section("one", vec![section("two", Vec::new())])],
            &limits,
        );
        assert_eq!(
            too_deep.expect_err("too deep"),
            DocumentError::DepthExceeded
        );
    }

    #[test]
    fn strict_wire_forms_reject_unknown_fields_and_unsorted_references() {
        let encoded = serde_json::to_value(document()).expect("serialize");
        let mut invalid = encoded.clone();
        invalid["unknown"] = serde_json::json!(true);
        assert!(serde_json::from_value::<PlanningDocument>(invalid).is_err());
        assert_eq!(
            serde_json::from_value::<PlanningDocument>(encoded).expect("deserialize"),
            document()
        );

        let revision: RevisionLocator = "P01/V01@1".parse().expect("locator");
        let references = vec![
            NamedReference::new(ReferenceName::new("z").expect("name"), revision.clone()),
            NamedReference::new(ReferenceName::new("a").expect("name"), revision),
        ];
        assert_eq!(
            NamedReferenceSet::new(references).expect_err("unsorted"),
            DocumentError::NonCanonicalReferences
        );
    }
}
