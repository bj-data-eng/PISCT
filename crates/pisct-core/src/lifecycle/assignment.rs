use super::*;

/// Frozen role assignment. The path alone never supplies the action contract.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleAssignment {
    attempt: RoleAttemptPath,
    action: ActionKind,
    target: ActionTarget,
    profile: RoleProfile,
    evidence: AssignmentEvidence,
    return_contract: ReturnContract,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

/// Transient machine-authorized assignment meaning before operational worker
/// spans are captured. It cannot be serialized or persisted; final checkout
/// reconstructs the strict public [`RoleAssignment`] with exact span bases.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparedRoleAssignment {
    pub(in crate::lifecycle) attempt: RoleAttemptPath,
    pub(in crate::lifecycle) action: ActionKind,
    pub(in crate::lifecycle) target: ActionTarget,
    pub(in crate::lifecycle) evidence: AssignmentEvidence,
}

impl PreparedRoleAssignment {
    #[must_use]
    pub(crate) const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub(crate) const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub(crate) const fn target(&self) -> ActionTarget {
        self.target
    }

    #[must_use]
    pub(crate) const fn evidence(&self) -> &AssignmentEvidence {
        &self.evidence
    }
}

/// Transient machine-authorized external effect before physical source spans
/// are captured. It cannot be serialized or persisted.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg(test)]
pub(crate) struct PreparedEffectAssignment {
    pub(in crate::lifecycle) checkout: EffectCheckout,
    pub(in crate::lifecycle) action: ActionKind,
    pub(in crate::lifecycle) evidence: EvidencePackage,
}

#[cfg(test)]
impl PreparedEffectAssignment {
    #[must_use]
    pub(crate) const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub(crate) const fn target(&self) -> RevisionPath {
        self.checkout.target()
    }

    #[must_use]
    pub(crate) const fn evidence(&self) -> &EvidencePackage {
        &self.evidence
    }
}

