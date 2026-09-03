use super::*;

/// Exact currentness basis frozen into an assignment or evidence receipt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct EvidenceBasis {
    revisions: Box<[RevisionPath]>,
    target_impact_generation: ProjectRevision,
    check_policy: CheckPolicyBasis,
    toolchain: ToolchainBasis,
    configuration: ConfigurationBasis,
    implementation_source: SourceBasis,
    finalization_source: Option<SourceBasis>,
}

impl EvidenceBasis {
    pub fn new(
        revisions: impl Into<Box<[RevisionPath]>>,
        target_impact_generation: ProjectRevision,
        check_policy: CheckPolicyBasis,
        toolchain: ToolchainBasis,
        configuration: ConfigurationBasis,
        implementation_source: SourceBasis,
        finalization_source: Option<SourceBasis>,
    ) -> Result<Self> {
        let revisions = revisions.into();
        if revisions.is_empty() {
            return Err(invalid(
                Phase::Normalize,
                "an evidence basis requires at least one selected revision",
            ));
        }
        if revisions
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
        {
            return Err(invalid(
                Phase::Normalize,
                "evidence-basis revisions must be strictly sorted by path and unique",
            ));
        }
        let project = revisions[0].path().project();
        if revisions
            .iter()
            .any(|revision| revision.path().project() != project)
        {
            return Err(invalid(
                Phase::Normalize,
                "an evidence basis cannot cross project boundaries",
            ));
        }
        Ok(Self {
            revisions,
            target_impact_generation,
            check_policy,
            toolchain,
            configuration,
            implementation_source,
            finalization_source,
        })
    }

    #[must_use]
    pub fn revisions(&self) -> &[RevisionPath] {
        &self.revisions
    }

    #[must_use]
    pub const fn target_impact_generation(&self) -> ProjectRevision {
        self.target_impact_generation
    }

    #[must_use]
    pub const fn check_policy(&self) -> &CheckPolicyBasis {
        &self.check_policy
    }

    #[must_use]
    pub const fn toolchain(&self) -> &ToolchainBasis {
        &self.toolchain
    }

    #[must_use]
    pub const fn configuration(&self) -> &ConfigurationBasis {
        &self.configuration
    }

    #[must_use]
    pub const fn implementation_source(&self) -> &SourceBasis {
        &self.implementation_source
    }

    #[must_use]
    pub const fn finalization_source(&self) -> Option<&SourceBasis> {
        self.finalization_source.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceBasisWire {
    revisions: Box<[RevisionPath]>,
    target_impact_generation: ProjectRevision,
    check_policy: CheckPolicyBasis,
    toolchain: ToolchainBasis,
    configuration: ConfigurationBasis,
    implementation_source: SourceBasis,
    finalization_source: Option<SourceBasis>,
}

impl<'de> Deserialize<'de> for EvidenceBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EvidenceBasisWire::deserialize(deserializer)?;
        Self::new(
            wire.revisions,
            wire.target_impact_generation,
            wire.check_policy,
            wire.toolchain,
            wire.configuration,
            wire.implementation_source,
            wire.finalization_source,
        )
        .map_err(de::Error::custom)
    }
}

/// Compact immutable reference to one accepted implementation attempt in the
/// assignment's transitive prerequisite closure. Full Git span evidence stays
/// in that originating worker outcome and is never copied into successors.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct ImplementationSpanEvidence {
    attempt: RoleAttemptPath,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImplementationSpanEvidenceWire {
    attempt: RoleAttemptPath,
}

impl<'de> Deserialize<'de> for ImplementationSpanEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ImplementationSpanEvidenceWire::deserialize(deserializer)?;
        Self::new(wire.attempt).map_err(de::Error::custom)
    }
}

impl ImplementationSpanEvidence {
    pub fn new(attempt: RoleAttemptPath) -> Result<Self> {
        if attempt.role() != RoleKind::Worker {
            return Err(invalid(
                Phase::Normalize,
                "reviewed repository spans require a worker attempt",
            ));
        }
        Ok(Self { attempt })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }
}
