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
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

/// Private-field payload identifying one exact external-effect prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct EffectPrerequisite {
    action: ActionKind,
    target: RevisionPath,
    checkout: EffectCheckout,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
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
            completion_contract: spec.completion_contract(),
            target_kind: spec.target(),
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
            || checkout.completion_contract() != Some(spec.completion_contract())
            || checkout.target_kind() != Some(spec.target())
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
            completion_contract: spec.completion_contract(),
            target_kind: spec.target(),
        }))
    }

    /// Reconstructs compatibility evidence from an already validated frozen
    /// execution. Unlike the public constructor, replay must not consult the
    /// binary's current action declaration.
    pub(in crate::lifecycle) fn from_role_assignment(assignment: &RoleAssignment) -> Result<Self> {
        if assignment.attempt().revision() != assignment.target().revision() {
            return Err(corrupt(
                "frozen role prerequisite owner contradicts its target",
            ));
        }
        Ok(Self::Role(RolePrerequisite {
            action: assignment.action(),
            target: assignment.target(),
            attempt: assignment.attempt(),
            completion_contract: assignment.completion_contract(),
            target_kind: assignment.target_kind(),
        }))
    }

    /// Reconstructs compatibility evidence from an already validated frozen
    /// execution without reinterpreting its action under the current binary.
    pub(in crate::lifecycle) fn from_effect_assignment(
        assignment: &EffectAssignment,
    ) -> Result<Self> {
        Ok(Self::Effect(EffectPrerequisite {
            action: assignment.action(),
            target: assignment.checkout().target(),
            checkout: assignment.checkout(),
            completion_contract: assignment.completion_contract(),
            target_kind: assignment.target_kind(),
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

    pub(crate) const fn completion_contract(self) -> CompletionContractReference {
        match self {
            Self::Role(value) => value.completion_contract,
            Self::Effect(value) => value.completion_contract,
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
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    },
    Effect {
        action: ActionKind,
        target: RevisionPath,
        checkout: EffectCheckout,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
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
                completion_contract,
                target_kind,
            } => {
                let contract = completion_contract.resolve().ok_or_else(|| {
                    de::Error::custom("role prerequisite completion contract is not registered")
                })?;
                if contract.executor().role() != Some(attempt.role())
                    || contract.target() != target_kind
                    || target.revision() != attempt.revision()
                {
                    return Err(de::Error::custom(
                        "role prerequisite owner contradicts its frozen contract",
                    ));
                }
                validate_target(target_kind, target).map_err(de::Error::custom)?;
                Ok(Self::Role(RolePrerequisite {
                    action,
                    target,
                    attempt,
                    completion_contract,
                    target_kind,
                }))
            }
            PrerequisiteEvidenceWire::Effect {
                action,
                target,
                checkout,
                completion_contract,
                target_kind,
            } => {
                let contract = completion_contract.resolve().ok_or_else(|| {
                    de::Error::custom("effect prerequisite completion contract is not registered")
                })?;
                if contract.executor() != crate::ExecutorKind::ExternalEffect
                    || contract.target() != target_kind
                    || checkout.action() != action
                    || checkout.target() != target
                    || checkout.completion_contract() != Some(completion_contract)
                    || checkout.target_kind() != Some(target_kind)
                {
                    return Err(de::Error::custom(
                        "effect prerequisite owner contradicts its frozen contract",
                    ));
                }
                validate_target(target_kind, ActionTarget::Revision(target))
                    .map_err(de::Error::custom)?;
                Ok(Self::Effect(EffectPrerequisite {
                    action,
                    target,
                    checkout,
                    completion_contract,
                    target_kind,
                }))
            }
        }
    }
}