impl RoleAssignment {
    pub fn for_action(
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        evidence: AssignmentEvidence,
    ) -> Result<Self> {
        let spec = action_spec(action).ok_or_else(|| {
            invalid_transition(
                Phase::Attempt,
                "the requested action is not active in the compiled workflow",
            )
        })?;
        let role = spec.executor().role().ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "an external-effect action cannot be assigned to a role",
            )
        })?;
        let profile = RoleProfile::new(ProfileName::new(spec.profile().canonical_name())?, role);
        Self::new(attempt, action, target, profile, evidence)
    }

    pub fn new(
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        profile: RoleProfile,
        evidence: AssignmentEvidence,
    ) -> Result<Self> {
        Self::from_frozen(attempt, action, target, profile, evidence, true)
    }

    pub(in crate::lifecycle) fn from_frozen(
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        profile: RoleProfile,
        evidence: AssignmentEvidence,
        require_active: bool,
    ) -> Result<Self> {
        let Some(spec) = known_action_spec(action) else {
            return Err(invalid_transition(
                Phase::Attempt,
                "the requested action is not known to the compiled workflow",
            ));
        };
        if require_active && !spec.active() {
            return Err(invalid_transition(
                Phase::Attempt,
                "the requested action is not active in the compiled workflow",
            ));
        }
        Self::from_completion_contract(
            attempt,
            action,
            target,
            profile,
            evidence,
            spec.completion_contract(),
            spec.target(),
        )
    }

    pub(in crate::lifecycle) fn from_completion_contract(
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        profile: RoleProfile,
        evidence: AssignmentEvidence,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    ) -> Result<Self> {
        let contract = completion_contract.resolve().ok_or_else(|| {
            invalid_transition(
                Phase::Attempt,
                "role assignment completion contract is not registered",
            )
        })?;
        if contract.target() != target_kind {
            return Err(invalid(
                Phase::Normalize,
                "role assignment target kind contradicts its completion contract",
            ));
        }
        if attempt.revision() != target.revision() {
            return Err(invalid(
                Phase::Normalize,
                "a role attempt must target its exact frozen revision",
            ));
        }
        if attempt.role() != profile.role() || contract.executor().role() != Some(attempt.role()) {
            return Err(invalid(
                Phase::Normalize,
                "the role attempt, profile, and declared executor disagree",
            ));
        }
        if profile.name().as_str() != contract.profile().canonical_name() {
            return Err(invalid(
                Phase::Normalize,
                "the role profile does not match the compiled action profile",
            ));
        }
        validate_target(target_kind, target)?;
        let return_contract =
            ReturnContract::from_outcome(contract.outcome()).ok_or_else(|| {
                invalid(
                    Phase::Normalize,
                    "an external-effect action cannot be assigned to a role",
                )
            })?;
        match (contract.assignment_basis(), &evidence, target) {
            (
                AssignmentBasisMode::CandidatePackage,
                AssignmentEvidence::Candidate(evidence),
                ActionTarget::Candidate(candidate),
            ) if evidence.candidate() == candidate => {}
            (AssignmentBasisMode::Lifecycle, AssignmentEvidence::Lifecycle(package), _)
                if package.basis().revisions().contains(&target.revision())
                    && match target {
                        ActionTarget::Candidate(_) | ActionTarget::Finding(_) => false,
                        ActionTarget::Revision(_) => package.provenance().is_empty(),
                    } => {}
            (
                AssignmentBasisMode::SourceReview,
                AssignmentEvidence::SourceReview(evidence),
                ActionTarget::Finding(finding),
            ) if evidence.source().role_attempt() == Some(finding.review())
                && evidence.finding_reference() == finding => {}
            (AssignmentBasisMode::CandidatePackage, _, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "candidate-package action requires its exact candidate evidence",
                ));
            }
            (AssignmentBasisMode::Lifecycle, _, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "lifecycle assignment evidence must contain its exact target revision",
                ));
            }
            (AssignmentBasisMode::SourceReview, _, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "source-review action requires its exact frozen review evidence",
                ));
            }
        }
        if let AssignmentEvidence::Lifecycle(package) = &evidence {
            validate_repository_span_contract(
                package,
                contract.executor(),
                contract.basis_transition(),
            )?;
        }
        Ok(Self {
            attempt,
            action,
            target,
            profile,
            evidence,
            return_contract,
            completion_contract,
            target_kind,
        })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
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
    pub const fn profile(&self) -> &RoleProfile {
        &self.profile
    }

    #[must_use]
    pub const fn evidence(&self) -> &AssignmentEvidence {
        &self.evidence
    }

    #[must_use]
    pub const fn return_contract(&self) -> ReturnContract {
        self.return_contract
    }

    pub(crate) const fn completion_contract(&self) -> CompletionContractReference {
        self.completion_contract
    }

    pub(in crate::lifecycle) const fn target_kind(&self) -> TargetKind {
        self.target_kind
    }

    pub(crate) fn contract_is_current(&self) -> bool {
        known_action_spec(self.action).is_some_and(|spec| {
            spec.active()
                && spec.completion_contract() == self.completion_contract
                && spec.target() == self.target_kind
        })
    }

    /// Operational Git bases are stored in a private persistence sidecar and
    /// deliberately omitted from the public assignment wire.
    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanBasis] {
        match &self.evidence {
            AssignmentEvidence::Lifecycle(package) => package.repository_spans(),
            AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => &[],
        }
    }

    pub(in crate::lifecycle) fn with_repository_spans_for_contract(
        self,
        repository_spans: Vec<RepositorySpanBasis>,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    ) -> Result<Self> {
        let evidence = match self.evidence {
            AssignmentEvidence::Lifecycle(package) => {
                AssignmentEvidence::Lifecycle(package.with_repository_spans(repository_spans)?)
            }
            evidence @ (AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_))
                if repository_spans.is_empty() =>
            {
                evidence
            }
            AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => {
                return Err(invalid(
                    Phase::Normalize,
                    "only lifecycle assignments may carry operational repository spans",
                ));
            }
        };
        Self::from_completion_contract(
            self.attempt,
            self.action,
            self.target,
            self.profile,
            evidence,
            completion_contract,
            target_kind,
        )
    }
}

