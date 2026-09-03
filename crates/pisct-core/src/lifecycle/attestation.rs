use std::num::NonZeroU32;

use serde::{Deserialize, Deserializer, Serialize, de};

use super::*;

const MAX_ATTESTATION_QUESTION_BYTES: usize = 512;

/// Stable logical guidance selected by an attestation contract.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum GuidanceId {
    Workflow,
    Versioning,
}

/// Host interaction capabilities required by the active workflow.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum HostCapabilityId {
    Role,
    Attestation,
}

/// Host capabilities required by every active completion contract.
pub const ACTIVE_HOST_CAPABILITY_IDS: &[HostCapabilityId] =
    &[HostCapabilityId::Role, HostCapabilityId::Attestation];

/// Logical guidance identities required by active attestation contracts.
pub const ACTIVE_GUIDANCE_IDS: &[GuidanceId] = &[GuidanceId::Workflow, GuidanceId::Versioning];

/// Positive revision of one immutable yes/no proposition.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct AttestationContractRevision(NonZeroU32);

impl AttestationContractRevision {
    pub const INITIAL: Self = Self(NonZeroU32::MIN);

    pub fn new(value: u32) -> Result<Self> {
        NonZeroU32::new(value).map_or_else(
            || {
                Err(invalid(
                    Phase::Normalize,
                    "attestation contract revision must be positive",
                ))
            },
            |value| Ok(Self(value)),
        )
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// Passive repository observation performed before accepting an attestation.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttestationObservationPolicy {
    None,
    RequireUnchanged,
    ReconcileDeclaredScopes,
}

/// Exact answer accepted by a yes/no attestation.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttestationAnswer {
    Yes,
    No,
}

/// Frozen question and passive-observation contract for one ready action.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AttestationPrompt {
    action: ActionKind,
    target: ActionTarget,
    guidance: GuidanceId,
    #[cfg_attr(
        feature = "json-schema",
        schemars(
            length(min = 1, max = 512),
            regex(pattern = r"^[^\u0000-\u001f\u007f]+\?$"),
        )
    )]
    question: Box<str>,
    contract_revision: AttestationContractRevision,
    observation_policy: AttestationObservationPolicy,
}

