use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{error::BuildError, path::MAX_CLAUSE_DEPTH};

const ONE_MEBIBYTE: usize = 1024 * 1024;

/// Semantic and operational bounds enforced by one core database family.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoreLimits {
    max_selected_entities_per_project: usize,
    max_mutations_per_transition: usize,
    max_sections_per_document: usize,
    max_document_depth: usize,
    max_document_bytes: usize,
    max_review_package_bytes: usize,
    max_dependencies_per_entity: usize,
    max_sequence_edges: usize,
    max_findings_per_review: usize,
    max_remediation_targets: usize,
    mailbox_capacity: usize,
}

impl Default for CoreLimits {
    fn default() -> Self {
        Self {
            max_selected_entities_per_project: 4_096,
            max_mutations_per_transition: 128,
            max_sections_per_document: 512,
            max_document_depth: 8,
            max_document_bytes: ONE_MEBIBYTE,
            max_review_package_bytes: ONE_MEBIBYTE,
            max_dependencies_per_entity: 128,
            max_sequence_edges: 1_024,
            max_findings_per_review: 64,
            max_remediation_targets: 64,
            mailbox_capacity: 64,
        }
    }
}

impl CoreLimits {
    /// Context-free intrinsic bounds used only while decoding a value before
    /// its persisted storage contract is available. The owner must revalidate
    /// the decoded aggregate against its exact configured limits.
    pub(crate) const fn intrinsic_decode() -> Self {
        Self {
            max_selected_entities_per_project: usize::MAX,
            max_mutations_per_transition: usize::MAX,
            max_sections_per_document: usize::MAX,
            max_document_depth: MAX_CLAUSE_DEPTH,
            max_document_bytes: usize::MAX,
            max_review_package_bytes: usize::MAX,
            max_dependencies_per_entity: usize::MAX,
            max_sequence_edges: usize::MAX,
            max_findings_per_review: usize::MAX,
            max_remediation_targets: usize::MAX,
            mailbox_capacity: usize::MAX,
        }
    }
    /// Constructs a complete validated limit set.
    #[expect(
        clippy::too_many_arguments,
        reason = "each independent persisted or operational bound is explicit"
    )]
    pub fn new(
        max_selected_entities_per_project: usize,
        max_mutations_per_transition: usize,
        max_sections_per_document: usize,
        max_document_depth: usize,
        max_document_bytes: usize,
        max_review_package_bytes: usize,
        max_dependencies_per_entity: usize,
        max_sequence_edges: usize,
        max_findings_per_review: usize,
        max_remediation_targets: usize,
        mailbox_capacity: usize,
    ) -> std::result::Result<Self, BuildError> {
        let limits = Self {
            max_selected_entities_per_project,
            max_mutations_per_transition,
            max_sections_per_document,
            max_document_depth,
            max_document_bytes,
            max_review_package_bytes,
            max_dependencies_per_entity,
            max_sequence_edges,
            max_findings_per_review,
            max_remediation_targets,
            mailbox_capacity,
        };
        limits.validate()?;
        Ok(limits)
    }

    pub(crate) fn validate(&self) -> std::result::Result<(), BuildError> {
        let values = [
            (
                "max_selected_entities_per_project",
                self.max_selected_entities_per_project,
            ),
            (
                "max_mutations_per_transition",
                self.max_mutations_per_transition,
            ),
            ("max_sections_per_document", self.max_sections_per_document),
            ("max_document_depth", self.max_document_depth),
            ("max_document_bytes", self.max_document_bytes),
            ("max_review_package_bytes", self.max_review_package_bytes),
            (
                "max_dependencies_per_entity",
                self.max_dependencies_per_entity,
            ),
            ("max_sequence_edges", self.max_sequence_edges),
            ("max_findings_per_review", self.max_findings_per_review),
            ("max_remediation_targets", self.max_remediation_targets),
            ("mailbox_capacity", self.mailbox_capacity),
        ];
        if let Some((name, _)) = values.into_iter().find(|(_, value)| *value == 0) {
            return Err(BuildError::invalid(format!("{name} must be positive")));
        }
        if self.max_dependencies_per_entity > self.max_sequence_edges {
            return Err(BuildError::invalid(
                "max_dependencies_per_entity cannot exceed max_sequence_edges",
            ));
        }
        if self.max_document_depth > MAX_CLAUSE_DEPTH {
            return Err(BuildError::invalid(format!(
                "max_document_depth cannot exceed the addressable ISO 2145 depth of {MAX_CLAUSE_DEPTH}"
            )));
        }
        Ok(())
    }

    #[must_use]
    pub const fn max_selected_entities_per_project(&self) -> usize {
        self.max_selected_entities_per_project
    }

    #[must_use]
    pub const fn max_mutations_per_transition(&self) -> usize {
        self.max_mutations_per_transition
    }

    #[must_use]
    pub const fn max_sections_per_document(&self) -> usize {
        self.max_sections_per_document
    }

    #[must_use]
    pub const fn max_document_depth(&self) -> usize {
        self.max_document_depth
    }

    #[must_use]
    pub const fn max_document_bytes(&self) -> usize {
        self.max_document_bytes
    }

    #[must_use]
    pub const fn max_review_package_bytes(&self) -> usize {
        self.max_review_package_bytes
    }

    #[must_use]
    pub const fn max_dependencies_per_entity(&self) -> usize {
        self.max_dependencies_per_entity
    }

    #[must_use]
    pub const fn max_sequence_edges(&self) -> usize {
        self.max_sequence_edges
    }

    #[must_use]
    pub const fn max_findings_per_review(&self) -> usize {
        self.max_findings_per_review
    }

    #[must_use]
    pub const fn max_remediation_targets(&self) -> usize {
        self.max_remediation_targets
    }

    #[must_use]
    pub const fn mailbox_capacity(&self) -> usize {
        self.mailbox_capacity
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
enum TestLimit {
    SelectedEntities,
    TransitionMutations,
    DocumentSections,
    DocumentDepth,
    DocumentBytes,
    ReviewPackageBytes,
    DependenciesPerEntity,
    SequenceEdges,
    FindingsPerReview,
    RemediationTargets,
}

#[cfg(test)]
impl CoreLimits {
    fn with_test_limit(
        mut self,
        limit: TestLimit,
        value: usize,
    ) -> std::result::Result<Self, BuildError> {
        match limit {
            TestLimit::SelectedEntities => self.max_selected_entities_per_project = value,
            TestLimit::TransitionMutations => self.max_mutations_per_transition = value,
            TestLimit::DocumentSections => self.max_sections_per_document = value,
            TestLimit::DocumentDepth => self.max_document_depth = value,
            TestLimit::DocumentBytes => self.max_document_bytes = value,
            TestLimit::ReviewPackageBytes => self.max_review_package_bytes = value,
            TestLimit::DependenciesPerEntity => self.max_dependencies_per_entity = value,
            TestLimit::SequenceEdges => {
                self.max_sequence_edges = value;
                self.max_dependencies_per_entity = self.max_dependencies_per_entity.min(value);
            }
            TestLimit::FindingsPerReview => self.max_findings_per_review = value,
            TestLimit::RemediationTargets => self.max_remediation_targets = value,
        }
        self.validate()?;
        Ok(self)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LimitsWire {
    max_selected_entities_per_project: usize,
    max_mutations_per_transition: usize,
    max_sections_per_document: usize,
    max_document_depth: usize,
    max_document_bytes: usize,
    max_review_package_bytes: usize,
    max_dependencies_per_entity: usize,
    max_sequence_edges: usize,
    max_findings_per_review: usize,
    max_remediation_targets: usize,
    mailbox_capacity: usize,
}

impl From<&CoreLimits> for LimitsWire {
    fn from(value: &CoreLimits) -> Self {
        Self {
            max_selected_entities_per_project: value.max_selected_entities_per_project,
            max_mutations_per_transition: value.max_mutations_per_transition,
            max_sections_per_document: value.max_sections_per_document,
            max_document_depth: value.max_document_depth,
            max_document_bytes: value.max_document_bytes,
            max_review_package_bytes: value.max_review_package_bytes,
            max_dependencies_per_entity: value.max_dependencies_per_entity,
            max_sequence_edges: value.max_sequence_edges,
            max_findings_per_review: value.max_findings_per_review,
            max_remediation_targets: value.max_remediation_targets,
            mailbox_capacity: value.mailbox_capacity,
        }
    }
}

impl Serialize for CoreLimits {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        LimitsWire::from(self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CoreLimits {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = LimitsWire::deserialize(deserializer)?;
        Self::new(
            value.max_selected_entities_per_project,
            value.max_mutations_per_transition,
            value.max_sections_per_document,
            value.max_document_depth,
            value.max_document_bytes,
            value.max_review_package_bytes,
            value.max_dependencies_per_entity,
            value.max_sequence_edges,
            value.max_findings_per_review,
            value.max_remediation_targets,
            value.mailbox_capacity,
        )
        .map_err(de::Error::custom)
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "limits_boundary_tests.rs"]
mod boundary_tests;
