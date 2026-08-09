use super::planning_review_support::*;
use super::*;
use crate::coordination::role::PlanningReviewDispositionInput;

#[tokio::test]
async fn coordinator_submit_records_clean_and_changes_requested_reports() {
    let clean = planning_review_fixture().await;
    complete_planning_review(&clean).await;
    let accepted = submit_planning_decision(&clean, SubmissionOutcome::Accepted, clean_report())
        .await
        .expect("clean planning decision");
    assert_eq!(accepted.detail, "clean");
    let clean_receipt = accepted.review_report.expect("clean review receipt");
    assert_eq!(
        clean_receipt.disposition,
        PlanningReviewDispositionInput::Clean
    );
    assert!(clean_receipt.finding_ids.is_empty());
    let clean_status = public_status(&clean, &clean.project.to_string()).await;
    assert_eq!(
        clean_status["scope"]["review_records"]["evidence"]["items"][0]["evidence_id"],
        clean_receipt.evidence_id
    );

    let returned = planning_review_fixture().await;
    let report = changes_report(&returned.targets[..2]);
    let result = submit_planning_decision(&returned, SubmissionOutcome::Returned, report.clone())
        .await
        .expect("changes-requested planning decision");
    assert_eq!(result.detail, "changes_requested");
    let receipt = result.review_report.expect("changes-requested receipt");
    assert_eq!(receipt.finding_ids.len(), 2);
    let status = public_status(&returned, &returned.project.to_string()).await;
    assert_eq!(status["scope"]["review_records"]["findings"]["total"], 2);
    assert_eq!(
        status["scope"]["review_records"]["evidence"]["items"][0]["matching_finding_ids"],
        serde_json::json!(receipt.finding_ids)
    );
    assert_eq!(report.findings.len(), 2);
}

#[tokio::test]
async fn coordinator_submit_recovers_equal_retry_and_rejects_changed_retry() {
    let fixture = planning_review_fixture().await;
    let report = changes_report(&fixture.targets[..2]);
    let original = submit_planning_decision(&fixture, SubmissionOutcome::Returned, report.clone())
        .await
        .expect("original planning decision");

    let mut reordered = report.clone();
    reordered.findings.reverse();
    let retry = submit_planning_decision(&fixture, SubmissionOutcome::Returned, reordered)
        .await
        .expect("reordered equivalent retry");
    assert_eq!(retry, original);

    let mut changed = report;
    changed.findings[0].detail.push_str(" changed");
    let failure = submit_planning_decision(&fixture, SubmissionOutcome::Returned, changed)
        .await
        .expect_err("changed occupied retry must reject");
    let failure = super::support::tool_failure_json(failure);
    assert_eq!(failure["code"], "coordination_rejected");
    assert_eq!(failure["retryable"], false);
}

#[tokio::test]
async fn coordinator_submit_enforces_planning_decision_matrix_without_effect() {
    let fixture = planning_review_fixture().await;
    let caller = super::support::caller_workspace(&fixture.repository.canonical_path()).await;
    let before = fixture
        .service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before invalid decisions");
    let invalid_requests = [
        CoordinatorSubmitRequest {
            path: fixture.assignment.path.clone(),
            generation: fixture.assignment.generation,
            context_digest: fixture.assignment.context_digest.clone(),
            outcome: SubmissionOutcome::Returned,
            summary: None,
            review_report: None,
        },
        CoordinatorSubmitRequest {
            path: fixture.assignment.path.clone(),
            generation: fixture.assignment.generation,
            context_digest: fixture.assignment.context_digest.clone(),
            outcome: SubmissionOutcome::Returned,
            summary: Some("legacy summary".into()),
            review_report: Some(changes_report(&fixture.targets[..1])),
        },
        CoordinatorSubmitRequest {
            path: fixture.assignment.path.clone(),
            generation: fixture.assignment.generation,
            context_digest: fixture.assignment.context_digest.clone(),
            outcome: SubmissionOutcome::Returned,
            summary: None,
            review_report: Some(clean_report()),
        },
        {
            let mut duplicate = changes_report(&fixture.targets[..1]);
            duplicate.findings.push(duplicate.findings[0].clone());
            CoordinatorSubmitRequest {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                context_digest: fixture.assignment.context_digest.clone(),
                outcome: SubmissionOutcome::Returned,
                summary: None,
                review_report: Some(duplicate),
            }
        },
        {
            let mut outside = changes_report(&fixture.targets[..1]);
            outside.findings[0].revision_path = "P99/V01".into();
            CoordinatorSubmitRequest {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                context_digest: fixture.assignment.context_digest.clone(),
                outcome: SubmissionOutcome::Returned,
                summary: None,
                review_report: Some(outside),
            }
        },
    ];
    for request in invalid_requests {
        let error = fixture
            .service
            .submit(request, &caller)
            .await
            .expect_err("invalid planning decision");
        assert_eq!(
            super::support::tool_failure_json(error)["code"],
            "invalid_input"
        );
        assert_eq!(
            fixture
                .service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after invalid decision"),
            before
        );
    }

    let stale = fixture
        .service
        .submit(
            CoordinatorSubmitRequest {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation + 1,
                context_digest: fixture.assignment.context_digest.clone(),
                outcome: SubmissionOutcome::Returned,
                summary: None,
                review_report: Some(changes_report(&fixture.targets[..1])),
            },
            &caller,
        )
        .await
        .expect_err("stale planning authority");
    assert_eq!(
        super::support::tool_failure_json(stale)["code"],
        "stale_generation"
    );
    assert_eq!(
        fixture
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after stale decision"),
        before
    );
}

