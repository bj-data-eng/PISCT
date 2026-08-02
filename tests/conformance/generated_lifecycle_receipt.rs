use serde_json::{Value, json};

use super::{
    generated_lifecycle_model::{AuthorityMode, FrozenSeed, TemplateFamily},
    generated_lifecycle_templates::CapabilityCell,
    scenario_normalization::normalize_public_value,
    scenario_observation::{ClosedLifecycleObservation, PreparedLifecycleReceiptIntent},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExecutedLifecycleReceipt {
    semantic: ReceiptSemanticProjection,
    diagnostics: ReceiptDiagnostics,
    oracle_public_pre_state: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedRawResult(Value);

impl NormalizedRawResult {
    fn new(value: &Value) -> Self {
        Self(normalize_public_value(value))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedReadbackProjection(Value);

impl NormalizedReadbackProjection {
    fn new(value: &Value) -> Self {
        Self(normalize_public_value(value))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReceiptSemanticProjection {
    actual_tool: String,
    normalized_request_arguments: Value,
    client_workspace: String,
    target: Value,
    normalized_public_pre_state: Value,
    oracle_revision_before: u64,
    raw_result: NormalizedRawResult,
    normalized_public_post_state: NormalizedReadbackProjection,
    oracle_transition: Value,
    closed_assignment_ledger: Value,
    pending_expectation_closed: bool,
}

impl ReceiptSemanticProjection {
    fn value(&self) -> Value {
        json!({
            "actual_tool": self.actual_tool,
            "normalized_request_arguments": self.normalized_request_arguments,
            "client_workspace": self.client_workspace,
            "target": self.target,
            "normalized_public_pre_state": self.normalized_public_pre_state,
            "oracle_revision_before": self.oracle_revision_before,
            "raw_result": self.raw_result.0,
            "normalized_public_post_state": self.normalized_public_post_state.0,
            "oracle_transition": self.oracle_transition,
            "closed_assignment_ledger": self.closed_assignment_ledger,
            "pending_expectation_closed": self.pending_expectation_closed,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReceiptDiagnostics {
    seed: String,
    ordinal: usize,
    family: String,
    case: String,
    step: String,
    label: Option<String>,
    expected_fingerprint: Option<String>,
}

impl ReceiptDiagnostics {
    fn value(&self) -> Value {
        json!({
            "seed": self.seed,
            "ordinal": self.ordinal,
            "family": self.family,
            "case": self.case,
            "step": self.step,
            "label": self.label,
            "expected_fingerprint": self.expected_fingerprint,
        })
    }
}

impl ExecutedLifecycleReceipt {
    fn from_closed_evidence(
        semantic: ReceiptSemanticProjection,
        diagnostics: ReceiptDiagnostics,
        oracle_public_pre_state: Value,
    ) -> Self {
        Self {
            semantic,
            diagnostics,
            oracle_public_pre_state,
        }
    }

    pub(super) fn semantic_value(&self) -> Value {
        self.semantic.value()
    }

    pub(super) fn diagnostic_value(&self) -> Value {
        self.diagnostics.value()
    }

    pub(super) fn oracle_public_pre_state(&self) -> &Value {
        &self.oracle_public_pre_state
    }

    #[cfg(test)]
    pub(super) fn with_semantic_mutation_for_test(
        &self,
        pointer: &str,
        value: Value,
    ) -> Option<Self> {
        let mut semantic = self.semantic_value();
        if let Some(slot) = semantic.pointer_mut(pointer) {
            *slot = value;
        } else {
            let (parent, key) = pointer.rsplit_once('/')?;
            semantic
                .pointer_mut(parent)?
                .as_object_mut()?
                .insert(key.to_owned(), value);
        }
        let mut receipt = receipt_from_values_for_test(semantic, self.diagnostic_value())?;
        receipt.oracle_public_pre_state = self.oracle_public_pre_state.clone();
        Some(receipt)
    }

    #[cfg(test)]
    pub(super) fn with_diagnostics_for_test(&self, diagnostics: Value) -> Option<Self> {
        receipt_from_values_for_test(self.semantic_value(), diagnostics)
    }

    #[cfg(test)]
    pub(super) fn with_diagnostic_labels_for_test(
        &self,
        family: &str,
        case: &str,
        step: &str,
    ) -> Self {
        let mut receipt = self.clone();
        receipt.diagnostics.family = family.to_owned();
        receipt.diagnostics.case = case.to_owned();
        receipt.diagnostics.step = step.to_owned();
        receipt
    }
}

#[cfg(test)]
pub(super) fn receipt_from_values_for_test(
    semantic: Value,
    diagnostics: Value,
) -> Option<ExecutedLifecycleReceipt> {
    let semantic = semantic.as_object()?;
    let diagnostics = diagnostics.as_object()?;
    let semantic_projection = ReceiptSemanticProjection {
        actual_tool: semantic.get("actual_tool")?.as_str()?.to_owned(),
        normalized_request_arguments: semantic.get("normalized_request_arguments")?.clone(),
        client_workspace: semantic.get("client_workspace")?.as_str()?.to_owned(),
        target: semantic.get("target")?.clone(),
        normalized_public_pre_state: semantic.get("normalized_public_pre_state")?.clone(),
        oracle_revision_before: semantic.get("oracle_revision_before")?.as_u64()?,
        raw_result: NormalizedRawResult(semantic.get("raw_result")?.clone()),
        normalized_public_post_state: NormalizedReadbackProjection(
            semantic.get("normalized_public_post_state")?.clone(),
        ),
        oracle_transition: semantic.get("oracle_transition")?.clone(),
        closed_assignment_ledger: semantic.get("closed_assignment_ledger")?.clone(),
        pending_expectation_closed: semantic.get("pending_expectation_closed")?.as_bool()?,
    };
    let oracle_public_pre_state = semantic_projection.normalized_public_pre_state.clone();
    Some(ExecutedLifecycleReceipt::from_closed_evidence(
        semantic_projection,
        ReceiptDiagnostics {
            seed: diagnostics.get("seed")?.as_str()?.to_owned(),
            ordinal: usize::try_from(diagnostics.get("ordinal")?.as_u64()?).ok()?,
            family: diagnostics.get("family")?.as_str()?.to_owned(),
            case: diagnostics.get("case")?.as_str()?.to_owned(),
            step: diagnostics.get("step")?.as_str()?.to_owned(),
            label: diagnostics
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_owned),
            expected_fingerprint: diagnostics
                .get("expected_fingerprint")
                .and_then(Value::as_str)
                .map(str::to_owned),
        },
        oracle_public_pre_state,
    ))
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
                expected_fingerprint: None,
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
        ReceiptSemanticProjection {
            actual_tool: evidence.actual_tool,
            normalized_request_arguments: evidence.normalized_request_arguments,
            client_workspace: evidence.client_workspace,
            target: evidence.target,
            normalized_public_pre_state: normalize_public_value(
                &evidence.normalized_public_pre_state,
            ),
            oracle_revision_before: prepared.oracle_revision_before(),
            raw_result: NormalizedRawResult::new(&evidence.raw_result),
            normalized_public_post_state: NormalizedReadbackProjection::new(&explicit_readback),
            oracle_transition: oracle.transition().clone(),
            closed_assignment_ledger: oracle.closed_assignment_ledger().clone(),
            pending_expectation_closed: true,
        },
        evidence.diagnostics,
        oracle_public_pre_state,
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

#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(super) enum EvidenceMutation {
    PreExecution,
    AbsentPreparedIntent,
    RawResultDivergence,
    OmittedReadback,
    NoEffectReadbackDivergence,
    PendingOracleExpectation,
    AssertionFailure,
    CaptureFailure,
    SubstitutedWorkspace,
    SubstitutedTarget,
    GeneratorAuthoredFingerprint,
}

#[cfg(test)]
impl ReceiptEvidence {
    pub(super) fn mutated(mut self, mutation: EvidenceMutation) -> Self {
        match mutation {
            EvidenceMutation::PreExecution => self.execution_observed = false,
            EvidenceMutation::AbsentPreparedIntent => self.prepared_intent = None,
            EvidenceMutation::RawResultDivergence => self.raw_result_compared = false,
            EvidenceMutation::OmittedReadback => self.explicit_readback = None,
            EvidenceMutation::NoEffectReadbackDivergence => {
                self.explicit_readback = Some(json!({"state":"changed"}));
            }
            EvidenceMutation::PendingOracleExpectation => self.oracle_closure = None,
            EvidenceMutation::AssertionFailure => self.assertions_closed = false,
            EvidenceMutation::CaptureFailure => self.captures_closed = false,
            EvidenceMutation::SubstitutedWorkspace => {
                self.client_workspace = "repo-sha256:substituted".to_owned();
            }
            EvidenceMutation::SubstitutedTarget => {
                self.target = Value::String("P02".to_owned());
            }
            EvidenceMutation::GeneratorAuthoredFingerprint => {
                self.generator_fingerprint_present = true;
            }
        }
        self
    }
}

#[cfg(test)]
pub(super) fn valid_evidence_for_test() -> ReceiptEvidence {
    let prepared = PreparedLifecycleReceiptIntent::for_test(
        "fresh-start-call",
        "coordinator_start",
        json!({"path":"P01"}),
        0,
        json!({"stage":"not_started"}),
    );
    let oracle =
        ClosedLifecycleObservation::for_test(json!({"outcome":"accepted"}), json!([]), true, true);
    ReceiptEvidence {
        diagnostics: ReceiptDiagnostics {
            seed: "5040342d47454e31".to_owned(),
            ordinal: 1,
            family: "fresh lifecycle".to_owned(),
            case: "fresh-case".to_owned(),
            step: "fresh-start-call".to_owned(),
            label: None,
            expected_fingerprint: None,
        },
        actual_tool: "coordinator_start".to_owned(),
        normalized_request_arguments: json!({"path":"P01"}),
        expected_workspace: "repo-sha256:fixture".to_owned(),
        client_workspace: "repo-sha256:fixture".to_owned(),
        expected_target: Value::String("P01".to_owned()),
        target: Value::String("P01".to_owned()),
        normalized_public_pre_state: json!({"stage":"not_started"}),
        prepared_intent: Some(prepared),
        execution_observed: true,
        raw_result: json!({"isError":false,"structuredContent":{"path":"P01"}}),
        raw_result_compared: true,
        normalized_public_post_state: json!({"stage":"authored_planning"}),
        explicit_readback: Some(json!({"stage":"authored_planning"})),
        oracle_closure: Some(oracle),
        assertions_closed: true,
        captures_closed: true,
        generator_fingerprint_present: false,
    }
}

#[cfg(test)]
pub(super) fn rejected_evidence_for_test() -> ReceiptEvidence {
    let mut evidence = valid_evidence_for_test();
    evidence.raw_result = json!({
        "isError": true,
        "structuredContent": {
            "code": "coordination_rejected",
            "message": "the exact assignment key is no longer current",
            "retryable": false,
            "path": "P01",
            "actor_workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "target_workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        }
    });
    evidence.normalized_public_pre_state = json!({"stage":"authored_planning"});
    evidence
        .prepared_intent
        .as_mut()
        .expect("prepared rejection intent")
        .set_oracle_public_pre_state_for_test(evidence.normalized_public_pre_state.clone());
    evidence.normalized_public_post_state = evidence.normalized_public_pre_state.clone();
    evidence.explicit_readback = Some(evidence.normalized_public_pre_state.clone());
    evidence
}

#[cfg(test)]
pub(super) fn finalize_evidence_for_test(
    evidence: ReceiptEvidence,
) -> Result<ExecutedLifecycleReceipt, ReceiptCaptureError> {
    finalize_evidence(evidence)
}
