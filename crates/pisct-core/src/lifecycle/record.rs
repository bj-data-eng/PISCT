use super::context::{validate_effect_observation, validate_terminal_observation};
use super::*;

/// One persisted role assignment and its optional immutable terminal return.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleAttemptRecordWire {
    assignment: RoleAssignment,
    submission: Option<RoleSubmission>,
    basis_after: Option<BasisObservation>,
}

impl<'de> Deserialize<'de> for RoleAttemptRecord {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RoleAttemptRecordWire::deserialize(deserializer)?;
        Self::new(wire.assignment, wire.submission, wire.basis_after).map_err(de::Error::custom)
    }
}

/// One persisted effect checkout and its optional immutable terminal return.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EffectRecord {
    assignment: EffectAssignment,
    submission: Option<EffectSubmission>,
    basis_after: Option<BasisObservation>,
}

impl EffectRecord {
    pub fn new(
        assignment: EffectAssignment,
        submission: Option<EffectSubmission>,
        basis_after: Option<BasisObservation>,
    ) -> Result<Self> {
        if submission
            .as_ref()
            .is_some_and(|submission| submission.outcome().checkout() != assignment.checkout())
        {
            return Err(invalid(
                Phase::Normalize,
                "an effect submission belongs to a different checkout",
            ));
        }
        validate_effect_observation(&assignment, submission.as_ref(), basis_after.as_ref())?;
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectRecordWire {
    assignment: EffectAssignment,
    submission: Option<EffectSubmission>,
    basis_after: Option<BasisObservation>,
}

impl<'de> Deserialize<'de> for EffectRecord {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EffectRecordWire::deserialize(deserializer)?;
        Self::new(wire.assignment, wire.submission, wire.basis_after).map_err(de::Error::custom)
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
        LifecycleState::from_projection_unchecked(&value)?.validate_history(limits)?;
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
