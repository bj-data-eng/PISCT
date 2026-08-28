use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Serialize};

use super::{
    domain::{DocumentId, SectionId},
    path::{EntityKind, HierarchyPath, RevisionPath},
    role::{FrozenSpecificationSectionTarget, SequenceEditInput, SpecificationSectionInput},
    sha256,
};

pub(super) const MAX_SEQUENCE_TEXT_BYTES: usize = 2_048;
pub(super) const MAX_SEQUENCE_LIST_ITEMS: usize = 128;
pub(super) const MAX_SEQUENCE_EDIT_OPERATIONS: usize = 128;
pub(super) const MAX_ACTIVE_DECLARATIONS: usize = 256;
pub(super) const MAX_SEQUENCE_EDGES: usize = 1_024;
const MAX_SEQUENCE_PAYLOAD_BYTES: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SequenceModelError {
    EmptyOperations,
    MissingExpectedWorkspaceCursor,
    UnexpectedExpectedWorkspaceCursor,
    TooManyOperations {
        maximum: usize,
        observed: usize,
    },
    InvalidText {
        field: &'static str,
    },
    EmptyText {
        field: &'static str,
    },
    TextTooLong {
        field: &'static str,
        maximum: usize,
        observed: usize,
    },
    EmptyList {
        field: &'static str,
    },
    TooManyListItems {
        field: &'static str,
        maximum: usize,
        observed: usize,
    },
    DuplicateListItem {
        field: &'static str,
        value: String,
    },
    InvalidSpecificationSectionCount {
        observed: usize,
    },
    InvalidSpecificationSectionTarget {
        path: String,
        section_id: String,
    },
    DuplicateSpecificationSectionTarget {
        path: String,
        section_id: String,
    },
    UnresolvedSpecificationSectionTarget {
        path: String,
        section_id: String,
    },
    InvalidSequencePath {
        path: String,
    },
    InvalidFrozenCandidate {
        path: String,
    },
    InvalidCyclePath {
        field: &'static str,
        path: String,
    },
    PathOutsideSequence {
        field: &'static str,
        path: String,
    },
    EmptyCandidate,
    TooManyDeclarations {
        maximum: usize,
        observed: usize,
    },
    DuplicateDeclaration {
        path: String,
    },
    TooManyEdges {
        maximum: usize,
        observed: usize,
    },
    DuplicateEdge {
        cycle_path: String,
        depends_on: String,
    },
    MissingEdge {
        cycle_path: String,
        depends_on: String,
    },
    MissingDeclaration {
        path: String,
    },
    SelfEdge {
        path: String,
    },
    Cycle,
    IllegalEditTarget {
        path: String,
        status: DeclarationStatus,
    },
    IllegalStatusTransition {
        path: String,
        from: DeclarationStatus,
        to: DeclarationStatus,
    },
    RequestTooLarge {
        maximum: usize,
        observed: usize,
    },
    ResponseTooLarge {
        maximum: usize,
        observed: usize,
    },
}

impl fmt::Display for SequenceModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyOperations => formatter.write_str("sequence edit batch must not be empty"),
            Self::MissingExpectedWorkspaceCursor => {
                formatter.write_str("expected_workspace_cursor is required when declaring a cycle")
            }
            Self::UnexpectedExpectedWorkspaceCursor => formatter
                .write_str("expected_workspace_cursor is forbidden without a cycle declaration"),
            Self::TooManyOperations { maximum, observed } => write!(
                formatter,
                "sequence edit batch has {observed} operations; maximum is {maximum}"
            ),
            Self::InvalidText { field } => {
                write!(formatter, "{field} contains invalid control text")
            }
            Self::EmptyText { field } => write!(formatter, "{field} must not be empty"),
            Self::TextTooLong {
                field,
                maximum,
                observed,
            } => write!(
                formatter,
                "{field} is {observed} UTF-8 bytes; maximum is {maximum}"
            ),
            Self::EmptyList { field } => write!(formatter, "{field} must not be empty"),
            Self::TooManyListItems {
                field,
                maximum,
                observed,
            } => write!(
                formatter,
                "{field} has {observed} entries; maximum is {maximum}"
            ),
            Self::DuplicateListItem { field, value } => {
                write!(
                    formatter,
                    "{field} contains duplicate normalized entry '{value}'"
                )
            }
            Self::InvalidSpecificationSectionCount { observed } => write!(
                formatter,
                "specification_sections has {observed} entries; expected 1..={MAX_SEQUENCE_LIST_ITEMS}"
            ),
            Self::InvalidSpecificationSectionTarget { path, section_id } => write!(
                formatter,
                "specification section target '{{path:{path},section_id:{section_id}}}' is invalid"
            ),
            Self::DuplicateSpecificationSectionTarget { path, section_id } => write!(
                formatter,
                "specification section target '{path}#{section_id}' occurs more than once"
            ),
            Self::UnresolvedSpecificationSectionTarget { path, section_id } => write!(
                formatter,
                "specification section target '{path}#{section_id}' is unresolved or stale"
            ),
            Self::InvalidSequencePath { path } => {
                write!(formatter, "'{path}' is not a canonical sequence path")
            }
            Self::InvalidFrozenCandidate { path } => {
                write!(
                    formatter,
                    "frozen sequence candidate '{path}' is inconsistent"
                )
            }
            Self::InvalidCyclePath { field, path } => {
                write!(formatter, "{field} '{path}' is not a canonical cycle path")
            }
            Self::PathOutsideSequence { field, path } => {
                write!(
                    formatter,
                    "{field} '{path}' does not belong to the sequence"
                )
            }
            Self::EmptyCandidate => {
                formatter.write_str("sequence candidate must contain a declaration")
            }
            Self::TooManyDeclarations { maximum, observed } => write!(
                formatter,
                "sequence candidate has {observed} declarations; maximum is {maximum}"
            ),
            Self::DuplicateDeclaration { path } => {
                write!(formatter, "declaration '{path}' occurs more than once")
            }
            Self::TooManyEdges { maximum, observed } => write!(
                formatter,
                "sequence candidate has {observed} edges; maximum is {maximum}"
            ),
            Self::DuplicateEdge {
                cycle_path,
                depends_on,
            } => write!(
                formatter,
                "predecessor edge '{cycle_path}' -> '{depends_on}' occurs more than once"
            ),
            Self::MissingEdge {
                cycle_path,
                depends_on,
            } => write!(
                formatter,
                "predecessor edge '{cycle_path}' -> '{depends_on}' does not exist"
            ),
            Self::MissingDeclaration { path } => {
                write!(
                    formatter,
                    "predecessor edge references missing declaration '{path}'"
                )
            }
            Self::SelfEdge { path } => {
                write!(formatter, "declaration '{path}' cannot depend on itself")
            }
            Self::Cycle => formatter.write_str("sequence predecessor graph contains a cycle"),
            Self::IllegalEditTarget { path, status } => {
                write!(
                    formatter,
                    "declaration '{path}' in status {status} cannot be edited"
                )
            }
            Self::IllegalStatusTransition { path, from, to } => write!(
                formatter,
                "declaration '{path}' cannot transition from {from} to {to}"
            ),
            Self::RequestTooLarge { maximum, observed } => write!(
                formatter,
                "normalized sequence request is {observed} bytes; maximum is {maximum}"
            ),
            Self::ResponseTooLarge { maximum, observed } => write!(
                formatter,
                "sequence result candidate is {observed} bytes; maximum is {maximum}"
            ),
        }
    }
}

impl std::error::Error for SequenceModelError {}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub(super) struct SequenceText(String);