#[tokio::test]
async fn coordinator_submit_records_the_public_sixty_four_finding_boundary() {
    let fixture = planning_review_fixture_with_sections(64).await;
    let result = submit_planning_decision(
        &fixture,
        SubmissionOutcome::Returned,
        changes_report(&fixture.targets[..64]),
    )
    .await
    .expect("64-finding planning decision");
    let receipt = result.review_report.expect("64-finding receipt");
    assert_eq!(receipt.finding_ids.len(), 64);
    let status = public_status(&fixture, &fixture.project.to_string()).await;
    assert_eq!(status["scope"]["review_records"]["findings"]["total"], 64);
    assert_eq!(
        status["scope"]["review_records"]["evidence"]["items"][0]["matching_finding_ids"],
        serde_json::json!(receipt.finding_ids)
    );
}

#[tokio::test]
async fn public_review_finding_resolution_uses_corrected_candidate_and_c02_readback() {
    let fixture = planning_review_fixture().await;
    let retained_target = fixture
        .targets
        .iter()
        .find(|(revision, _)| revision.starts_with("P02/V"))
        .cloned()
        .expect("project revision target");
    let result = submit_planning_decision(
        &fixture,
        SubmissionOutcome::Returned,
        changes_report(&[retained_target]),
    )
    .await
    .expect("public changes-requested decision");
    let finding_id = result
        .review_report
        .expect("public changes-requested receipt")
        .finding_ids[0]
        .clone();
    let caller = super::support::caller_workspace(&fixture.repository.canonical_path()).await;
    let author = fixture
        .service
        .store
        .next_action(&fixture.workspace_id, &fixture.project)
        .await
        .expect("corrected planning author");
    let author_assignment = fixture
        .service
        .checkout_action(author, &caller)
        .await
        .expect("corrected planning author checkout");
    let before_resolution = public_status(&fixture, &fixture.project.to_string()).await;
    let before_resolution = before_resolution["scope"]["review_records"]["findings"]["items"]
        .as_array()
        .expect("finding items before resolution")
        .iter()
        .find(|finding| finding["finding_id"] == finding_id)
        .expect("public finding before resolution");
    assert_eq!(before_resolution["disposition"], "open");
    assert_eq!(before_resolution["state"], "current");
    fixture
        .service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ResolveFinding {
                    path: author_assignment.path.clone(),
                    generation: author_assignment.generation,
                    context_digest: author_assignment.context_digest.clone(),
                    finding_id: finding_id.clone(),
                    reason: "accepted for correction".into(),
                },
            }),
            super::support::caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("resolve publicly authored planning finding");
    let resolved_status = public_status(&fixture, &fixture.project.to_string()).await;
    let resolved = resolved_status["scope"]["review_records"]["findings"]["items"]
        .as_array()
        .expect("resolved finding items")
        .iter()
        .find(|finding| finding["finding_id"] == finding_id)
        .expect("resolved public finding");
    assert_eq!(resolved["disposition"], "resolved");
    let revisions = super::support::prepare_revised_document_snapshot(
        &fixture.service,
        &caller,
        &fixture.workspace_id,
        &fixture.project,
        "P02/I01/S01/C01/T01",
        "Corrected task objective.",
    )
    .await;
    fixture
        .service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: fixture.project.to_string(),
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("publish corrected candidate");
    super::support::submit_outcome(
        &fixture.service,
        &author_assignment,
        SubmissionOutcome::Completed,
    )
    .await
    .expect("complete corrected authoring");
    super::support::submit_outcome(
        &fixture.service,
        &author_assignment,
        SubmissionOutcome::Accepted,
    )
    .await
    .expect("accept corrected authoring");
    let status = public_status(&fixture, &fixture.project.to_string()).await;
    let finding = status["scope"]["review_records"]["findings"]["items"]
        .as_array()
        .expect("finding items")
        .iter()
        .find(|finding| finding["finding_id"] == finding_id)
        .expect("resolved public finding");
    assert_eq!(finding["disposition"], "resolved");
    assert_eq!(finding["state"], "current");
}
