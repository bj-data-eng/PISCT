use super::*;
use serde_json::{Value as JsonValue, json};

#[test]
fn readable_adjudication_recursively_preserves_candidate_evidence_and_stored_bytes() {
    let (key, context, candidate, subject) = candidate_context();
    let mut state = LifecycleState::new(key.project());
    let review = state
        .checkout_role(
            &key,
            &context,
            candidate_package_action(),
            ActionTarget::Candidate(candidate),
            AttemptNumber::INITIAL,
            &CoreLimits::default(),
        )
        .expect("planning checkout");
    let decision = ReviewDecision::new(
        review.attempt(),
        ReviewVerdict::ChangesRequested,
        vec![Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Planning,
            FindingSeverity::Blocking,
            subject,
            FindingText::new("Frozen **disputed** finding").expect("text"),
        )],
        &CoreLimits::default(),
    )
    .expect("review decision");
    state
        .submit_role(
            &key,
            &context,
            RoleSubmission::Review(decision),
            None,
            &CoreLimits::default(),
        )
        .expect("review return");
    let finding = FindingReference::new(review.attempt(), FindingNumber::INITIAL).expect("finding");
    let adjudication = state
        .checkout_role(
            &key,
            &context,
            ActionKind::Adjudication,
            ActionTarget::Finding(finding),
            AttemptNumber::new(2).expect("attempt"),
            &CoreLimits::default(),
        )
        .expect("adjudication checkout");
    let record = RoleAttemptRecord::new(adjudication.clone(), None, None).expect("live record");
    let before = serde_json::to_vec(&record).expect("stored record");
    let view = crate::RoleAssignmentView::from(&adjudication);
    let wire = serde_json::to_value(&view).expect("readable assignment");
    assert_eq!(wire["attempt"], json!(adjudication.attempt()));
    assert_eq!(wire["action"], json!(adjudication.action()));
    assert_eq!(wire["target"], json!(adjudication.target()));
    assert_eq!(wire["profile"], json!(adjudication.profile()));
    assert_eq!(
        wire["return_contract"],
        json!(adjudication.return_contract())
    );
    assert_eq!(
        wire["completion_contract"],
        json!(adjudication.completion_contract())
    );
    assert_eq!(wire["target_kind"], json!(adjudication.target_kind()));
    let AssignmentEvidence::SourceReview(original) = adjudication.evidence() else {
        panic!("source evidence")
    };
    let source = &wire["evidence"]["value"];
    assert_eq!(wire["evidence"]["kind"], "source_review");
    assert_eq!(source["source"], json!(original.source()));
    assert_eq!(
        source["source_submission"],
        json!(original.source_submission())
    );
    assert_eq!(source["source_outcome"], json!(original.source_outcome()));
    assert_eq!(
        source["finding_reference"],
        json!(original.finding_reference())
    );
    assert_eq!(source["finding"], json!(original.finding()));
    assert_eq!(source["architectural_change_kind"], JsonValue::Null);
    let AssignmentEvidence::Candidate(frozen) = original.frozen() else {
        panic!("candidate evidence")
    };
    assert_eq!(source["frozen"]["kind"], "candidate");
    assert_eq!(
        source["frozen"]["value"]["package"],
        json!(crate::PlanningReviewPackageView::from(frozen.package()))
    );
    assert_eq!(
        source["frozen"]["value"]["rework_findings"],
        json!(frozen.rework_findings())
    );
    assert!(source["frozen"]["value"]["package"].is_object());
    assert!(!wire.to_string().contains("assignment_repository_spans"));
    assert_eq!(
        serde_json::to_vec(&record).expect("unchanged stored record"),
        before
    );
    let rebuilt: RoleAttemptRecord = serde_json::from_slice(&before).expect("storage round trip");
    assert_eq!(
        serde_json::to_vec(&rebuilt).expect("canonical storage"),
        before
    );
    assert!(
        serde_json::from_value::<RoleAssignment>(wire).is_err(),
        "readable output cannot replace authoritative assignment input"
    );
}

#[test]
fn readable_architectural_source_keeps_both_directions_and_ordinary_evidence_exact() {
    let initiative: RevisionPath = "P01/I01/V01".parse().expect("initiative");
    for direction in [
        ArchitecturalChangeKind::Consolidation,
        ArchitecturalChangeKind::Decomposition,
    ] {
        let attempt = RoleAttemptPath::new(initiative, RoleKind::Reviewer, AttemptNumber::INITIAL);
        let source_assignment = assignment(ActionKind::ArchitecturalReview, attempt, &[]);
        let finding = FindingReference::new(attempt, FindingNumber::INITIAL).expect("finding");
        let decision = ArchitecturalReviewDecision::new(
            attempt,
            ArchitecturalReviewVerdict::ReportWithEscalations,
            vec![crate::ArchitecturalFinding::new(
                direction,
                Finding::new(
                    FindingNumber::INITIAL,
                    FindingKind::Architecture,
                    FindingSeverity::Blocking,
                    initiative,
                    FindingText::new("Exact source classification").expect("text"),
                ),
            )],
            &CoreLimits::default(),
        )
        .expect("decision");
        let source = SourceReviewAssignmentEvidence::new(
            PrerequisiteEvidence::from_role_assignment(&source_assignment)
                .expect("source identity"),
            source_assignment.evidence().clone(),
            RoleSubmission::ArchitecturalReview(decision),
            finding,
        )
        .expect("source evidence");
        let envelope = AssignmentEvidence::SourceReview(source);
        let stored = serde_json::to_vec(&envelope).expect("authoritative evidence");
        let view = crate::AssignmentEvidenceView::from(&envelope);
        let wire = serde_json::to_value(&view).expect("readable evidence");
        assert_eq!(wire["value"]["architectural_change_kind"], json!(direction));
        let AssignmentEvidence::Lifecycle(package) = source_assignment.evidence() else {
            panic!("lifecycle package")
        };
        assert_eq!(wire["value"]["frozen"]["kind"], "lifecycle");
        assert_eq!(wire["value"]["frozen"]["value"], json!(package));
        assert_eq!(
            serde_json::to_vec(&envelope).expect("unchanged evidence"),
            stored
        );
        assert_eq!(
            serde_json::to_vec(
                &serde_json::from_slice::<AssignmentEvidence>(&stored).expect("rebuild evidence")
            )
            .expect("canonical evidence"),
            stored
        );
    }
}
