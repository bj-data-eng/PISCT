use super::*;

/// Why a currently declared action is not available.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleBlocker {
    MissingPrerequisite,
    MissingLifecycleBasis,
    StaleEvidence,
    LiveAttempt,
    AcceptedTerminal,
    UnresolvedFinding,
    UnresolvedArchitecturalEscalation,
    SparseDescendants,
    ActionRemoved,
}

/// Derived authority for one concrete action instance.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ActionAuthority {
    action: ActionKind,
    target: ActionTarget,
    executor: crate::ExecutorKind,
    verification: VerificationProfile,
    blockers: Box<[LifecycleBlocker]>,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
    attestation: Option<AttestationPrompt>,
}

impl ActionAuthority {
    pub(in crate::lifecycle) fn new(
        action: ActionKind,
        target: ActionTarget,
        executor: crate::ExecutorKind,
        verification: VerificationProfile,
        blockers: impl Into<Box<[LifecycleBlocker]>>,
    ) -> Result<Self> {
        let spec = known_action_spec(action).ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "derived authority references an unknown action",
            )
        })?;
        Self::from_completion_contract(
            action,
            target,
            executor,
            verification,
            blockers,
            spec.completion_contract(),
            spec.target(),
            false,
        )
    }

    pub(in crate::lifecycle) fn return_only(
        action: ActionKind,
        target: ActionTarget,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    ) -> Result<Self> {
        let contract = completion_contract.resolve().ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "return-only authority completion contract is not registered",
            )
        })?;
        Self::from_completion_contract(
            action,
            target,
            contract.executor(),
            contract.verification(),
            vec![LifecycleBlocker::ActionRemoved],
            completion_contract,
            target_kind,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn from_completion_contract(
        action: ActionKind,
        target: ActionTarget,
        executor: crate::ExecutorKind,
        verification: VerificationProfile,
        blockers: impl Into<Box<[LifecycleBlocker]>>,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
        require_return_only: bool,
    ) -> Result<Self> {
        let contract = completion_contract.resolve().ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "derived authority completion contract is not registered",
            )
        })?;
        if contract.target() != target_kind {
            return Err(invalid(
                Phase::Derive,
                "derived authority target kind contradicts its completion contract",
            ));
        }
        validate_target(target_kind, target)?;
        if executor != contract.executor() || verification != contract.verification() {
            return Err(invalid(
                Phase::Derive,
                "derived authority contradicts its frozen completion contract",
            ));
        }
        let blockers = blockers.into();
        if blockers.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Derive,
                "derived authority blockers must be strictly sorted and unique",
            ));
        }
        let reports_removed = blockers.contains(&LifecycleBlocker::ActionRemoved);
        let exact_return_only = blockers.as_ref() == [LifecycleBlocker::ActionRemoved];
        let current_active = action_spec(action).is_some_and(|spec| {
            spec.completion_contract() == completion_contract && spec.target() == target_kind
        });
        if (require_return_only && (!exact_return_only || current_active))
            || (!require_return_only && (reports_removed || !current_active))
        {
            return Err(invalid(
                Phase::Derive,
                "derived authority has a noncanonical removed-action disposition",
            ));
        }
        let attestation = if require_return_only || !blockers.is_empty() {
            None
        } else {
            contract
                .attestation()
                .map(|definition| definition.prompt(action, target))
                .transpose()?
        };
        Ok(Self {
            action,
            target,
            executor,
            verification,
            blockers,
            completion_contract,
            target_kind,
            attestation,
        })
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
    #[cfg(test)]
    pub(crate) const fn executor(&self) -> crate::ExecutorKind {
        self.executor
    }

    #[must_use]
    pub fn blockers(&self) -> &[LifecycleBlocker] {
        &self.blockers
    }

    #[must_use]
    pub const fn is_ready(&self) -> bool {
        self.blockers.is_empty()
    }

    /// Exact yes/no interaction when this action uses attestation completion.
    #[must_use]
    pub const fn attestation_prompt(&self) -> Option<&AttestationPrompt> {
        self.attestation.as_ref()
    }

    /// Host capability required to service this active authority.
    #[must_use]
    pub fn host_capability(&self) -> Option<HostCapabilityId> {
        self.completion_contract
            .resolve()
            .and_then(|contract| contract.host_capability())
    }

    pub(crate) fn canonical_sort_key(&self) -> (u16, ActionTarget) {
        (
            action_precedence_in(declaration_specs(), self.action),
            self.target,
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionAuthorityWire {
    action: ActionKind,
    target: ActionTarget,
    executor: crate::ExecutorKind,
    verification: VerificationProfile,
    blockers: Box<[LifecycleBlocker]>,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
    attestation: Option<AttestationPrompt>,
}

impl<'de> Deserialize<'de> for ActionAuthority {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ActionAuthorityWire::deserialize(deserializer)?;
        let require_return_only = wire.blockers.contains(&LifecycleBlocker::ActionRemoved);
        let value = Self::from_completion_contract(
            wire.action,
            wire.target,
            wire.executor,
            wire.verification,
            wire.blockers,
            wire.completion_contract,
            wire.target_kind,
            require_return_only,
        )
        .map_err(de::Error::custom)?;
        if value.attestation != wire.attestation {
            return Err(de::Error::custom(
                "derived authority attestation prompt is not canonical",
            ));
        }
        Ok(value)
    }
}
