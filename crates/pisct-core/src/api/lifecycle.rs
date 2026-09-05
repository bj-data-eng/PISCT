use super::*;

/// Establishes the one initial lifecycle evidence basis after planning is accepted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EstablishLifecycleBasis {
    project: ProjectKey,
    epoch: ProjectEpoch,
    basis: LifecycleBasisAuthority,
}

impl EstablishLifecycleBasis {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        basis: LifecycleBasisAuthority,
    ) -> crate::Result<Self> {
        if basis.finalization_source().is_some() {
            return Err(invalid(
                "initial lifecycle basis cannot contain finalization source authority",
            ));
        }
        Ok(Self {
            project,
            epoch,
            basis,
        })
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
    pub const fn basis(&self) -> &LifecycleBasisAuthority {
        &self.basis
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct EstablishLifecycleBasisWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    basis: LifecycleBasisAuthority,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    EstablishLifecycleBasis,
    EstablishLifecycleBasisWire,
    "EstablishLifecycleBasis"
);

impl<'de> Deserialize<'de> for EstablishLifecycleBasis {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = EstablishLifecycleBasisWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.basis).map_err(serde::de::Error::custom)
    }
}

/// Requests the next exact worker or reviewer attempt for one declared action.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CheckoutRole {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    expected_attempt: AttemptNumber,
}

impl CheckoutRole {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        action: ActionKind,
        target: ActionTarget,
        expected_attempt: AttemptNumber,
    ) -> crate::Result<Self> {
        if target.project() != project.project() {
            return Err(invalid(
                "role checkout target belongs to a different project",
            ));
        }
        validate_action_target(action, target)?;
        if crate::workflow::action_spec(action)
            .and_then(|spec| spec.executor().role())
            .is_none()
        {
            return Err(invalid("role checkout action is not role-executed"));
        }
        Ok(Self {
            project,
            epoch,
            action,
            target,
            expected_attempt,
        })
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
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }

    #[must_use]
    pub const fn expected_attempt(&self) -> AttemptNumber {
        self.expected_attempt
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckoutRoleWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    expected_attempt: AttemptNumber,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(CheckoutRole, CheckoutRoleWire, "CheckoutRole");

impl<'de> Deserialize<'de> for CheckoutRole {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CheckoutRoleWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.action,
            wire.target,
            wire.expected_attempt,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Returns one exact role outcome. The core observes and derives any
/// post-operation lifecycle basis; callers cannot author source authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SubmitRole {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: RoleSubmission,
}

impl SubmitRole {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        submission: RoleSubmission,
    ) -> crate::Result<Self> {
        if submission.attempt().revision().path().project() != project.project() {
            return Err(invalid("role submission belongs to a different project"));
        }
        Ok(Self {
            project,
            epoch,
            submission,
        })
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
    pub const fn submission(&self) -> &RoleSubmission {
        &self.submission
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitRoleWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: RoleSubmission,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(SubmitRole, SubmitRoleWire, "SubmitRole");

impl<'de> Deserialize<'de> for SubmitRole {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = SubmitRoleWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.submission).map_err(serde::de::Error::custom)
    }
}

/// Answers one exact ready yes/no attestation prompt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SubmitAttestation {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    contract_revision: AttestationContractRevision,
    answer: AttestationAnswer,
}

impl SubmitAttestation {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        action: ActionKind,
        target: ActionTarget,
        contract_revision: AttestationContractRevision,
        answer: AttestationAnswer,
    ) -> crate::Result<Self> {
        if target.project() != project.project() {
            return Err(invalid("attestation target belongs to a different project"));
        }
        validate_known_action_target(action, target)?;
        Ok(Self {
            project,
            epoch,
            action,
            target,
            contract_revision,
            answer,
        })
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
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }

    #[must_use]
    pub const fn contract_revision(&self) -> AttestationContractRevision {
        self.contract_revision
    }

    #[must_use]
    pub const fn answer(&self) -> AttestationAnswer {
        self.answer
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitAttestationWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    contract_revision: AttestationContractRevision,
    answer: AttestationAnswer,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    SubmitAttestation,
    SubmitAttestationWire,
    "SubmitAttestation"
);

impl<'de> Deserialize<'de> for SubmitAttestation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = SubmitAttestationWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.action,
            wire.target,
            wire.contract_revision,
            wire.answer,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Requests the next exact checkout for one declared external effect.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CheckoutEffect {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: crate::RevisionPath,
    expected_attempt: EffectAttemptNumber,
}

#[cfg(test)]
impl CheckoutEffect {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        action: ActionKind,
        target: crate::RevisionPath,
        expected_attempt: EffectAttemptNumber,
    ) -> crate::Result<Self> {
        if target.path().project() != project.project() {
            return Err(invalid(
                "effect checkout target belongs to a different project",
            ));
        }
        validate_action_target(action, ActionTarget::Revision(target))?;
        if crate::workflow::action_spec(action)
            .is_none_or(|spec| spec.executor() != crate::ExecutorKind::ExternalEffect)
        {
            return Err(invalid("effect checkout action is not externally executed"));
        }
        Ok(Self {
            project,
            epoch,
            action,
            target,
            expected_attempt,
        })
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
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> crate::RevisionPath {
        self.target
    }

    #[must_use]
    pub const fn expected_attempt(&self) -> EffectAttemptNumber {
        self.expected_attempt
    }
}

#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckoutEffectWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: crate::RevisionPath,
    expected_attempt: EffectAttemptNumber,
}

#[cfg(test)]
impl<'de> Deserialize<'de> for CheckoutEffect {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CheckoutEffectWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.action,
            wire.target,
            wire.expected_attempt,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Returns one exact external-effect outcome. The core observes and derives
/// its post-operation lifecycle basis.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SubmitEffect {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: EffectSubmission,
}

#[cfg(test)]
impl SubmitEffect {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        submission: EffectSubmission,
    ) -> crate::Result<Self> {
        if submission.outcome().checkout().target().path().project() != project.project() {
            return Err(invalid("effect submission belongs to a different project"));
        }
        Ok(Self {
            project,
            epoch,
            submission,
        })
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
    pub const fn submission(&self) -> &EffectSubmission {
        &self.submission
    }
}

#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitEffectWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: EffectSubmission,
}

#[cfg(test)]
impl<'de> Deserialize<'de> for SubmitEffect {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = SubmitEffectWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.submission).map_err(serde::de::Error::custom)
    }
}

/// Binds one exact blocking finding to its authorized resolution paths.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ResolveFinding {
    project: ProjectKey,
    epoch: ProjectEpoch,
    resolution: FindingResolution,
}

impl ResolveFinding {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        resolution: FindingResolution,
    ) -> crate::Result<Self> {
        if resolution.finding().review().revision().path().project() != project.project()
            || resolution
                .targets()
                .iter()
                .any(|target| target.path().project() != project.project())
        {
            return Err(invalid("finding resolution crosses project boundaries"));
        }
        Ok(Self {
            project,
            epoch,
            resolution,
        })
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
    pub const fn resolution(&self) -> &FindingResolution {
        &self.resolution
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct ResolveFindingWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    resolution: FindingResolution,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(ResolveFinding, ResolveFindingWire, "ResolveFinding");

impl<'de> Deserialize<'de> for ResolveFinding {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ResolveFindingWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.resolution).map_err(serde::de::Error::custom)
    }
}
