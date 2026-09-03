use super::*;

/// Exact accepted prerequisite outcome frozen into a later assignment.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(rename_all = "snake_case")]
pub enum PrerequisiteEvidence {
    Role(RolePrerequisite),
    Effect(EffectPrerequisite),
    Attestation(AttestationPrerequisite),
}

/// Private-field payload identifying one exact role prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RolePrerequisite {
    action: ActionKind,
    target: ActionTarget,
    attempt: RoleAttemptPath,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

/// Private-field payload identifying one exact external-effect prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct EffectPrerequisite {
    action: ActionKind,
    target: RevisionPath,
    checkout: EffectCheckout,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

/// Private-field payload identifying one exact attestation prerequisite.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct AttestationPrerequisite {
    action: ActionKind,
    target: ActionTarget,
    completion: CompletionReference,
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

    /// Reconstructs evidence for one accepted atomic attestation.
    pub(in crate::lifecycle) fn from_attestation_assignment(
        assignment: &AttestationAssignment,
        completion: CompletionReference,
        completion_contract: CompletionContractReference,
    ) -> Result<Self> {
        let prompt = assignment.prompt();
        if completion.execution().project().project() != prompt.target().project() {
            return Err(corrupt(
                "attestation prerequisite completion crosses project boundaries",
            ));
        }
        let resolved = completion_contract.resolve().ok_or_else(|| {
            corrupt("attestation prerequisite completion contract is not registered")
        })?;
        let Some(definition) = resolved.attestation() else {
            return Err(corrupt(
                "attestation prerequisite contract is not an attestation provider",
            ));
        };
        if definition.prompt(prompt.action(), prompt.target())? != *prompt {
            return Err(corrupt(
                "attestation prerequisite contradicts its completion contract",
            ));
        }
        Ok(Self::Attestation(AttestationPrerequisite {
            action: prompt.action(),
            target: prompt.target(),
            completion,
            completion_contract,
            target_kind: resolved.target(),
        }))
    }

    #[must_use]
    pub const fn action(&self) -> ActionKind {
        match self {
            Self::Role(value) => value.action,
            Self::Effect(value) => value.action,
            Self::Attestation(value) => value.action,
        }
    }

    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        match self {
            Self::Role(value) => value.target,
            Self::Effect(value) => ActionTarget::Revision(value.target),
            Self::Attestation(value) => value.target,
        }
    }

    #[must_use]
    pub const fn role_attempt(&self) -> Option<RoleAttemptPath> {
        match self {
            Self::Role(value) => Some(value.attempt),
            Self::Effect(_) | Self::Attestation(_) => None,
        }
    }

    #[must_use]
    pub(crate) const fn effect_checkout(&self) -> Option<EffectCheckout> {
        match self {
            Self::Role(_) => None,
            Self::Effect(value) => Some(value.checkout),
            Self::Attestation(_) => None,
        }
    }

    pub(crate) const fn completion_contract(&self) -> CompletionContractReference {
        match self {
            Self::Role(value) => value.completion_contract,
            Self::Effect(value) => value.completion_contract,
            Self::Attestation(value) => value.completion_contract,
        }
    }

    pub(crate) fn completion_reference(&self) -> Option<&CompletionReference> {
        match self {
            Self::Attestation(value) => Some(&value.completion),
            Self::Role(_) | Self::Effect(_) => None,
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
    Attestation {
        action: ActionKind,
        target: ActionTarget,
        completion: CompletionReference,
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
            PrerequisiteEvidenceWire::Attestation {
                action,
                target,
                completion,
                completion_contract,
                target_kind,
            } => {
                let contract = completion_contract.resolve().ok_or_else(|| {
                    de::Error::custom(
                        "attestation prerequisite completion contract is not registered",
                    )
                })?;
                if contract.attestation().is_none()
                    || contract.target() != target_kind
                    || completion.execution().project().project() != target.project()
                {
                    return Err(de::Error::custom(
                        "attestation prerequisite contradicts its frozen contract",
                    ));
                }
                validate_target(target_kind, target).map_err(de::Error::custom)?;
                Ok(Self::Attestation(AttestationPrerequisite {
                    action,
                    target,
                    completion,
                    completion_contract,
                    target_kind,
                }))
            }
        }
    }
}