impl SequenceText {
    pub(super) fn normalize(
        field: &'static str,
        authored: impl Into<String>,
    ) -> Result<Self, SequenceModelError> {
        let normalized = authored
            .into()
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim()
            .to_owned();
        if normalized.is_empty() {
            return Err(SequenceModelError::EmptyText { field });
        }
        if normalized
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
        {
            return Err(SequenceModelError::InvalidText { field });
        }
        if normalized.len() > MAX_SEQUENCE_TEXT_BYTES {
            return Err(SequenceModelError::TextTooLong {
                field,
                maximum: MAX_SEQUENCE_TEXT_BYTES,
                observed: normalized.len(),
            });
        }
        Ok(Self(normalized))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
struct SequenceTextList(Vec<SequenceText>);

impl SequenceTextList {
    fn normalize(field: &'static str, authored: Vec<String>) -> Result<Self, SequenceModelError> {
        if authored.is_empty() {
            return Err(SequenceModelError::EmptyList { field });
        }
        if authored.len() > MAX_SEQUENCE_LIST_ITEMS {
            return Err(SequenceModelError::TooManyListItems {
                field,
                maximum: MAX_SEQUENCE_LIST_ITEMS,
                observed: authored.len(),
            });
        }
        let mut seen = BTreeSet::new();
        let mut normalized = Vec::with_capacity(authored.len());
        for value in authored {
            let value = SequenceText::normalize(field, value)?;
            if !seen.insert(value.clone()) {
                return Err(SequenceModelError::DuplicateListItem {
                    field,
                    value: value.0,
                });
            }
            normalized.push(value);
        }
        Ok(Self(normalized))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AuthoredCycleDeclaration {
    pub(super) path: String,
    pub(super) title: String,
    pub(super) outcome: String,
    pub(super) repository: String,
    pub(super) specification_sections: Vec<StoredSpecificationSectionBinding>,
    pub(super) entry_conditions: Vec<String>,
    pub(super) exit_evidence: Vec<String>,
    pub(super) handoff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub(super) struct SequenceCyclePath(HierarchyPath);

impl SequenceCyclePath {
    fn parse(
        sequence: &HierarchyPath,
        field: &'static str,
        authored: &str,
    ) -> Result<Self, SequenceModelError> {
        if sequence.kind() != EntityKind::Sequence {
            return Err(SequenceModelError::InvalidSequencePath {
                path: sequence.to_string(),
            });
        }
        let path =
            HierarchyPath::parse(authored).map_err(|_| SequenceModelError::InvalidCyclePath {
                field,
                path: authored.to_owned(),
            })?;
        if path.kind() != EntityKind::Cycle {
            return Err(SequenceModelError::InvalidCyclePath {
                field,
                path: authored.to_owned(),
            });
        }
        if path.parent().as_ref() != Some(sequence) {
            return Err(SequenceModelError::PathOutsideSequence {
                field,
                path: authored.to_owned(),
            });
        }
        Ok(Self(path))
    }

    fn as_path(&self) -> &HierarchyPath {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct NormalizedCycleDeclaration {
    path: SequenceCyclePath,
    title: SequenceText,
    outcome: SequenceText,
    repository: SequenceText,
    specification_sections: Vec<StoredSpecificationSectionBinding>,
    entry_conditions: SequenceTextList,
    exit_evidence: SequenceTextList,
    handoff: SequenceText,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct NormalizedDeclarationFields {
    title: SequenceText,
    outcome: SequenceText,
    repository: SequenceText,
    specification_sections: Vec<StoredSpecificationSectionBinding>,
    entry_conditions: SequenceTextList,
    exit_evidence: SequenceTextList,
    handoff: SequenceText,
}

impl NormalizedDeclarationFields {
    fn normalize(
        title: String,
        outcome: String,
        repository: String,
        specification_sections: Vec<StoredSpecificationSectionBinding>,
        entry_conditions: Vec<String>,
        exit_evidence: Vec<String>,
        handoff: String,
    ) -> Result<Self, SequenceModelError> {
        Ok(Self {
            title: SequenceText::normalize("title", title)?,
            outcome: SequenceText::normalize("outcome", outcome)?,
            repository: SequenceText::normalize("repository", repository)?,
            specification_sections: validate_specification_bindings(specification_sections, true)?,
            entry_conditions: SequenceTextList::normalize("entry_conditions", entry_conditions)?,
            exit_evidence: SequenceTextList::normalize("exit_evidence", exit_evidence)?,
            handoff: SequenceText::normalize("handoff", handoff)?,
        })
    }

    fn normalize_input(
        title: String,
        outcome: String,
        repository: String,
        specification_sections: Vec<SpecificationSectionInput>,
        entry_conditions: Vec<String>,
        exit_evidence: Vec<String>,
        handoff: String,
    ) -> Result<Self, SequenceModelError> {
        Ok(Self {
            title: SequenceText::normalize("title", title)?,
            outcome: SequenceText::normalize("outcome", outcome)?,
            repository: SequenceText::normalize("repository", repository)?,
            specification_sections: normalize_specification_sections(specification_sections)?,
            entry_conditions: SequenceTextList::normalize("entry_conditions", entry_conditions)?,
            exit_evidence: SequenceTextList::normalize("exit_evidence", exit_evidence)?,
            handoff: SequenceText::normalize("handoff", handoff)?,
        })
    }
}

impl NormalizedCycleDeclaration {
    pub(super) fn normalize(
        sequence: &HierarchyPath,
        authored: AuthoredCycleDeclaration,
    ) -> Result<Self, SequenceModelError> {
        let fields = NormalizedDeclarationFields::normalize(
            authored.title,
            authored.outcome,
            authored.repository,
            authored.specification_sections,
            authored.entry_conditions,
            authored.exit_evidence,
            authored.handoff,
        )?;
        Ok(Self {
            path: SequenceCyclePath::parse(sequence, "path", &authored.path)?,
            title: fields.title,
            outcome: fields.outcome,
            repository: fields.repository,
            specification_sections: fields.specification_sections,
            entry_conditions: fields.entry_conditions,
            exit_evidence: fields.exit_evidence,
            handoff: fields.handoff,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct SequenceEdge {
    cycle_path: SequenceCyclePath,
    depends_on: SequenceCyclePath,
}

impl SequenceEdge {
    pub(super) fn parse(
        sequence: &HierarchyPath,
        cycle_path: &str,
        depends_on: &str,
    ) -> Result<Self, SequenceModelError> {
        let cycle_path = SequenceCyclePath::parse(sequence, "cycle_path", cycle_path)?;
        let depends_on = SequenceCyclePath::parse(sequence, "depends_on", depends_on)?;
        if cycle_path == depends_on {
            return Err(SequenceModelError::SelfEdge {
                path: cycle_path.0.to_string(),
            });
        }
        Ok(Self {
            cycle_path,
            depends_on,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AuthoredSequenceEdits(Vec<SequenceEditInput>);

impl AuthoredSequenceEdits {
    pub(super) fn new(operations: Vec<SequenceEditInput>) -> Result<Self, SequenceModelError> {
        if operations.is_empty() {
            return Err(SequenceModelError::EmptyOperations);
        }
        if operations.len() > MAX_SEQUENCE_EDIT_OPERATIONS {
            return Err(SequenceModelError::TooManyOperations {
                maximum: MAX_SEQUENCE_EDIT_OPERATIONS,
                observed: operations.len(),
            });
        }
        Ok(Self(operations))
    }

    pub(super) fn normalize(
        self,
        sequence: &HierarchyPath,
    ) -> Result<NormalizedSequenceEdits, SequenceModelError> {
        let operations = self
            .0
            .into_iter()
            .map(|operation| NormalizedSequenceEdit::normalize(sequence, operation))
            .collect::<Result<Vec<_>, _>>()?;
        let observed = serde_json::to_vec(&operations)
            .expect("normalized sequence operations serialize infallibly")
            .len();
        if observed > MAX_SEQUENCE_PAYLOAD_BYTES {
            return Err(SequenceModelError::RequestTooLarge {
                maximum: MAX_SEQUENCE_PAYLOAD_BYTES,
                observed,
            });
        }
        Ok(NormalizedSequenceEdits(operations))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub(super) enum NormalizedSequenceEdit {
    DeclareCycle {
        #[serde(flatten)]
        declaration: NormalizedDeclarationFields,
    },
    ReviseCycle {
        path: SequenceCyclePath,
        #[serde(flatten)]
        declaration: NormalizedDeclarationFields,
    },
    RemoveCycle {
        path: SequenceCyclePath,
    },
    AddPredecessor {
        #[serde(flatten)]
        edge: SequenceEdge,
    },
    RemovePredecessor {
        #[serde(flatten)]
        edge: SequenceEdge,
    },
}

impl NormalizedSequenceEdit {
    fn normalize(
        sequence: &HierarchyPath,
        operation: SequenceEditInput,
    ) -> Result<Self, SequenceModelError> {
        match operation {
            SequenceEditInput::DeclareCycle {
                title,
                outcome,
                repository,
                specification_sections,
                entry_conditions,
                exit_evidence,
                handoff,
            } => Ok(Self::DeclareCycle {
                declaration: NormalizedDeclarationFields::normalize_input(
                    title.into_string(),
                    outcome.into_string(),
                    repository.into_string(),
                    specification_sections,
                    entry_conditions
                        .into_iter()
                        .map(super::role::SequenceTextInput::into_string)
                        .collect(),
                    exit_evidence
                        .into_iter()
                        .map(super::role::SequenceTextInput::into_string)
                        .collect(),
                    handoff.into_string(),
                )?,
            }),
            SequenceEditInput::ReviseCycle {
                path,
                title,
                outcome,
                repository,
                specification_sections,
                entry_conditions,
                exit_evidence,
                handoff,
            } => Ok(Self::ReviseCycle {
                path: SequenceCyclePath::parse(sequence, "path", &path)?,
                declaration: NormalizedDeclarationFields::normalize_input(
                    title.into_string(),
                    outcome.into_string(),
                    repository.into_string(),
                    specification_sections,
                    entry_conditions
                        .into_iter()
                        .map(super::role::SequenceTextInput::into_string)
                        .collect(),
                    exit_evidence
                        .into_iter()
                        .map(super::role::SequenceTextInput::into_string)
                        .collect(),
                    handoff.into_string(),
                )?,
            }),
            SequenceEditInput::RemoveCycle { path } => Ok(Self::RemoveCycle {
                path: SequenceCyclePath::parse(sequence, "path", &path)?,
            }),
            SequenceEditInput::AddPredecessor {
                cycle_path,
                depends_on,
            } => Ok(Self::AddPredecessor {
                edge: SequenceEdge::parse(sequence, &cycle_path, &depends_on)?,
            }),
            SequenceEditInput::RemovePredecessor {
                cycle_path,
                depends_on,
            } => Ok(Self::RemovePredecessor {
                edge: SequenceEdge::parse(sequence, &cycle_path, &depends_on)?,
            }),
        }
    }

    fn edit_target(&self) -> Option<&SequenceCyclePath> {
        match self {
            Self::DeclareCycle { .. } => None,
            Self::ReviseCycle { path, .. } | Self::RemoveCycle { path } => Some(path),
            Self::AddPredecessor { edge } | Self::RemovePredecessor { edge } => {
                Some(&edge.cycle_path)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct NormalizedSequenceEdits(Vec<NormalizedSequenceEdit>);

impl NormalizedSequenceEdits {
    pub(super) fn declaration_count(&self) -> usize {
        self.0
            .iter()
            .filter(|operation| matches!(operation, NormalizedSequenceEdit::DeclareCycle { .. }))
            .count()
    }

    pub(super) fn operations(&self) -> &[NormalizedSequenceEdit] {
        &self.0
    }

    pub(super) fn edit_targets(&self) -> Vec<String> {
        self.0
            .iter()
            .filter_map(NormalizedSequenceEdit::edit_target)
            .map(|path| path.0.to_string())
            .collect()
    }

    pub(super) fn specification_targets(&self) -> Vec<(String, String)> {
        let mut targets = BTreeSet::new();
        for operation in &self.0 {
            let fields = match operation {
                NormalizedSequenceEdit::DeclareCycle { declaration }
                | NormalizedSequenceEdit::ReviseCycle { declaration, .. } => declaration,
                _ => continue,
            };
            for binding in &fields.specification_sections {
                targets.insert((binding.path.clone(), binding.section_id.clone()));
            }
        }
        targets.into_iter().collect()
    }

    pub(super) fn resolve_specification_target(
        &mut self,
        resolved: StoredSpecificationSectionBinding,
    ) {
        for operation in &mut self.0 {
            let fields = match operation {
                NormalizedSequenceEdit::DeclareCycle { declaration }
                | NormalizedSequenceEdit::ReviseCycle { declaration, .. } => declaration,
                _ => continue,
            };
            for binding in &mut fields.specification_sections {
                if binding.path == resolved.path && binding.section_id == resolved.section_id {
                    *binding = resolved.clone();
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredSequenceDeclaration {
    pub(super) path: String,
    pub(super) title: String,
    pub(super) outcome: String,
    pub(super) repository: String,
    pub(super) specification_sections: Vec<FrozenSpecificationSectionTarget>,
    pub(super) entry_conditions: Vec<String>,
    pub(super) exit_evidence: Vec<String>,
    pub(super) handoff: String,
}

impl PartialEq for StoredSequenceDeclaration {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && self.title == other.title
            && self.outcome == other.outcome
            && self.repository == other.repository
            && self.specification_sections == other.specification_sections
            && self.entry_conditions == other.entry_conditions
            && self.exit_evidence == other.exit_evidence
            && self.handoff == other.handoff
    }
}

impl Eq for StoredSequenceDeclaration {}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredSpecificationSectionBinding {
    pub(super) path: String,
    pub(super) document_id: String,
    pub(super) section_id: String,
    pub(super) generation: u64,
    pub(super) basis_digest: String,
    pub(super) section_digest: String,
    pub(super) source_revision_path: String,
}

impl StoredSpecificationSectionBinding {
    fn unresolved(input: SpecificationSectionInput) -> Result<Self, SequenceModelError> {
        let path = HierarchyPath::parse(&input.path).map_err(|_| {
            SequenceModelError::InvalidSpecificationSectionTarget {
                path: input.path.clone(),
                section_id: input.section_id.clone(),
            }
        })?;
        let section_id = SectionId::parse(input.section_id.clone()).map_err(|_| {
            SequenceModelError::InvalidSpecificationSectionTarget {
                path: input.path,
                section_id: input.section_id.clone(),
            }
        })?;
        if !matches!(path.kind(), EntityKind::Project | EntityKind::Initiative) {
            return Err(SequenceModelError::InvalidSpecificationSectionTarget {
                path: path.to_string(),
                section_id: section_id.to_string(),
            });
        }
        Ok(Self {
            path: path.to_string(),
            document_id: String::new(),
            section_id: section_id.to_string(),
            generation: 0,
            basis_digest: String::new(),
            section_digest: String::new(),
            source_revision_path: String::new(),
        })
    }

    pub(super) fn is_resolved(&self) -> bool {
        !self.document_id.is_empty()
            && !self.basis_digest.is_empty()
            && !self.section_digest.is_empty()
            && !self.source_revision_path.is_empty()
    }

    pub(super) fn frozen_target(&self) -> FrozenSpecificationSectionTarget {
        let mut target = FrozenSpecificationSectionTarget::frozen(
            self.source_revision_path.clone(),
            self.section_id.clone(),
        );
        target.path = Some(self.path.clone());
        target.document_id = Some(self.document_id.clone());
        target.generation = Some(self.generation);
        target.basis_digest = Some(self.basis_digest.clone());
        target.section_digest = Some(self.section_digest.clone());
        target
    }

    pub(super) fn from_stored_target(
        target: FrozenSpecificationSectionTarget,
    ) -> Result<Self, SequenceModelError> {
        let FrozenSpecificationSectionTarget {
            revision_path,
            section_id,
            path,
            document_id,
            generation,
            basis_digest,
            section_digest,
        } = target;
        let invalid_path = path.clone().unwrap_or_default();
        let invalid_section_id = section_id.clone();
        let invalid = || SequenceModelError::InvalidSpecificationSectionTarget {
            path: invalid_path.clone(),
            section_id: invalid_section_id.clone(),
        };
        Ok(Self {
            path: path.ok_or_else(&invalid)?,
            document_id: document_id.ok_or_else(&invalid)?,
            section_id,
            generation: generation.ok_or_else(&invalid)?,
            basis_digest: basis_digest.ok_or_else(&invalid)?,
            section_digest: section_digest.ok_or_else(&invalid)?,
            source_revision_path: revision_path,
        })
    }
}

fn normalize_specification_sections(
    inputs: Vec<SpecificationSectionInput>,
) -> Result<Vec<StoredSpecificationSectionBinding>, SequenceModelError> {
    if inputs.is_empty() || inputs.len() > MAX_SEQUENCE_LIST_ITEMS {
        return Err(SequenceModelError::InvalidSpecificationSectionCount {
            observed: inputs.len(),
        });
    }
    let bindings = inputs
        .into_iter()
        .map(StoredSpecificationSectionBinding::unresolved)
        .collect::<Result<Vec<_>, _>>()?;
    validate_specification_bindings(bindings, false)
}

fn validate_specification_bindings(
    bindings: Vec<StoredSpecificationSectionBinding>,
    require_resolved: bool,
) -> Result<Vec<StoredSpecificationSectionBinding>, SequenceModelError> {
    if bindings.is_empty() || bindings.len() > MAX_SEQUENCE_LIST_ITEMS {
        return Err(SequenceModelError::InvalidSpecificationSectionCount {
            observed: bindings.len(),
        });
    }
    let mut seen = BTreeSet::new();
    for binding in &bindings {
        let path = HierarchyPath::parse(&binding.path).map_err(|_| {
            SequenceModelError::InvalidSpecificationSectionTarget {
                path: binding.path.clone(),
                section_id: binding.section_id.clone(),
            }
        })?;
        if !matches!(path.kind(), EntityKind::Project | EntityKind::Initiative)
            || SectionId::parse(binding.section_id.clone()).is_err()
            || (require_resolved
                && (!binding.is_resolved()
                    || DocumentId::parse(binding.document_id.clone()).is_err()
                    || RevisionPath::parse(&binding.source_revision_path).is_err()
                    || !valid_digest(&binding.basis_digest)
                    || !valid_digest(&binding.section_digest)))
        {
            return Err(SequenceModelError::InvalidSpecificationSectionTarget {
                path: binding.path.clone(),
                section_id: binding.section_id.clone(),
            });
        }
        if !seen.insert((binding.path.clone(), binding.section_id.clone())) {
            return Err(SequenceModelError::DuplicateSpecificationSectionTarget {
                path: binding.path.clone(),
                section_id: binding.section_id.clone(),
            });
        }
    }
    Ok(bindings)
}

fn valid_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredSequenceEdge {
    pub(super) cycle_path: String,
    pub(super) depends_on: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FrozenSequenceCandidate {
    pub(super) sequence_path: HierarchyPath,
    pub(super) generation: u64,
    pub(super) revision_path: RevisionPath,
    pub(super) sequence_digest: String,
    pub(super) declarations: Vec<StoredSequenceDeclaration>,
    pub(super) edges: Vec<StoredSequenceEdge>,
    pub(super) markdown: String,
}

impl FrozenSequenceCandidate {
    pub(super) fn new(
        sequence_path: HierarchyPath,
        generation: u64,
        revision_path: RevisionPath,
        declarations: Vec<StoredSequenceDeclaration>,
        edges: Vec<StoredSequenceEdge>,
        markdown: String,
    ) -> Result<Self, SequenceModelError> {
        let digest = validate_stored_graph(&sequence_path, declarations.clone(), edges.clone())?;
        Self::new_bound(
            sequence_path,
            generation,
            revision_path,
            declarations,
            edges,
            digest.as_str().to_owned(),
            markdown,
        )
    }

    pub(super) fn new_bound(
        sequence_path: HierarchyPath,
        generation: u64,
        revision_path: RevisionPath,
        mut declarations: Vec<StoredSequenceDeclaration>,
        edges: Vec<StoredSequenceEdge>,
        sequence_digest: String,
        markdown: String,
    ) -> Result<Self, SequenceModelError> {
        validate_stored_graph(&sequence_path, declarations.clone(), edges.clone())?;
        if !valid_digest(&sequence_digest) {
            return Err(SequenceModelError::InvalidFrozenCandidate {
                path: sequence_path.to_string(),
            });
        }
        for declaration in &mut declarations {
            if declaration.specification_sections.is_empty()
                || declaration
                    .specification_sections
                    .iter()
                    .any(|target| !target.has_binding())
            {
                return Err(SequenceModelError::InvalidFrozenCandidate {
                    path: sequence_path.to_string(),
                });
            }
            for target in &mut declaration.specification_sections {
                target.clear_binding();
            }
        }
        Ok(Self {
            sequence_path,
            generation,
            revision_path,
            sequence_digest,
            declarations,
            edges,
            markdown,
        })
    }

    pub(super) fn validate(&self, expected_markdown: &str) -> Result<(), SequenceModelError> {
        if !valid_digest(&self.sequence_digest)
            || self.markdown != expected_markdown
            || self.declarations.iter().any(|declaration| {
                declaration.specification_sections.is_empty()
                    || declaration.specification_sections.iter().any(|target| {
                        RevisionPath::parse(&target.revision_path).is_err()
                            || SectionId::parse(target.section_id.clone()).is_err()
                            || target.has_any_binding()
                    })
            })
        {
            return Err(SequenceModelError::InvalidFrozenCandidate {
                path: self.sequence_path.to_string(),
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SequenceEditApplication {
    pub(super) declarations: Vec<StoredSequenceDeclaration>,
    pub(super) edges: Vec<StoredSequenceEdge>,
    pub(super) tombstoned_paths: Vec<HierarchyPath>,
    pub(super) digest: SequenceDigest,
}

pub(super) fn apply_authoring_edits(
    sequence: &HierarchyPath,
    current_declarations: Vec<StoredSequenceDeclaration>,
    current_edges: Vec<StoredSequenceEdge>,
    edits: &NormalizedSequenceEdits,
    allocated_paths: &[HierarchyPath],
) -> Result<SequenceEditApplication, SequenceModelError> {
    if allocated_paths.len() != edits.declaration_count() {
        return Err(SequenceModelError::InvalidSequencePath {
            path: sequence.to_string(),
        });
    }
    let mut declarations = current_declarations
        .into_iter()
        .map(|stored| {
            let declaration = NormalizedCycleDeclaration::normalize(
                sequence,
                AuthoredCycleDeclaration {
                    path: stored.path,
                    title: stored.title,
                    outcome: stored.outcome,
                    repository: stored.repository,
                    specification_sections: stored
                        .specification_sections
                        .into_iter()
                        .map(StoredSpecificationSectionBinding::from_stored_target)
                        .collect::<Result<Vec<_>, _>>()?,
                    entry_conditions: stored.entry_conditions,
                    exit_evidence: stored.exit_evidence,
                    handoff: stored.handoff,
                },
            )?;
            Ok((declaration.path.clone(), declaration))
        })
        .collect::<Result<BTreeMap<_, _>, SequenceModelError>>()?;
    let mut edges = current_edges
        .into_iter()
        .map(|edge| SequenceEdge::parse(sequence, &edge.cycle_path, &edge.depends_on))
        .collect::<Result<BTreeSet<_>, _>>()?;
    if !declarations.is_empty() {
        CandidateSequenceGraph::new(
            sequence.clone(),
            declarations.values().cloned().collect(),
            edges.iter().cloned().collect(),
        )?;
    } else if !edges.is_empty() {
        return Err(SequenceModelError::MissingDeclaration {
            path: sequence.to_string(),
        });
    }

    let mut allocations = allocated_paths.iter();
    let mut tombstoned_paths = Vec::new();
    for edit in edits.operations() {
        match edit {
            NormalizedSequenceEdit::DeclareCycle { declaration } => {
                let path = allocations
                    .next()
                    .expect("allocated path count matches declaration count");
                let normalized_path =
                    SequenceCyclePath::parse(sequence, "path", &path.to_string())?;
                let cycle = NormalizedCycleDeclaration {
                    path: normalized_path.clone(),
                    title: declaration.title.clone(),
                    outcome: declaration.outcome.clone(),
                    repository: declaration.repository.clone(),
                    specification_sections: declaration.specification_sections.clone(),
                    entry_conditions: declaration.entry_conditions.clone(),
                    exit_evidence: declaration.exit_evidence.clone(),
                    handoff: declaration.handoff.clone(),
                };
                if declarations.insert(normalized_path, cycle).is_some() {
                    return Err(SequenceModelError::DuplicateDeclaration {
                        path: path.to_string(),
                    });
                }
            }
            NormalizedSequenceEdit::ReviseCycle { path, declaration } => {
                let Some(current) = declarations.get_mut(path) else {
                    return Err(SequenceModelError::MissingDeclaration {
                        path: path.0.to_string(),
                    });
                };
                *current = NormalizedCycleDeclaration {
                    path: path.clone(),
                    title: declaration.title.clone(),
                    outcome: declaration.outcome.clone(),
                    repository: declaration.repository.clone(),
                    specification_sections: declaration.specification_sections.clone(),
                    entry_conditions: declaration.entry_conditions.clone(),
                    exit_evidence: declaration.exit_evidence.clone(),
                    handoff: declaration.handoff.clone(),
                };
            }
            NormalizedSequenceEdit::RemoveCycle { path } => {
                if declarations.remove(path).is_none() {
                    return Err(SequenceModelError::MissingDeclaration {
                        path: path.0.to_string(),
                    });
                }
                edges.retain(|edge| edge.cycle_path != *path && edge.depends_on != *path);
                tombstoned_paths.push(path.0.clone());
            }
            NormalizedSequenceEdit::AddPredecessor { edge } => {
                for path in [&edge.cycle_path, &edge.depends_on] {
                    if !declarations.contains_key(path) {
                        return Err(SequenceModelError::MissingDeclaration {
                            path: path.0.to_string(),
                        });
                    }
                }
                if !edges.insert(edge.clone()) {
                    return Err(SequenceModelError::DuplicateEdge {
                        cycle_path: edge.cycle_path.0.to_string(),
                        depends_on: edge.depends_on.0.to_string(),
                    });
                }
            }
            NormalizedSequenceEdit::RemovePredecessor { edge } => {
                if !declarations.contains_key(&edge.cycle_path) {
                    return Err(SequenceModelError::MissingDeclaration {
                        path: edge.cycle_path.0.to_string(),
                    });
                }
                if !edges.remove(edge) {
                    return Err(SequenceModelError::MissingEdge {
                        cycle_path: edge.cycle_path.0.to_string(),
                        depends_on: edge.depends_on.0.to_string(),
                    });
                }
            }
        }
    }

    let candidate = CandidateSequenceGraph::new(
        sequence.clone(),
        declarations.into_values().collect(),
        edges.into_iter().collect(),
    )?;
    let declarations = candidate
        .declarations
        .values()
        .map(StoredSequenceDeclaration::from)
        .collect();
    let edges = candidate
        .edges
        .iter()
        .map(StoredSequenceEdge::from)
        .collect();
    Ok(SequenceEditApplication {
        declarations,
        edges,
        tombstoned_paths,
        digest: candidate.digest,
    })
}

pub(super) fn validate_stored_graph(
    sequence: &HierarchyPath,
    declarations: Vec<StoredSequenceDeclaration>,
    edges: Vec<StoredSequenceEdge>,
) -> Result<SequenceDigest, SequenceModelError> {
    let declarations = declarations
        .into_iter()
        .map(|stored| {
            NormalizedCycleDeclaration::normalize(
                sequence,
                AuthoredCycleDeclaration {
                    path: stored.path,
                    title: stored.title,
                    outcome: stored.outcome,
                    repository: stored.repository,
                    specification_sections: stored
                        .specification_sections
                        .into_iter()
                        .map(StoredSpecificationSectionBinding::from_stored_target)
                        .collect::<Result<Vec<_>, _>>()?,
                    entry_conditions: stored.entry_conditions,
                    exit_evidence: stored.exit_evidence,
                    handoff: stored.handoff,
                },
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let edges = edges
        .into_iter()
        .map(|edge| SequenceEdge::parse(sequence, &edge.cycle_path, &edge.depends_on))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CandidateSequenceGraph::new(sequence.clone(), declarations, edges)?.digest)
}

impl From<&NormalizedCycleDeclaration> for StoredSequenceDeclaration {
    fn from(value: &NormalizedCycleDeclaration) -> Self {
        Self {
            path: value.path.0.to_string(),
            title: value.title.0.clone(),
            outcome: value.outcome.0.clone(),
            repository: value.repository.0.clone(),
            specification_sections: value
                .specification_sections
                .iter()
                .map(StoredSpecificationSectionBinding::frozen_target)
                .collect(),
            entry_conditions: value
                .entry_conditions
                .0
                .iter()
                .map(|value| value.0.clone())
                .collect(),
            exit_evidence: value
                .exit_evidence
                .0
                .iter()
                .map(|value| value.0.clone())
                .collect(),
            handoff: value.handoff.0.clone(),
        }
    }
}

impl From<&SequenceEdge> for StoredSequenceEdge {
    fn from(value: &SequenceEdge) -> Self {
        Self {
            cycle_path: value.cycle_path.0.to_string(),
            depends_on: value.depends_on.0.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub(super) struct SequenceDigest(String);

impl SequenceDigest {
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CandidateSequenceGraph {
    sequence: HierarchyPath,
    declarations: BTreeMap<SequenceCyclePath, NormalizedCycleDeclaration>,
    edges: BTreeSet<SequenceEdge>,
    digest: SequenceDigest,
}

impl CandidateSequenceGraph {
    pub(super) fn new(
        sequence: HierarchyPath,
        declarations: Vec<NormalizedCycleDeclaration>,
        edges: Vec<SequenceEdge>,
    ) -> Result<Self, SequenceModelError> {
        if sequence.kind() != EntityKind::Sequence {
            return Err(SequenceModelError::InvalidSequencePath {
                path: sequence.to_string(),
            });
        }
        if declarations.is_empty() {
            return Err(SequenceModelError::EmptyCandidate);
        }
        if declarations.len() > MAX_ACTIVE_DECLARATIONS {
            return Err(SequenceModelError::TooManyDeclarations {
                maximum: MAX_ACTIVE_DECLARATIONS,
                observed: declarations.len(),
            });
        }
        let mut by_path = BTreeMap::new();
        for declaration in declarations {
            if declaration.path.0.parent().as_ref() != Some(&sequence) {
                return Err(SequenceModelError::PathOutsideSequence {
                    field: "path",
                    path: declaration.path.0.to_string(),
                });
            }
            let path = declaration.path.clone();
            if by_path.insert(path.clone(), declaration).is_some() {
                return Err(SequenceModelError::DuplicateDeclaration {
                    path: path.0.to_string(),
                });
            }
        }
        if edges.len() > MAX_SEQUENCE_EDGES {
            return Err(SequenceModelError::TooManyEdges {
                maximum: MAX_SEQUENCE_EDGES,
                observed: edges.len(),
            });
        }
        let mut edge_set = BTreeSet::new();
        for edge in edges {
            if !by_path.contains_key(&edge.cycle_path) {
                return Err(SequenceModelError::MissingDeclaration {
                    path: edge.cycle_path.0.to_string(),
                });
            }
            if !by_path.contains_key(&edge.depends_on) {
                return Err(SequenceModelError::MissingDeclaration {
                    path: edge.depends_on.0.to_string(),
                });
            }
            if !edge_set.insert(edge.clone()) {
                return Err(SequenceModelError::DuplicateEdge {
                    cycle_path: edge.cycle_path.0.to_string(),
                    depends_on: edge.depends_on.0.to_string(),
                });
            }
        }
        ensure_acyclic(by_path.keys(), &edge_set)?;
        let bytes = canonical_graph_bytes(&sequence, &by_path, &edge_set);
        if bytes.len() > MAX_SEQUENCE_PAYLOAD_BYTES {
            return Err(SequenceModelError::ResponseTooLarge {
                maximum: MAX_SEQUENCE_PAYLOAD_BYTES,
                observed: bytes.len(),
            });
        }
        let digest = SequenceDigest(sha256::digest_hex(&bytes));
        Ok(Self {
            sequence,
            declarations: by_path,
            edges: edge_set,
            digest,
        })
    }

    pub(super) const fn digest(&self) -> &SequenceDigest {
        &self.digest
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &HierarchyPath> {
        self.declarations.keys().map(SequenceCyclePath::as_path)
    }

    pub(super) fn accept(self) -> AcceptedSequenceGraph {
        AcceptedSequenceGraph { candidate: self }
    }
}

fn ensure_acyclic<'a>(
    declarations: impl Iterator<Item = &'a SequenceCyclePath>,
    edges: &BTreeSet<SequenceEdge>,
) -> Result<(), SequenceModelError> {
    let mut incoming = declarations
        .map(|path| (path.clone(), 0_usize))
        .collect::<BTreeMap<_, _>>();
    let mut outgoing = BTreeMap::<SequenceCyclePath, Vec<SequenceCyclePath>>::new();
    for edge in edges {
        *incoming
            .get_mut(&edge.cycle_path)
            .expect("edge paths were checked against declarations") += 1;
        outgoing
            .entry(edge.depends_on.clone())
            .or_default()
            .push(edge.cycle_path.clone());
    }
    let mut ready = incoming
        .iter()
        .filter_map(|(path, count)| (*count == 0).then_some(path.clone()))
        .collect::<BTreeSet<_>>();
    let mut visited = 0;
    while let Some(path) = ready.pop_first() {
        visited += 1;
        if let Some(dependents) = outgoing.get(&path) {
            for dependent in dependents {
                let count = incoming
                    .get_mut(dependent)
                    .expect("dependent path was checked against declarations");
                *count -= 1;
                if *count == 0 {
                    ready.insert(dependent.clone());
                }
            }
        }
    }
    if visited == incoming.len() {
        Ok(())
    } else {
        Err(SequenceModelError::Cycle)
    }
}

fn canonical_graph_bytes(
    sequence: &HierarchyPath,
    declarations: &BTreeMap<SequenceCyclePath, NormalizedCycleDeclaration>,
    edges: &BTreeSet<SequenceEdge>,
) -> Vec<u8> {
    #[derive(Serialize)]
    struct CanonicalGraph<'a> {
        framing: &'static str,
        sequence: &'a HierarchyPath,
        declarations: Vec<&'a NormalizedCycleDeclaration>,
        edges: Vec<&'a SequenceEdge>,
    }

    serde_json::to_vec(&CanonicalGraph {
        framing: "pisct:coordination:sequence-graph:v1",
        sequence,
        declarations: declarations.values().collect(),
        edges: edges.iter().collect(),
    })
    .expect("canonical sequence graph serialization cannot fail")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AcceptedSequenceGraph {
    candidate: CandidateSequenceGraph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DeclarationStatus {
    Declared,
    Materialized,
    Removed,
}

impl fmt::Display for DeclarationStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Declared => "declared",
            Self::Materialized => "materialized",
            Self::Removed => "removed",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SequenceStatusGraph {
    accepted: AcceptedSequenceGraph,
    statuses: BTreeMap<SequenceCyclePath, DeclarationStatus>,
}

impl SequenceStatusGraph {
    pub(super) fn from_accepted(accepted: AcceptedSequenceGraph) -> Self {
        let statuses = accepted
            .candidate
            .declarations
            .keys()
            .cloned()
            .map(|path| (path, DeclarationStatus::Declared))
            .collect();
        Self { accepted, statuses }
    }

    pub(super) fn validate_edits(
        &self,
        edits: &NormalizedSequenceEdits,
    ) -> Result<(), SequenceModelError> {
        for edit in &edits.0 {
            let Some(path) = edit.edit_target() else {
                continue;
            };
            let status = self.statuses.get(path).copied().ok_or_else(|| {
                SequenceModelError::MissingDeclaration {
                    path: path.0.to_string(),
                }
            })?;
            if status != DeclarationStatus::Declared {
                return Err(SequenceModelError::IllegalEditTarget {
                    path: path.0.to_string(),
                    status,
                });
            }
        }
        Ok(())
    }

    pub(super) fn transition(
        &mut self,
        path: &str,
        to: DeclarationStatus,
    ) -> Result<(), SequenceModelError> {
        let path = SequenceCyclePath::parse(&self.accepted.candidate.sequence, "path", path)?;
        let from = self.statuses.get(&path).copied().ok_or_else(|| {
            SequenceModelError::MissingDeclaration {
                path: path.0.to_string(),
            }
        })?;
        if from != DeclarationStatus::Declared
            || !matches!(
                to,
                DeclarationStatus::Materialized | DeclarationStatus::Removed
            )
        {
            return Err(SequenceModelError::IllegalStatusTransition {
                path: path.0.to_string(),
                from,
                to,
            });
        }
        self.statuses.insert(path, to);
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SequenceAvailability {
    status: SequenceStatusGraph,
    available: BTreeSet<SequenceCyclePath>,
}

impl SequenceAvailability {
    pub(super) fn new(
        status: SequenceStatusGraph,
        available: Vec<String>,
    ) -> Result<Self, SequenceModelError> {
        let mut normalized = BTreeSet::new();
        for path in available {
            let path =
                SequenceCyclePath::parse(&status.accepted.candidate.sequence, "path", &path)?;
            let declaration_status = status.statuses.get(&path).copied().ok_or_else(|| {
                SequenceModelError::MissingDeclaration {
                    path: path.0.to_string(),
                }
            })?;
            if declaration_status != DeclarationStatus::Declared {
                return Err(SequenceModelError::IllegalEditTarget {
                    path: path.0.to_string(),
                    status: declaration_status,
                });
            }
            normalized.insert(path);
        }
        Ok(Self {
            status,
            available: normalized,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::role::SequenceEditInput;
    use super::*;

    fn bound_specification_section_fixture() -> StoredSpecificationSectionBinding {
        StoredSpecificationSectionBinding {
            path: "P09".to_owned(),
            document_id: "01991f29-7c00-7000-8000-000000000002".to_owned(),
            section_id: "01991f29-7c00-7000-8000-000000000001".to_owned(),
            generation: 1,
            basis_digest: sha256::digest_hex(b"typed specification document fixture"),
            section_digest: sha256::digest_hex(b"typed specification section fixture"),
            source_revision_path: "P09/V01".to_owned(),
        }
    }

    #[test]
    fn sequence_models_close_bounds_and_unknown_fields() {
        let input = serde_json::json!({
            "operation": "declare_cycle",
            "title": "Cycle",
            "outcome": "Outcome",
            "repository": "pisct",
            "specification_sections": ["P09-S09.2"],
            "entry_conditions": ["Reviewed plan"],
            "exit_evidence": ["Focused tests pass"],
            "handoff": "Candidate",
            "unknown": true
        });
        assert!(serde_json::from_value::<SequenceEditInput>(input).is_err());

        let oversized = "x".repeat(MAX_SEQUENCE_TEXT_BYTES + 1);
        assert!(matches!(
            SequenceText::normalize("title", oversized),
            Err(SequenceModelError::TextTooLong { field: "title", .. })
        ));

        let duplicate_list = sequence_edit(serde_json::json!({
            "operation": "declare_cycle",
            "title": "Cycle",
            "outcome": "Outcome",
            "repository": "pisct",
            "specification_sections": [
                {"path":"P09","section_id":"00000000-0000-7000-8000-000000000001"},
                {"path":"P09","section_id":"00000000-0000-7000-8000-000000000001"}
            ],
            "entry_conditions": ["Reviewed plan"],
            "exit_evidence": ["Focused tests pass"],
            "handoff": "Candidate"
        }));
        assert!(matches!(
            AuthoredSequenceEdits::new(vec![duplicate_list])
                .unwrap()
                .normalize(&sequence_path()),
            Err(SequenceModelError::DuplicateSpecificationSectionTarget { .. })
        ));

        let all_five = vec![
            declaration_edit("declare_cycle", None),
            declaration_edit("revise_cycle", Some(cycle_path(1))),
            sequence_edit(serde_json::json!({
                "operation": "remove_cycle",
                "path": cycle_path(1)
            })),
            sequence_edit(serde_json::json!({
                "operation": "add_predecessor",
                "cycle_path": cycle_path(2),
                "depends_on": cycle_path(1)
            })),
            sequence_edit(serde_json::json!({
                "operation": "remove_predecessor",
                "cycle_path": cycle_path(2),
                "depends_on": cycle_path(1)
            })),
        ];
        assert!(
            AuthoredSequenceEdits::new(all_five)
                .unwrap()
                .normalize(&sequence_path())
                .is_ok()
        );

        assert!(matches!(
            AuthoredSequenceEdits::new(Vec::new()),
            Err(SequenceModelError::EmptyOperations)
        ));
        assert!(matches!(
            AuthoredSequenceEdits::new(
                (0..=MAX_SEQUENCE_EDIT_OPERATIONS)
                    .map(|_| declaration_edit("declare_cycle", None))
                    .collect()
            ),
            Err(SequenceModelError::TooManyOperations { .. })
        ));

        let large = large_text_list();
        let large_operation = |title: &str| {
            sequence_edit(serde_json::json!({
                "operation": "declare_cycle",
                "title": title,
                "outcome": "Outcome",
                "repository": "pisct",
                "specification_sections": [{"path":"P09","section_id":"00000000-0000-7000-8000-000000000001"}],
                "entry_conditions": large,
                "exit_evidence": large,
                "handoff": "Candidate"
            }))
        };
        assert!(matches!(
            AuthoredSequenceEdits::new(vec![large_operation("One"), large_operation("Two")])
                .unwrap()
                .normalize(&sequence_path()),
            Err(SequenceModelError::RequestTooLarge { .. })
        ));
    }

    #[test]
    fn sequence_declaration_rejects_unresolved_specification_section_text() {
        let typed = serde_json::json!({
            "operation": "declare_cycle",
            "title": "Cycle",
            "outcome": "Outcome",
            "repository": "pisct",
            "specification_sections": [{
                "path": "P09",
                "section_id": "01991f29-7c00-7000-8000-000000000001"
            }],
            "entry_conditions": ["Reviewed plan"],
            "exit_evidence": ["Focused tests pass"],
            "handoff": "Candidate"
        });
        assert!(
            serde_json::from_value::<SequenceEditInput>(typed).is_ok(),
            "typed project-local section targets must be the authored declaration contract"
        );

        let prose = serde_json::json!({
            "operation": "declare_cycle",
            "title": "Cycle",
            "outcome": "Outcome",
            "repository": "pisct",
            "specification_sections": ["P09-S09.2"],
            "entry_conditions": ["Reviewed plan"],
            "exit_evidence": ["Focused tests pass"],
            "handoff": "Candidate"
        });
        assert!(
            serde_json::from_value::<SequenceEditInput>(prose).is_err(),
            "unresolved prose must not deserialize as a declaration target"
        );
    }

    #[test]
    fn sequence_graph_rejects_missing_self_duplicate_and_cycles() {
        let sequence = sequence_path();
        let first = declaration(&sequence, 1, "one");
        let second = declaration(&sequence, 2, "two");
        let missing = SequenceEdge::parse(&sequence, &cycle_path(2), &cycle_path(3))
            .expect("same-sequence edge");
        assert!(matches!(
            CandidateSequenceGraph::new(
                sequence.clone(),
                vec![first.clone(), second.clone()],
                vec![missing]
            ),
            Err(SequenceModelError::MissingDeclaration { .. })
        ));

        assert!(matches!(
            SequenceEdge::parse(&sequence, &cycle_path(1), &cycle_path(1)),
            Err(SequenceModelError::SelfEdge { .. })
        ));

        let edge =
            SequenceEdge::parse(&sequence, &cycle_path(2), &cycle_path(1)).expect("valid edge");
        assert!(matches!(
            CandidateSequenceGraph::new(
                sequence.clone(),
                vec![first.clone(), second.clone()],
                vec![edge.clone(), edge],
            ),
            Err(SequenceModelError::DuplicateEdge { .. })
        ));

        let reverse = SequenceEdge::parse(&sequence, &cycle_path(1), &cycle_path(2))
            .expect("valid reverse edge");
        assert!(matches!(
            CandidateSequenceGraph::new(
                sequence,
                vec![first, second],
                vec![
                    SequenceEdge::parse(&sequence_path(), &cycle_path(2), &cycle_path(1)).unwrap(),
                    reverse,
                ]
            ),
            Err(SequenceModelError::Cycle)
        ));

        let sequence = sequence_path();
        assert!(matches!(
            NormalizedCycleDeclaration::normalize(
                &sequence,
                AuthoredCycleDeclaration {
                    path: "P09/I01/S02/C01".into(),
                    title: "Cycle".into(),
                    outcome: "Outcome".into(),
                    repository: "pisct".into(),
                    specification_sections: vec![bound_specification_section_fixture()],
                    entry_conditions: vec!["Reviewed plan".into()],
                    exit_evidence: vec!["Focused tests pass".into()],
                    handoff: "Candidate".into(),
                },
            ),
            Err(SequenceModelError::PathOutsideSequence { .. })
        ));
        let first = declaration(&sequence, 1, "one");
        assert!(matches!(
            CandidateSequenceGraph::new(sequence.clone(), vec![first.clone(), first], Vec::new(),),
            Err(SequenceModelError::DuplicateDeclaration { .. })
        ));
        let too_many_declarations = (1..=MAX_ACTIVE_DECLARATIONS + 1)
            .map(|index| declaration(&sequence, u32::try_from(index).unwrap(), "outcome"))
            .collect();
        assert!(matches!(
            CandidateSequenceGraph::new(sequence.clone(), too_many_declarations, Vec::new()),
            Err(SequenceModelError::TooManyDeclarations { .. })
        ));
        let first = declaration(&sequence, 1, "one");
        let second = declaration(&sequence, 2, "two");
        let edge = SequenceEdge::parse(&sequence, &cycle_path(2), &cycle_path(1)).unwrap();
        assert!(matches!(
            CandidateSequenceGraph::new(
                sequence.clone(),
                vec![first, second],
                vec![edge; MAX_SEQUENCE_EDGES + 1],
            ),
            Err(SequenceModelError::TooManyEdges { .. })
        ));

        let candidate = CandidateSequenceGraph::new(
            sequence.clone(),
            vec![declaration(&sequence, 1, "one")],
            Vec::new(),
        )
        .unwrap();
        let mut statuses = SequenceStatusGraph::from_accepted(candidate.accept());
        statuses
            .transition(&cycle_path(1), DeclarationStatus::Materialized)
            .unwrap();
        let revise =
            AuthoredSequenceEdits::new(vec![declaration_edit("revise_cycle", Some(cycle_path(1)))])
                .unwrap()
                .normalize(&sequence)
                .unwrap();
        assert!(matches!(
            statuses.validate_edits(&revise),
            Err(SequenceModelError::IllegalEditTarget {
                status: DeclarationStatus::Materialized,
                ..
            })
        ));
        assert!(matches!(
            statuses.transition(&cycle_path(1), DeclarationStatus::Removed),
            Err(SequenceModelError::IllegalStatusTransition { .. })
        ));
        assert!(matches!(
            SequenceAvailability::new(statuses, vec![cycle_path(1)]),
            Err(SequenceModelError::IllegalEditTarget { .. })
        ));
    }

    #[test]
    fn sequence_digest_is_order_independent_but_semantic() {
        let sequence = sequence_path();
        let first = declaration(&sequence, 1, "one");
        let second = declaration(&sequence, 2, "two");
        let edge = SequenceEdge::parse(&sequence, &cycle_path(2), &cycle_path(1)).unwrap();
        let ordered = CandidateSequenceGraph::new(
            sequence.clone(),
            vec![first.clone(), second.clone()],
            vec![edge.clone()],
        )
        .unwrap();
        let permuted =
            CandidateSequenceGraph::new(sequence.clone(), vec![second, first], vec![edge]).unwrap();
        let changed = CandidateSequenceGraph::new(
            sequence.clone(),
            vec![
                declaration(&sequence, 1, "changed"),
                declaration(&sequence, 2, "two"),
            ],
            vec![SequenceEdge::parse(&sequence, &cycle_path(2), &cycle_path(1)).unwrap()],
        )
        .unwrap();

        assert_eq!(ordered.digest(), permuted.digest());
        assert_ne!(ordered.digest(), changed.digest());
        assert_eq!(
            ordered.paths().map(ToString::to_string).collect::<Vec<_>>(),
            vec![cycle_path(1), cycle_path(2)]
        );

        let large = large_text_list();
        let heavy = |index: u32| {
            NormalizedCycleDeclaration::normalize(
                &sequence,
                AuthoredCycleDeclaration {
                    path: cycle_path(index),
                    title: format!("Cycle {index}"),
                    outcome: "Outcome".into(),
                    repository: "pisct".into(),
                    specification_sections: large
                        .iter()
                        .map(|value| StoredSpecificationSectionBinding {
                            path: "P09".into(),
                            document_id: DocumentId::generate().to_string(),
                            section_id: SectionId::generate().to_string(),
                            generation: 1,
                            basis_digest: sha256::digest_hex(b"basis"),
                            section_digest: sha256::digest_hex(value.as_bytes()),
                            source_revision_path: "P09/V01".into(),
                        })
                        .collect(),
                    entry_conditions: large.clone(),
                    exit_evidence: large.clone(),
                    handoff: "Candidate".into(),
                },
            )
            .unwrap()
        };
        assert!(matches!(
            CandidateSequenceGraph::new(sequence.clone(), vec![heavy(1), heavy(2)], Vec::new()),
            Err(SequenceModelError::ResponseTooLarge { .. })
        ));
    }

    fn sequence_edit(value: serde_json::Value) -> SequenceEditInput {
        serde_json::from_value(value).expect("valid authored sequence edit")
    }

    fn declaration_edit(operation: &str, path: Option<String>) -> SequenceEditInput {
        let mut value = serde_json::json!({
            "operation": operation,
            "title": "Cycle",
            "outcome": "Outcome",
            "repository": "pisct",
            "specification_sections": [{"path":"P09","section_id":"00000000-0000-7000-8000-000000000001"}],
            "entry_conditions": ["Reviewed plan"],
            "exit_evidence": ["Focused tests pass"],
            "handoff": "Candidate"
        });
        if let Some(path) = path {
            value["path"] = serde_json::Value::String(path);
        }
        sequence_edit(value)
    }

    fn large_text_list() -> Vec<String> {
        (0..MAX_SEQUENCE_LIST_ITEMS)
            .map(|index| format!("{index:03}{}", "x".repeat(MAX_SEQUENCE_TEXT_BYTES - 3)))
            .collect()
    }

    fn sequence_path() -> crate::coordination::path::HierarchyPath {
        crate::coordination::path::HierarchyPath::parse("P09/I01/S01").unwrap()
    }

    fn cycle_path(index: u32) -> String {
        format!("P09/I01/S01/C{index:02}")
    }

    fn declaration(
        sequence: &crate::coordination::path::HierarchyPath,
        index: u32,
        outcome: &str,
    ) -> NormalizedCycleDeclaration {
        NormalizedCycleDeclaration::normalize(
            sequence,
            AuthoredCycleDeclaration {
                path: cycle_path(index),
                title: format!("Cycle {index}"),
                outcome: outcome.into(),
                repository: "pisct".into(),
                specification_sections: vec![bound_specification_section_fixture()],
                entry_conditions: vec!["Reviewed plan".into()],
                exit_evidence: vec!["Focused tests pass".into()],
                handoff: "Candidate".into(),
            },
        )
        .unwrap()
    }
}
