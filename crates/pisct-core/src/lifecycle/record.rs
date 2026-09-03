#[cfg(test)]
use super::context::validate_effect_observation;
use super::context::{
    validate_effect_observation_for_contract, validate_terminal_observation,
    validate_terminal_observation_for_contract,
};
use super::outcome::EffectSubmissionWire;
use super::*;

/// One persisted role assignment and its optional immutable terminal return.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoleAttemptRecord {
    assignment: RoleAssignment,
    submission: Option<RoleSubmission>,
    basis_after: Option<BasisObservation>,
}

impl RoleAttemptRecord {
    pub fn new(
        assignment: RoleAssignment,
        submission: Option<RoleSubmission>,
        basis_after: Option<BasisObservation>,
    ) -> Result<Self> {
        if submission
            .as_ref()
            .is_some_and(|submission| submission.attempt() != assignment.attempt())
        {
            return Err(invalid(
                Phase::Normalize,
                "a role submission belongs to a different assignment",
            ));
        }
        if let Some(submission) = submission.as_ref() {
            validate_role_submission(&assignment, submission)?;
        }
        validate_terminal_observation(&assignment, submission.as_ref(), basis_after.as_ref())?;
        Ok(Self {
            assignment,
            submission,
            basis_after,
        })
    }

    pub(crate) fn from_completion_contract(
        assignment: RoleAssignment,
        submission: Option<RoleSubmission>,
        basis_after: Option<BasisObservation>,
        contract: CompletionContract,
    ) -> Result<Self> {
        if assignment.completion_contract().resolve() != Some(contract)
            || assignment.target_kind() != contract.target()
        {
            return Err(invalid(
                Phase::Normalize,
                "role record contract contradicts its frozen assignment",
            ));
        }
        if submission
            .as_ref()
            .is_some_and(|submission| submission.attempt() != assignment.attempt())
        {
            return Err(invalid(
                Phase::Normalize,
                "a role submission belongs to a different assignment",
            ));
        }
        if let Some(submission) = submission.as_ref() {
            validate_role_submission(&assignment, submission)?;
        }
        validate_terminal_observation_for_contract(
            &assignment,
            submission.as_ref(),
            basis_after.as_ref(),
            contract,
        )?;
        Ok(Self {
            assignment,
            submission,
            basis_after,
        })
    }

    #[must_use]
    pub const fn assignment(&self) -> &RoleAssignment {
        &self.assignment
    }

    #[must_use]
    pub const fn submission(&self) -> Option<&RoleSubmission> {
        self.submission.as_ref()
    }

    #[must_use]
    pub const fn is_live(&self) -> bool {
        self.submission.is_none()
    }

    #[must_use]
    pub const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
}

#[derive(Serialize)]
struct RoleAttemptRecordRef<'a> {
    assignment: &'a RoleAssignment,
    assignment_repository_spans: &'a [RepositorySpanBasis],
    submission: Option<&'a RoleSubmission>,
    basis_after: Option<&'a BasisObservation>,
}

impl Serialize for RoleAttemptRecord {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        RoleAttemptRecordRef {
            assignment: &self.assignment,
            assignment_repository_spans: self.assignment.repository_spans(),
            submission: self.submission.as_ref(),
            basis_after: self.basis_after.as_ref(),
        }
        .serialize(serializer)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleAttemptRecordWire {
    assignment: RoleAssignment,
    assignment_repository_spans: Box<[RepositorySpanBasis]>,
    submission: Option<RoleSubmission>,
    basis_after: Option<BasisObservation>,
}

impl<'de> Deserialize<'de> for RoleAttemptRecord {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RoleAttemptRecordWire::deserialize(deserializer)?;
        let completion_contract = wire.assignment.completion_contract();
        let target_kind = wire.assignment.target_kind();
        let contract = completion_contract
            .resolve()
            .ok_or_else(|| de::Error::custom("role record completion contract is unsupported"))?;
        let assignment = wire
            .assignment
            .with_repository_spans_for_contract(
                wire.assignment_repository_spans.into_vec(),
                completion_contract,
                target_kind,
            )
            .map_err(de::Error::custom)?;
        Self::from_completion_contract(assignment, wire.submission, wire.basis_after, contract)
            .map_err(de::Error::custom)
    }
}

