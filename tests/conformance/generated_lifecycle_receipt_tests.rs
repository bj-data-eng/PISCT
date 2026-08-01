use std::str::FromStr;

use super::{
    generated_lifecycle_model::{FrozenSeed, TemplateFamily},
    generated_lifecycle_receipt::{
        EvidenceMutation, GeneratedReceiptSelection, ReceiptCaptureError,
        finalize_evidence_for_test, rejected_evidence_for_test, valid_evidence_for_test,
    },
    generated_lifecycle_templates::generated_templates,
    scenario_runner::run_validated_scenario_for_generated_receipt_test,
};

#[test]
fn p04_c04_t05_real_transport_closure_emits_one_authoritative_receipt() {
    let templates = generated_templates().expect("generated templates");
    let template = templates
        .families()
        .iter()
        .find(|template| template.family() == TemplateFamily::FreshLifecycle)
        .expect("fresh lifecycle template");
    let capability = template.capabilities().first().expect("fresh start cell");
    let prefix = template.prefixes().first().expect("fresh start prefix");
    let selection = GeneratedReceiptSelection::for_capability(
        FrozenSeed::from_str("5040342d47454e31").expect("frozen seed"),
        1,
        template.family(),
        prefix.document().id(),
        capability,
    );

    let report = run_validated_scenario_for_generated_receipt_test(prefix, selection)
        .expect("real stdio result and explicit readback must close");
    let [receipt] = report.generated_lifecycle_receipts() else {
        panic!("expected exactly one generated receipt")
    };
    let semantic = receipt.semantic_value();
    assert_eq!(semantic["actual_tool"], capability.operation().tool());
    assert_eq!(semantic["target"], capability.path());
    assert!(semantic["normalized_request_arguments"].is_object());
    assert!(
        semantic["client_workspace"]
            .as_str()
            .is_some_and(|workspace| workspace.starts_with("repo-sha256:"))
    );
    assert!(semantic["normalized_public_pre_state"].is_object());
    assert!(semantic["oracle_revision_before"].is_u64());
    assert!(semantic["raw_result"].is_object());
    assert!(semantic["normalized_public_post_state"].is_object());
    assert!(semantic["oracle_transition"].is_object());
    assert!(semantic["closed_assignment_ledger"].is_array());
    assert_eq!(semantic["pending_expectation_closed"], true);

    let diagnostics = receipt.diagnostic_value();
    assert_eq!(diagnostics["seed"], "5040342d47454e31");
    assert_eq!(diagnostics["ordinal"], 1);
    assert_eq!(diagnostics["family"], "fresh lifecycle");
    assert_eq!(diagnostics["case"], prefix.document().id());
    assert_eq!(diagnostics["step"], capability.call_id());
}

#[test]
fn p04_c04_t05_rejected_call_keeps_exact_stable_error_and_no_effect_proof() {
    let receipt = finalize_evidence_for_test(rejected_evidence_for_test())
        .expect("closed rejection evidence");
    let semantic = receipt.semantic_value();
    let failure = &semantic["raw_result"]["structuredContent"];
    assert_eq!(failure["code"], "coordination_rejected");
    assert_eq!(failure["retryable"], false);
    assert!(
        failure["message"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert_eq!(
        semantic["normalized_public_pre_state"], semantic["normalized_public_post_state"],
        "rejected lifecycle calls retain the public no-effect proof"
    );
}

#[test]
fn p04_c04_t05_pre_execution_or_absent_prepared_intent_yields_no_receipt() {
    for mutation in [
        EvidenceMutation::PreExecution,
        EvidenceMutation::AbsentPreparedIntent,
    ] {
        assert!(matches!(
            finalize_evidence_for_test(valid_evidence_for_test().mutated(mutation)),
            Err(ReceiptCaptureError::ExecutionNotObserved)
                | Err(ReceiptCaptureError::MissingPreparedIntent)
        ));
    }
}

#[test]
fn p04_c04_t05_raw_result_or_readback_divergence_yields_no_receipt() {
    for mutation in [
        EvidenceMutation::RawResultDivergence,
        EvidenceMutation::OmittedReadback,
        EvidenceMutation::NoEffectReadbackDivergence,
    ] {
        assert!(matches!(
            finalize_evidence_for_test(valid_evidence_for_test().mutated(mutation)),
            Err(ReceiptCaptureError::RawResultDivergence)
                | Err(ReceiptCaptureError::MissingReadback)
                | Err(ReceiptCaptureError::ReadbackDivergence)
        ));
    }
}

#[test]
fn p04_c04_t05_pending_oracle_failed_assertion_or_capture_yields_no_receipt() {
    for mutation in [
        EvidenceMutation::PendingOracleExpectation,
        EvidenceMutation::AssertionFailure,
        EvidenceMutation::CaptureFailure,
    ] {
        assert!(matches!(
            finalize_evidence_for_test(valid_evidence_for_test().mutated(mutation)),
            Err(ReceiptCaptureError::PendingOracleExpectation)
                | Err(ReceiptCaptureError::AssertionClosureFailed)
                | Err(ReceiptCaptureError::CaptureClosureFailed)
        ));
    }
}

#[test]
fn p04_c04_t05_substituted_workspace_or_target_yields_no_receipt() {
    for mutation in [
        EvidenceMutation::SubstitutedWorkspace,
        EvidenceMutation::SubstitutedTarget,
    ] {
        assert!(matches!(
            finalize_evidence_for_test(valid_evidence_for_test().mutated(mutation)),
            Err(ReceiptCaptureError::WorkspaceDivergence)
                | Err(ReceiptCaptureError::TargetDivergence)
        ));
    }
}

#[test]
fn p04_c04_t05_diagnostic_label_mutation_cannot_change_semantic_receipt() {
    let receipt = finalize_evidence_for_test(valid_evidence_for_test()).expect("closed receipt");
    let mutated = receipt.with_diagnostic_labels_for_test(
        "renamed-family-label",
        "renamed-case-label",
        "renamed-step-label",
    );
    assert_eq!(receipt.semantic_value(), mutated.semantic_value());
    assert_ne!(receipt.diagnostic_value(), mutated.diagnostic_value());
}

#[test]
fn p04_c04_t05_generator_authored_fingerprint_injection_yields_no_receipt() {
    assert!(matches!(
        finalize_evidence_for_test(
            valid_evidence_for_test().mutated(EvidenceMutation::GeneratorAuthoredFingerprint)
        ),
        Err(ReceiptCaptureError::GeneratorAuthoredFingerprint)
    ));
    let source = include_str!("generated_lifecycle_receipt.rs");
    assert!(!source.contains("expected_digest"));
    assert!(!source.contains("authored_tuple"));
}
