use serde_json::Value;

use super::{
    generated_lifecycle_model::{AuthorityMode, FrozenSeed, TemplateFamily},
    generated_lifecycle_receipt_projection::{
        ReceiptObservationProjection, ReceiptObservationSemantic,
    },
    generated_lifecycle_templates::CapabilityCell,
    scenario_normalization::normalize_public_value,
    scenario_observation::{ClosedLifecycleObservation, PreparedLifecycleReceiptIntent},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExecutedLifecycleReceipt {
    observation: ReceiptObservationProjection,
    diagnostics: ReceiptDiagnostics,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReceiptDiagnostics {
    seed: String,
    ordinal: usize,
    family: String,
    case: String,
    step: String,
    label: Option<String>,
}

impl ExecutedLifecycleReceipt {
    fn from_closed_evidence(
        observation: ReceiptObservationProjection,
        diagnostics: ReceiptDiagnostics,
    ) -> Self {
        Self {
            observation,
            diagnostics,
        }
    }

    pub(super) const fn observation_projection(&self) -> &ReceiptObservationProjection {
        &self.observation
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GeneratedReceiptSelection {
    diagnostics: ReceiptDiagnostics,
    expected_client: String,
    expected_tool: String,
    expected_target: Value,
    call_step: String,
    readback_step: String,
    state_observer_client: String,
}

impl GeneratedReceiptSelection {
    pub(super) fn for_capability(
        seed: FrozenSeed,
        ordinal: usize,
        family: TemplateFamily,
        case: &str,
        capability: &CapabilityCell,
    ) -> Self {
        Self {
            diagnostics: ReceiptDiagnostics {
                seed: seed.as_str().to_owned(),
                ordinal,
                family: family.as_str().to_owned(),
                case: case.to_owned(),
                step: capability.call_id().to_owned(),
                label: None,
            },
            expected_client: capability.client().id().to_owned(),
            expected_tool: capability.operation().tool().to_owned(),
            expected_target: Value::String(capability.path().to_owned()),
            call_step: capability.call_id().to_owned(),
            readback_step: capability.readback_id().to_owned(),
            state_observer_client: if capability.authority_mode() == AuthorityMode::WrongWorkspace {
                "owner".to_owned()
            } else {
                capability.client().id().to_owned()
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReceiptCaptureError {
    ExecutionNotObserved,
    MissingPreparedIntent,
    RawResultDivergence,
    MissingReadback,
    ReadbackDivergence,
    PendingOracleExpectation,
    AssertionClosureFailed,
    CaptureClosureFailed,
    WorkspaceDivergence,
    TargetDivergence,
    PublicPreStateDivergence,
    GeneratorAuthoredFingerprint,
    SelectionDivergence,
}

#[derive(Debug, Clone)]
pub(super) struct ReceiptEvidence {
    diagnostics: ReceiptDiagnostics,
    actual_tool: String,
    normalized_request_arguments: Value,
    expected_workspace: String,
    client_workspace: String,
    expected_target: Value,
    target: Value,
    normalized_public_pre_state: Value,
    prepared_intent: Option<PreparedLifecycleReceiptIntent>,
    execution_observed: bool,
    raw_result: Value,
    raw_result_compared: bool,
    normalized_public_post_state: Value,
    explicit_readback: Option<Value>,
    oracle_closure: Option<ClosedLifecycleObservation>,
    assertions_closed: bool,
    captures_closed: bool,
    generator_fingerprint_present: bool,
}

fn finalize_evidence(
    evidence: ReceiptEvidence,
) -> Result<ExecutedLifecycleReceipt, ReceiptCaptureError> {
    if !evidence.execution_observed {
        return Err(ReceiptCaptureError::ExecutionNotObserved);
    }
    let prepared = evidence
        .prepared_intent
        .ok_or(ReceiptCaptureError::MissingPreparedIntent)?;
    if !evidence.raw_result_compared {
        return Err(ReceiptCaptureError::RawResultDivergence);
    }
    let explicit_readback = evidence
        .explicit_readback
        .ok_or(ReceiptCaptureError::MissingReadback)?;
    let normalized_readback = normalize_public_value(&explicit_readback);
    if normalize_public_value(&evidence.normalized_public_post_state) != normalized_readback {
        return Err(ReceiptCaptureError::ReadbackDivergence);
    }
    let oracle = evidence
        .oracle_closure
        .ok_or(ReceiptCaptureError::PendingOracleExpectation)?;
    if !oracle.pending_expectation_closed() {
        return Err(ReceiptCaptureError::PendingOracleExpectation);
    }
    if !evidence.assertions_closed {
        return Err(ReceiptCaptureError::AssertionClosureFailed);
    }
    if !evidence.captures_closed {
        return Err(ReceiptCaptureError::CaptureClosureFailed);
    }
    if evidence.expected_workspace != evidence.client_workspace {
        return Err(ReceiptCaptureError::WorkspaceDivergence);
    }
    if evidence.expected_target != evidence.target {
        return Err(ReceiptCaptureError::TargetDivergence);
    }
    if evidence.generator_fingerprint_present {
        return Err(ReceiptCaptureError::GeneratorAuthoredFingerprint);
    }
    if prepared.step() != evidence.diagnostics.step
        || prepared.tool() != evidence.actual_tool
        || prepared.arguments() != &evidence.normalized_request_arguments
    {
        return Err(ReceiptCaptureError::SelectionDivergence);
    }
    let oracle_public_pre_state = prepared.oracle_public_pre_state().clone();
    if normalize_public_value(&evidence.normalized_public_pre_state) != oracle_public_pre_state {
        return Err(ReceiptCaptureError::PublicPreStateDivergence);
    }
    Ok(ExecutedLifecycleReceipt::from_closed_evidence(
        ReceiptObservationProjection::from_closed_evidence(
            ReceiptObservationSemantic {
                actual_tool: evidence.actual_tool,
                normalized_request_arguments: evidence.normalized_request_arguments,
                client_workspace: evidence.client_workspace,
                target: evidence.target,
                normalized_public_pre_state: normalize_public_value(
                    &evidence.normalized_public_pre_state,
                ),
                revision_before: prepared.oracle_revision_before(),
                normalized_raw_result: normalize_public_value(&evidence.raw_result),
                normalized_public_post_state: normalize_public_value(&explicit_readback),
                transition_evidence: oracle.transition().clone(),
                closed_assignment_ledger: oracle.closed_assignment_ledger().clone(),
                pending_expectation_closed: true,
            },
            oracle_public_pre_state,
        ),
        evidence.diagnostics,
    ))
}

#[derive(Debug)]
pub(super) struct GeneratedReceiptCapture {
    selection: GeneratedReceiptSelection,
    pending: Option<ReceiptEvidence>,
    receipts: Vec<ExecutedLifecycleReceipt>,
}

impl GeneratedReceiptCapture {
    pub(super) fn new(selection: GeneratedReceiptSelection) -> Self {
        Self {
            selection,
            pending: None,
            receipts: Vec::new(),
        }
    }

    pub(super) fn is_target_step(&self, step: &str) -> bool {
        step == self.selection.call_step
    }

    pub(super) fn state_observer_client(&self, step: &str) -> Option<&str> {
        self.is_target_step(step)
            .then_some(self.selection.state_observer_client.as_str())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the runner supplies each authoritative prepared execution input separately"
    )]
    pub(super) fn prepare_target(
        &mut self,
        step: &str,
        client: &str,
        tool: &str,
        arguments: &Value,
        client_workspace: &str,
        target: &Value,
        public_pre_state: &Value,
        prepared_intent: Option<PreparedLifecycleReceiptIntent>,
    ) -> Result<(), ReceiptCaptureError> {
        if step != self.selection.call_step {
            return Ok(());
        }
        if client != self.selection.expected_client || tool != self.selection.expected_tool {
            return Err(ReceiptCaptureError::SelectionDivergence);
        }
        if target != &self.selection.expected_target {
            return Err(ReceiptCaptureError::TargetDivergence);
        }
        self.pending = Some(ReceiptEvidence {
            diagnostics: self.selection.diagnostics.clone(),
            actual_tool: tool.to_owned(),
            normalized_request_arguments: normalize_public_value(arguments),
            expected_workspace: client_workspace.to_owned(),
            client_workspace: client_workspace.to_owned(),
            expected_target: self.selection.expected_target.clone(),
            target: target.clone(),
            normalized_public_pre_state: public_pre_state.clone(),
            prepared_intent,
            execution_observed: false,
            raw_result: Value::Null,
            raw_result_compared: false,
            normalized_public_post_state: Value::Null,
            explicit_readback: None,
            oracle_closure: None,
            assertions_closed: false,
            captures_closed: false,
            generator_fingerprint_present: false,
        });
        Ok(())
    }

    pub(super) fn close_target(
        &mut self,
        step: &str,
        raw_result: &Value,
        public_post_state: Option<&Value>,
        oracle_closure: Option<ClosedLifecycleObservation>,
    ) -> Result<(), ReceiptCaptureError> {
        if step != self.selection.call_step {
            return Ok(());
        }
        let pending = self
            .pending
            .as_mut()
            .ok_or(ReceiptCaptureError::MissingPreparedIntent)?;
        pending.execution_observed = true;
        pending.raw_result = raw_result.clone();
        pending.raw_result_compared = oracle_closure
            .as_ref()
            .is_some_and(ClosedLifecycleObservation::raw_result_compared);
        pending.normalized_public_post_state = public_post_state.cloned().unwrap_or(Value::Null);
        pending.oracle_closure = oracle_closure;
        pending.assertions_closed = true;
        pending.captures_closed = true;
        Ok(())
    }

    pub(super) fn close_explicit_readback(
        &mut self,
        step: &str,
        observed: &Value,
    ) -> Result<(), ReceiptCaptureError> {
        if step != self.selection.readback_step {
            return Ok(());
        }
        let mut evidence = self
            .pending
            .take()
            .ok_or(ReceiptCaptureError::MissingPreparedIntent)?;
        evidence.explicit_readback = Some(observed.clone());
        evidence.normalized_public_post_state = observed.clone();
        if let Some(closure) = evidence.oracle_closure.as_mut() {
            closure.bind_explicit_readback(observed);
        }
        self.receipts.push(finalize_evidence(evidence)?);
        Ok(())
    }

    pub(super) fn finish(self) -> Result<Vec<ExecutedLifecycleReceipt>, ReceiptCaptureError> {
        if self.pending.is_some() || self.receipts.len() != 1 {
            return Err(ReceiptCaptureError::MissingReadback);
        }
        Ok(self.receipts)
    }
}

pub(super) fn request_target(arguments: &Value) -> Value {
    arguments
        .get("path")
        .or_else(|| arguments.pointer("/command/path"))
        .or_else(|| arguments.pointer("/correction/path"))
        .cloned()
        .unwrap_or(Value::Null)
}
