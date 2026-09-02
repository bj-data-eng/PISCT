use super::*;

/// Exact accepted prerequisite outcome frozen into a later assignment.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrerequisiteEvidence {
    Role(RolePrerequisite),
    Effect(EffectPrerequisite),
}

/// Private-field payload identifying one exact role prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct RolePrerequisite {
    action: ActionKind,
    target: ActionTarget,
    attempt: RoleAttemptPath,
}

/// Private-field payload identifying one exact external-effect prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct EffectPrerequisite {
    action: ActionKind,
    target: RevisionPath,
    checkout: EffectCheckout,
}

impl PrerequisiteEvidence {
    pub fn planning_review(
        candidate: CandidateReference,
        attempt: RoleAttemptPath,
    ) -> Result<Self> {
        Self::role(
            candidate_package_action(),
            ActionTarget::Candidate(candidate),
            attempt,
        )
    }

    pub fn role(
        action: ActionKind,
        target: ActionTarget,
        attempt: RoleAttemptPath,
    ) -> Result<Self> {
        let Some(spec) = known_action_spec(action) else {
            return Err(invalid(
                Phase::Normalize,
                "prerequisite action is not declared",
            ));
        };
        if spec.executor().role().is_none() || target.revision() != attempt.revision() {
            return Err(invalid(
                Phase::Normalize,
                "role prerequisite owner contradicts its action target",
            ));
        }
        validate_target(spec.target(), target)?;
        Ok(Self::Role(RolePrerequisite {
            action,
            target,
            attempt,
        }))
    }

    pub fn effect(
        action: ActionKind,
        target: RevisionPath,
        checkout: EffectCheckout,
    ) -> Result<Self> {
        let Some(spec) = known_action_spec(action) else {
            return Err(invalid(
                Phase::Normalize,
                "prerequisite action is not declared",
            ));
        };
        if spec.executor() != crate::ExecutorKind::ExternalEffect
            || checkout.action() != action
            || checkout.target() != target
        {
            return Err(invalid(
                Phase::Normalize,
                "effect prerequisite owner contradicts its action target",
            ));
        }
        Ok(Self::Effect(EffectPrerequisite {
            action,
            target,
            checkout,
        }))
    }

    #[must_use]
    pub const fn action(self) -> ActionKind {
        match self {
            Self::Role(value) => value.action,
            Self::Effect(value) => value.action,
        }
    }

    #[must_use]
    pub const fn target(self) -> ActionTarget {
        match self {
            Self::Role(value) => value.target,
            Self::Effect(value) => ActionTarget::Revision(value.target),
        }
    }

    #[must_use]
    pub const fn role_attempt(self) -> Option<RoleAttemptPath> {
        match self {
            Self::Role(value) => Some(value.attempt),
            Self::Effect(_) => None,
        }
    }

    #[must_use]
    pub const fn effect_checkout(self) -> Option<EffectCheckout> {
        match self {
            Self::Role(_) => None,
            Self::Effect(value) => Some(value.checkout),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum PrerequisiteEvidenceWire {
    Role {
        action: ActionKind,
        target: ActionTarget,
        attempt: RoleAttemptPath,
    },
    Effect {
        action: ActionKind,
        target: RevisionPath,
        checkout: EffectCheckout,
    },
}

impl<'de> Deserialize<'de> for PrerequisiteEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match PrerequisiteEvidenceWire::deserialize(deserializer)? {
            PrerequisiteEvidenceWire::Role {
                action,
                target,
                attempt,
            } => Self::role(action, target, attempt),
            PrerequisiteEvidenceWire::Effect {
                action,
                target,
                checkout,
            } => Self::effect(action, target, checkout),
        }
        .map_err(de::Error::custom)
    }
}