impl AttestationPrompt {
    pub(crate) fn new(
        action: ActionKind,
        target: ActionTarget,
        guidance: GuidanceId,
        question: impl Into<Box<str>>,
        contract_revision: AttestationContractRevision,
        observation_policy: AttestationObservationPolicy,
    ) -> Result<Self> {
        let question = question.into();
        if question.is_empty()
            || question.len() > MAX_ATTESTATION_QUESTION_BYTES
            || question.trim() != question.as_ref()
            || !question.ends_with('?')
            || question.chars().any(char::is_control)
        {
            return Err(invalid(
                Phase::Normalize,
                "attestation question must be one trimmed question of at most 512 UTF-8 bytes",
            ));
        }
        Ok(Self {
            action,
            target,
            guidance,
            question,
            contract_revision,
            observation_policy,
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
    pub const fn guidance(&self) -> GuidanceId {
        self.guidance
    }

    #[must_use]
    pub const fn question(&self) -> &str {
        &self.question
    }

    #[must_use]
    pub const fn contract_revision(&self) -> AttestationContractRevision {
        self.contract_revision
    }

    #[must_use]
    pub const fn observation_policy(&self) -> AttestationObservationPolicy {
        self.observation_policy
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttestationPromptWire {
    action: ActionKind,
    target: ActionTarget,
    guidance: GuidanceId,
    question: Box<str>,
    contract_revision: AttestationContractRevision,
    observation_policy: AttestationObservationPolicy,
}

impl<'de> Deserialize<'de> for AttestationPrompt {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = AttestationPromptWire::deserialize(deserializer)?;
        let value = Self::new(
            wire.action,
            wire.target,
            wire.guidance,
            wire.question,
            wire.contract_revision,
            wire.observation_policy,
        )
        .map_err(de::Error::custom)?;
        let definition = crate::workflow::action_spec(value.action())
            .and_then(|spec| spec.completion_contract().resolve())
            .and_then(|contract| contract.attestation())
            .ok_or_else(|| de::Error::custom("attestation prompt action is not current"))?;
        validate_target(
            crate::workflow::action_spec(value.action())
                .expect("the current definition was resolved above")
                .target(),
            value.target(),
        )
        .map_err(de::Error::custom)?;
        if definition
            .prompt(value.action(), value.target())
            .map_err(de::Error::custom)?
            != value
        {
            return Err(de::Error::custom("attestation prompt is not canonical"));
        }
        Ok(value)
    }
}

/// Immutable result of one accepted Boolean attestation.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AttestationReceipt {
    attested_at: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    contract_revision: AttestationContractRevision,
}

impl AttestationReceipt {
    pub(crate) fn new(
        attested_at: ProjectEpoch,
        action: ActionKind,
        target: ActionTarget,
        contract_revision: AttestationContractRevision,
    ) -> Self {
        Self {
            attested_at,
            action,
            target,
            contract_revision,
        }
    }

    #[must_use]
    pub const fn attested_at(&self) -> ProjectEpoch {
        self.attested_at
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttestationReceiptWire {
    attested_at: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    contract_revision: AttestationContractRevision,
}

impl<'de> Deserialize<'de> for AttestationReceipt {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = AttestationReceiptWire::deserialize(deserializer)?;
        let value = Self::new(
            wire.attested_at,
            wire.action,
            wire.target,
            wire.contract_revision,
        );
        let spec = crate::workflow::action_spec(value.action())
            .ok_or_else(|| de::Error::custom("attestation receipt action is not current"))?;
        validate_target(spec.target(), value.target()).map_err(de::Error::custom)?;
        let definition = spec
            .completion_contract()
            .resolve()
            .and_then(|contract| contract.attestation())
            .ok_or_else(|| de::Error::custom("attestation receipt action is not attested"))?;
        if definition.revision() != value.contract_revision() {
            return Err(de::Error::custom(
                "attestation receipt contract revision is not current",
            ));
        }
        Ok(value)
    }
}

/// Result of answering an exact ready attestation prompt.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum AttestationSubmitted {
    Accepted(AttestationReceipt),
    Pending(AttestationPrompt),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AttestationAssignment {
    prompt: AttestationPrompt,
    evidence: EvidencePackage,
    declared_scopes: Box<[GitScope]>,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

impl AttestationAssignment {
    pub(crate) fn new(
        prompt: AttestationPrompt,
        evidence: EvidencePackage,
        declared_scopes: Vec<GitScope>,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    ) -> Result<Self> {
        if !evidence
            .basis()
            .revisions()
            .contains(&prompt.target().revision())
        {
            return Err(corrupt(
                "attestation evidence omits its exact target revision",
            ));
        }
        let contract = completion_contract
            .resolve()
            .ok_or_else(|| corrupt("attestation assignment completion contract is unsupported"))?;
        let definition = contract
            .attestation()
            .ok_or_else(|| corrupt("attestation assignment names a non-attestation contract"))?;
        let declared_scopes = normalize_scopes(declared_scopes)?;
        let source = evidence
            .basis()
            .finalization_source()
            .unwrap_or_else(|| evidence.basis().implementation_source());
        source.subset(&declared_scopes).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Decode,
                "attestation scopes exceed its frozen source authority",
                error,
            )
        })?;
        if contract.target() != target_kind
            || definition.prompt(prompt.action(), prompt.target())? != prompt
        {
            return Err(corrupt(
                "attestation assignment contradicts its frozen provider",
            ));
        }
        Ok(Self {
            prompt,
            evidence,
            declared_scopes,
            completion_contract,
            target_kind,
        })
    }

    pub(crate) const fn prompt(&self) -> &AttestationPrompt {
        &self.prompt
    }

    pub(crate) const fn evidence(&self) -> &EvidencePackage {
        &self.evidence
    }

    pub(crate) const fn declared_scopes(&self) -> &[GitScope] {
        &self.declared_scopes
    }

    pub(crate) const fn completion_contract(&self) -> CompletionContractReference {
        self.completion_contract
    }

    pub(crate) const fn target_kind(&self) -> TargetKind {
        self.target_kind
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AttestationRecord {
    assignment: AttestationAssignment,
    receipt: AttestationReceipt,
    basis_after: Option<BasisObservation>,
}

impl AttestationRecord {
    pub(crate) fn new(
        assignment: AttestationAssignment,
        receipt: AttestationReceipt,
        basis_after: Option<BasisObservation>,
    ) -> Result<Self> {
        let prompt = assignment.prompt();
        if receipt.action() != prompt.action()
            || receipt.target() != prompt.target()
            || receipt.contract_revision() != prompt.contract_revision()
        {
            return Err(corrupt("attestation receipt contradicts its frozen prompt"));
        }
        let basis_is_canonical = match prompt.observation_policy() {
            AttestationObservationPolicy::None => basis_after.is_none(),
            AttestationObservationPolicy::RequireUnchanged
            | AttestationObservationPolicy::ReconcileDeclaredScopes => {
                matches!(basis_after, Some(BasisObservation::Known(_)))
            }
        };
        if !basis_is_canonical {
            return Err(corrupt(
                "attestation source observation contradicts its frozen policy",
            ));
        }
        Ok(Self {
            assignment,
            receipt,
            basis_after,
        })
    }

    pub(crate) const fn assignment(&self) -> &AttestationAssignment {
        &self.assignment
    }

    pub(crate) const fn receipt(&self) -> &AttestationReceipt {
        &self.receipt
    }

    pub(crate) const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
}
