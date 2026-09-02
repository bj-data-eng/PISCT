use super::*;

/// Why a currently declared action is not available.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleBlocker {
    MissingPrerequisite,
    StaleEvidence,
    LiveAttempt,
    AcceptedTerminal,
    UnresolvedFinding,
    UnresolvedArchitecturalEscalation,
    SparseDescendants,
    ActionRemoved,
}

/// Derived authority for one concrete action instance.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ActionAuthority {
    action: ActionKind,
    target: ActionTarget,
    executor: crate::ExecutorKind,
    verification: VerificationProfile,
    blockers: Box<[LifecycleBlocker]>,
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
        validate_target(spec.target(), target)?;
        if executor != spec.executor() || verification != spec.verification() {
            return Err(invalid(
                Phase::Derive,
                "derived authority contradicts the compiled action contract",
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
        if reports_removed == spec.active() {
            return Err(invalid(
                Phase::Derive,
                "derived authority has a noncanonical removed-action disposition",
            ));
        }
        Ok(Self {
            action,
            target,
            executor,
            verification,
            blockers,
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
    pub const fn executor(&self) -> crate::ExecutorKind {
        self.executor
    }

    #[must_use]
    pub const fn verification(&self) -> VerificationProfile {
        self.verification
    }

    #[must_use]
    pub fn blockers(&self) -> &[LifecycleBlocker] {
        &self.blockers
    }

    #[must_use]
    pub const fn is_ready(&self) -> bool {
        self.blockers.is_empty()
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
}

impl<'de> Deserialize<'de> for ActionAuthority {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ActionAuthorityWire::deserialize(deserializer)?;
        Self::new(
            wire.action,
            wire.target,
            wire.executor,
            wire.verification,
            wire.blockers,
        )
        .map_err(de::Error::custom)
    }
}