/// One persisted effect checkout and its optional immutable terminal return.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectRecord {
    assignment: EffectAssignment,
    submission: Option<EffectSubmission>,
    basis_after: Option<BasisObservation>,
}

impl EffectRecord {
    #[cfg(test)]
    pub fn new(
        assignment: EffectAssignment,
        submission: Option<EffectSubmission>,
        basis_after: Option<BasisObservation>,
    ) -> Result<Self> {
        let submission = submission
            .map(|submission| submission.canonicalize_for_assignment(&assignment))
            .transpose()?;
        validate_effect_observation(&assignment, submission.as_ref(), basis_after.as_ref())?;
        Ok(Self {
            assignment,
            submission,
            basis_after,
        })
    }

    pub(crate) fn from_completion_contract(
        assignment: EffectAssignment,
        submission: Option<EffectSubmission>,
        basis_after: Option<BasisObservation>,
        contract: CompletionContract,
    ) -> Result<Self> {
        if assignment.completion_contract().resolve() != Some(contract) {
            return Err(invalid(
                Phase::Normalize,
                "effect record contract contradicts its frozen assignment",
            ));
        }
        if assignment.target_kind() != contract.target() {
            return Err(invalid(
                Phase::Normalize,
                "effect record target kind contradicts its frozen contract",
            ));
        }
        let submission = submission
            .map(|submission| submission.canonicalize_for_assignment(&assignment))
            .transpose()?;
        validate_effect_observation_for_contract(
            &assignment,
            submission.as_ref(),
            basis_after.as_ref(),
            contract,
        )?;
        Ok(Self {
            assignment,
            submission,
            basis_after,
        })
    }

    #[must_use]
    pub const fn assignment(&self) -> &EffectAssignment {
        &self.assignment
    }

    #[must_use]
    pub const fn submission(&self) -> Option<&EffectSubmission> {
        self.submission.as_ref()
    }

    #[must_use]
    pub const fn is_live(&self) -> bool {
        self.submission.is_none()
    }

    #[must_use]
    pub const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
}

#[derive(Serialize)]
struct EffectRecordRef<'a> {
    assignment: &'a EffectAssignment,
    assignment_repository_spans: &'a [RepositorySpanBasis],
    submission: Option<&'a EffectSubmission>,
    basis_after: Option<&'a BasisObservation>,
}

impl Serialize for EffectRecord {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        EffectRecordRef {
            assignment: &self.assignment,
            assignment_repository_spans: self.assignment.repository_spans(),
            submission: self.submission.as_ref(),
            basis_after: self.basis_after.as_ref(),
        }
        .serialize(serializer)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectRecordWire {
    assignment: EffectAssignment,
    assignment_repository_spans: Box<[RepositorySpanBasis]>,
    submission: Option<EffectSubmissionWire>,
    basis_after: Option<BasisObservation>,
}

impl<'de> Deserialize<'de> for EffectRecord {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EffectRecordWire::deserialize(deserializer)?;
        let completion_contract = wire.assignment.completion_contract();
        let target_kind = wire.assignment.target_kind();
        let contract = completion_contract
            .resolve()
            .ok_or_else(|| de::Error::custom("effect record completion contract is unsupported"))?;
        let assignment = wire
            .assignment
            .with_repository_spans_for_contract(
                wire.assignment_repository_spans.into_vec(),
                completion_contract,
                target_kind,
            )
            .map_err(de::Error::custom)?;
        let submission = wire
            .submission
            .map(|submission| {
                EffectSubmission::from_frozen_wire(submission, completion_contract, target_kind)
            })
            .transpose()
            .map_err(de::Error::custom)?;
        Self::from_completion_contract(assignment, submission, wire.basis_after, contract)
            .map_err(de::Error::custom)
    }
}

