use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReceiptObservationProjection {
    semantic: ReceiptObservationSemantic,
    captured_public_pre_state: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReceiptObservationSemantic {
    pub(super) actual_tool: String,
    pub(super) normalized_request_arguments: Value,
    pub(super) client_workspace: String,
    pub(super) target: Value,
    pub(super) normalized_public_pre_state: Value,
    pub(super) revision_before: u64,
    pub(super) normalized_raw_result: Value,
    pub(super) normalized_public_post_state: Value,
    pub(super) transition_evidence: Value,
    pub(super) closed_assignment_ledger: Value,
    pub(super) pending_expectation_closed: bool,
}

impl ReceiptObservationSemantic {
    fn value(&self) -> Value {
        json!({
            "actual_tool": self.actual_tool,
            "normalized_request_arguments": self.normalized_request_arguments,
            "client_workspace": self.client_workspace,
            "target": self.target,
            "normalized_public_pre_state": self.normalized_public_pre_state,
            "oracle_revision_before": self.revision_before,
            "raw_result": self.normalized_raw_result,
            "normalized_public_post_state": self.normalized_public_post_state,
            "oracle_transition": self.transition_evidence,
            "closed_assignment_ledger": self.closed_assignment_ledger,
            "pending_expectation_closed": self.pending_expectation_closed,
        })
    }
}

impl ReceiptObservationProjection {
    pub(super) fn from_closed_evidence(
        semantic: ReceiptObservationSemantic,
        captured_public_pre_state: Value,
    ) -> Self {
        Self {
            semantic,
            captured_public_pre_state,
        }
    }

    pub(super) fn semantic_value(&self) -> Value {
        self.semantic.value()
    }

    pub(super) fn captured_public_pre_state(&self) -> &Value {
        &self.captured_public_pre_state
    }
}
