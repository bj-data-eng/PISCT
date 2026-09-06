use super::*;

/// External facts the coordinator must establish, not generated placeholder values.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LifecycleBasisInput {
    CheckPolicy,
    Toolchain,
    Configuration,
    ImplementationSource,
}

/// Initial setup guidance, never a ready action or complete mutation request.
/// Source identities are the owner's current attachment observations; the
/// establishment command re-observes them before accepting the supplied basis.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LifecycleBasisPreparation {
    project: ProjectKey,
    epoch: ProjectEpoch,
    required_inputs: [LifecycleBasisInput; 4],
    implementation_source: SourceBasis,
    source_inspection: Box<[RepositoryQuery]>,
}

impl LifecycleBasisPreparation {
    pub(crate) fn new(project: ProjectKey, epoch: ProjectEpoch, source: SourceBasis) -> Self {
        let repositories = source
            .revisions()
            .iter()
            .map(|revision| revision.scope().repository().clone())
            .collect::<std::collections::BTreeSet<_>>();
        let source_inspection = repositories
            .into_iter()
            .map(|repository| {
                RepositoryQuery::new(RepositoryKey::new(project.workspace().clone(), repository))
            })
            .collect();
        Self {
            project,
            epoch,
            required_inputs: [
                LifecycleBasisInput::CheckPolicy,
                LifecycleBasisInput::Toolchain,
                LifecycleBasisInput::Configuration,
                LifecycleBasisInput::ImplementationSource,
            ],
            implementation_source: source,
            source_inspection,
        }
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn required_inputs(&self) -> &[LifecycleBasisInput; 4] {
        &self.required_inputs
    }
    #[must_use]
    pub const fn implementation_source(&self) -> &SourceBasis {
        &self.implementation_source
    }
    #[must_use]
    pub fn source_inspection(&self) -> &[RepositoryQuery] {
        &self.source_inspection
    }
}