/// Exact role/effect owner still checked out by the lifecycle.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveLifecycleOwner {
    Role(RoleAttemptPath),
    Effect(EffectCheckout),
}

/// Canonical normalized authoritative lifecycle rows for one project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LifecycleProjection {
    project: ProjectPath,
    basis: LifecycleBasisState,
    role_attempts: Box<[RoleAttemptRecord]>,
    effects: Box<[EffectRecord]>,
    resolutions: Box<[FindingResolution]>,
}

impl LifecycleProjection {
    pub fn new(
        project: ProjectPath,
        basis: LifecycleBasisState,
        role_attempts: impl Into<Box<[RoleAttemptRecord]>>,
        effects: impl Into<Box<[EffectRecord]>>,
        resolutions: impl Into<Box<[FindingResolution]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let value = Self::from_parts(project, basis, role_attempts, effects, resolutions, limits)?;
        LifecycleState::from_projection_unchecked(&value)?.validate_history(limits)?;
        Ok(value)
    }

    pub(crate) fn from_storage_parts(
        project: ProjectPath,
        basis: LifecycleBasisState,
        role_attempts: impl Into<Box<[RoleAttemptRecord]>>,
        effects: impl Into<Box<[EffectRecord]>>,
        resolutions: impl Into<Box<[FindingResolution]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        Self::from_parts(project, basis, role_attempts, effects, resolutions, limits)
    }

    fn from_parts(
        project: ProjectPath,
        basis: LifecycleBasisState,
        role_attempts: impl Into<Box<[RoleAttemptRecord]>>,
        effects: impl Into<Box<[EffectRecord]>>,
        resolutions: impl Into<Box<[FindingResolution]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let role_attempts = role_attempts.into();
        let effects = effects.into();
        let resolutions = resolutions.into();
        if role_attempts
            .windows(2)
            .any(|pair| pair[0].assignment().attempt() >= pair[1].assignment().attempt())
            || role_attempts
                .iter()
                .any(|record| record.assignment().attempt().revision().path().project() != project)
        {
            return Err(corrupt(
                "lifecycle role records must be project-local, sorted, and unique",
            ));
        }
        if effects
            .windows(2)
            .any(|pair| pair[0].assignment().checkout() >= pair[1].assignment().checkout())
            || effects
                .iter()
                .any(|record| record.assignment().checkout().target().path().project() != project)
        {
            return Err(corrupt(
                "lifecycle effect records must be project-local, sorted, and unique",
            ));
        }
        if resolutions
            .windows(2)
            .any(|pair| pair[0].finding() >= pair[1].finding())
            || resolutions.iter().any(|resolution| {
                resolution.finding().review().revision().path().project() != project
            })
        {
            return Err(corrupt(
                "lifecycle resolutions must be project-local, sorted, and unique",
            ));
        }
        if role_attempts.len() + effects.len() + resolutions.len() > max_lifecycle_records(limits) {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Decode,
                "lifecycle history exceeds the persisted storage contract",
            ));
        }
        let value = Self {
            project,
            basis,
            role_attempts,
            effects,
            resolutions,
        };
        Ok(value)
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub const fn basis(&self) -> &LifecycleBasisState {
        &self.basis
    }

    #[must_use]
    pub fn role_attempts(&self) -> &[RoleAttemptRecord] {
        &self.role_attempts
    }

    #[must_use]
    pub fn effects(&self) -> &[EffectRecord] {
        &self.effects
    }

    #[must_use]
    pub fn resolutions(&self) -> &[FindingResolution] {
        &self.resolutions
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LifecycleProjectionWire {
    project: ProjectPath,
    basis: LifecycleBasisState,
    role_attempts: Box<[RoleAttemptRecord]>,
    effects: Box<[EffectRecord]>,
    resolutions: Box<[FindingResolution]>,
}

impl<'de> Deserialize<'de> for LifecycleProjection {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = LifecycleProjectionWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.basis,
            wire.role_attempts,
            wire.effects,
            wire.resolutions,
            &CoreLimits::intrinsic_decode(),
        )
        .map_err(de::Error::custom)
    }
}
