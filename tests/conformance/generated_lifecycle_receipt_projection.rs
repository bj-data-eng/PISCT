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

    #[cfg(test)]
    pub(super) fn from_values_for_test(semantic: Value) -> Option<Self> {
        let semantic = semantic.as_object()?;
        let normalized_public_pre_state = semantic.get("normalized_public_pre_state")?.clone();
        Some(Self::from_closed_evidence(
            ReceiptObservationSemantic {
                actual_tool: semantic.get("actual_tool")?.as_str()?.to_owned(),
                normalized_request_arguments: semantic.get("normalized_request_arguments")?.clone(),
                client_workspace: semantic.get("client_workspace")?.as_str()?.to_owned(),
                target: semantic.get("target")?.clone(),
                normalized_public_pre_state,
                revision_before: semantic.get("oracle_revision_before")?.as_u64()?,
                normalized_raw_result: semantic.get("raw_result")?.clone(),
                normalized_public_post_state: semantic.get("normalized_public_post_state")?.clone(),
                transition_evidence: semantic.get("oracle_transition")?.clone(),
                closed_assignment_ledger: semantic.get("closed_assignment_ledger")?.clone(),
                pending_expectation_closed: semantic
                    .get("pending_expectation_closed")?
                    .as_bool()?,
            },
            semantic.get("normalized_public_pre_state")?.clone(),
        ))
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
        let mut projection = Self::from_values_for_test(semantic)?;
        projection.captured_public_pre_state = self.captured_public_pre_state.clone();
        Some(projection)
    }
}