pub(in crate::lifecycle) fn validate_repository_span_contract(
    package: &EvidencePackage,
    executor: crate::ExecutorKind,
    transition: BasisTransitionPolicy,
) -> Result<()> {
    let owns_source = matches!(
        (executor, transition),
        (
            crate::ExecutorKind::Worker,
            BasisTransitionPolicy::ImplementationSource
        ) | (
            crate::ExecutorKind::ExternalEffect,
            BasisTransitionPolicy::ExternalSource
        )
    );
    if !owns_source {
        if !package.repository_spans().is_empty() {
            return Err(invalid(
                Phase::Normalize,
                "only a declared source-mutating assignment may carry physical span bases",
            ));
        }
        return Ok(());
    }
    let required = match transition {
        BasisTransitionPolicy::ImplementationSource => package.basis().implementation_source(),
        BasisTransitionPolicy::ExternalSource => package
            .basis()
            .finalization_source()
            .unwrap_or_else(|| package.basis().implementation_source()),
        BasisTransitionPolicy::ReadOnly => unreachable!("read-only was rejected above"),
    };
    if package.repository_spans().is_empty() {
        return Ok(());
    }
    let workspace = package.repository_spans()[0].repository().workspace();
    if package
        .repository_spans()
        .iter()
        .any(|span| span.repository().workspace() != workspace)
    {
        return Err(invalid(
            Phase::Normalize,
            "source-mutation span bases cannot cross workspace boundaries",
        ));
    }
    let combined = SourceBasis::new(
        package
            .repository_spans()
            .iter()
            .flat_map(|span| span.source_basis().revisions().iter().cloned())
            .collect(),
    )?;
    if !required.contains_scopes(&combined)
        || combined.revisions().iter().any(|revision| {
            required.revision_for(revision.scope()) != Some(revision.repository_revision())
        })
    {
        return Err(invalid(
            Phase::Normalize,
            "source-mutation span bases are not an exact subset of frozen logical authority",
        ));
    }
    Ok(())
}

pub(in crate::lifecycle) fn validate_exact_assignment_spans(
    context: &LifecycleContext,
    target: RevisionPath,
    action: ActionKind,
    package: Option<&EvidencePackage>,
    spans: &[RepositorySpanBasis],
) -> Result<()> {
    let spec = known_action_spec(action)
        .ok_or_else(|| invalid_transition(Phase::Derive, "assignment action is not declared"))?;
    validate_exact_assignment_spans_for_contract(
        context,
        target,
        package,
        spans,
        spec.completion_contract().resolve().ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "assignment completion contract is not registered",
            )
        })?,
    )
}

pub(in crate::lifecycle) fn validate_exact_assignment_spans_for_contract(
    context: &LifecycleContext,
    target: RevisionPath,
    package: Option<&EvidencePackage>,
    spans: &[RepositorySpanBasis],
    contract: CompletionContract,
) -> Result<()> {
    let owns_source = matches!(
        (contract.executor(), contract.basis_transition()),
        (
            crate::ExecutorKind::Worker,
            BasisTransitionPolicy::ImplementationSource
        ) | (
            crate::ExecutorKind::ExternalEffect,
            BasisTransitionPolicy::ExternalSource
        )
    );
    if !owns_source {
        return if spans.is_empty() {
            Ok(())
        } else {
            Err(invalid(
                Phase::Normalize,
                "read-only assignment cannot carry repository span bases",
            ))
        };
    }
    let package = package.ok_or_else(|| {
        invalid(
            Phase::Normalize,
            "source-mutating assignment requires lifecycle evidence",
        )
    })?;
    let target_scopes = context.git_scopes_for(target.path()).ok_or_else(|| {
        invalid_transition(Phase::Derive, "target authored Git scopes are unavailable")
    })?;
    let source = match contract.basis_transition() {
        BasisTransitionPolicy::ImplementationSource => package.basis().implementation_source(),
        BasisTransitionPolicy::ExternalSource => package
            .basis()
            .finalization_source()
            .unwrap_or_else(|| package.basis().implementation_source()),
        BasisTransitionPolicy::ReadOnly => unreachable!("read-only was rejected above"),
    };
    let expected = source.subset(target_scopes).map_err(|_| {
        invalid_transition(
            Phase::Derive,
            "target source authority is incomplete for its authored Git scopes",
        )
    })?;
    let actual = SourceBasis::new(
        spans
            .iter()
            .flat_map(|span| span.source_basis().revisions().iter().cloned())
            .collect(),
    )?;
    if actual != expected {
        return Err(invalid(
            Phase::Normalize,
            "physical span bases must exactly cover only the target's authored Git scopes",
        ));
    }
    Ok(())
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleAssignmentWire {
    attempt: RoleAttemptPath,
    action: ActionKind,
    target: ActionTarget,
    profile: RoleProfile,
    evidence: AssignmentEvidence,
    return_contract: ReturnContract,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(RoleAssignment, RoleAssignmentWire, "RoleAssignment");

impl<'de> Deserialize<'de> for RoleAssignment {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RoleAssignmentWire::deserialize(deserializer)?;
        let value = Self::from_completion_contract(
            wire.attempt,
            wire.action,
            wire.target,
            wire.profile,
            wire.evidence,
            wire.completion_contract,
            wire.target_kind,
        )
        .map_err(de::Error::custom)?;
        if value.return_contract != wire.return_contract {
            return Err(de::Error::custom("noncanonical role return contract"));
        }
        Ok(value)
    }
}
