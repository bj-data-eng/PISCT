use super::planning_review_support::{complete_planning_review, planning_review_fixture};
use super::support::caller_workspace;
use super::*;
use crate::coordination::role::control_contract::CoordinatorSubmitRequest;

#[tokio::test]
pub(crate) async fn submission_receipt_is_complete_retryable_and_scope_exact() {
    let request = serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
        "path": "P09/I01/S01/C05/T07",
        "generation": 7,
        "context_digest": format!("sha256:{}", "a".repeat(64)),
        "outcome": {
            "disposition": "accepted",
            "report": {"kind": "boundary", "disposition": "clean"}
        }
    }));

    assert!(
        request.is_ok(),
        "the final closed submit union must deserialize"
    );
    assert!(
        serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
            "path": "P09/I01/S01/C05/T07",
            "generation": 7,
            "context_digest": format!("sha256:{}", "a".repeat(64)),
            "outcome": {"disposition": "completed", "report": null}
        }))
        .is_err()
    );

    let fixture = planning_review_fixture().await;
    let (revision_path, section_id) = &fixture.targets[0];
    let request = serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
        "path": fixture.assignment.path,
        "generation": fixture.assignment.generation,
        "context_digest": fixture.assignment.context_digest,
        "outcome": {
            "disposition": "changes_requested",
            "report": {
                "kind": "planning",
                "disposition": "changes_requested",
                "findings": [{
                    "revision_path": revision_path,
                    "section_id": section_id,
                    "severity": "high",
                    "summary": "Frozen target needs correction.",
                    "detail": "The finding is bound to this exact frozen revision and section."
                }]
            }
        }
    }))
    .expect("closed planning changes request");
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let first = fixture
        .service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("closed submission");
    assert_eq!(first.path, fixture.assignment.path);
    assert_eq!(first.generation, fixture.assignment.generation);
    assert_eq!(first.assignment_id.len(), 36);
    assert_eq!(first.outcome, SubmissionDisposition::ChangesRequested);
    let review = first.review_receipt.as_ref().expect("review receipt");
    assert_eq!(
        review.finding_targets,
        vec![format!("{revision_path}#{section_id}")]
    );
    assert!(!first.reseeded.is_empty());
    assert_eq!(review.invalidated, first.invalidated);
    assert_eq!(review.reseeded, first.reseeded);
    let after_first = fixture
        .service
        .store
        .role_projection_bytes()
        .await
        .expect("projection after first submission");
    let retry = fixture
        .service
        .submit_closed(request, &caller)
        .await
        .expect("exact submission retry");
    assert_eq!(retry, first);
    assert_eq!(
        fixture
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("projection after retry"),
        after_first
    );

    let clean = planning_review_fixture().await;
    complete_planning_review(&clean).await;
    let request = serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
        "path": clean.assignment.path,
        "generation": clean.assignment.generation,
        "context_digest": clean.assignment.context_digest,
        "outcome": {
            "disposition": "accepted",
            "report": {"kind": "planning", "disposition": "clean"}
        }
    }))
    .expect("closed planning clean request");
    let caller = caller_workspace(&clean.repository.canonical_path()).await;
    let accepted = clean
        .service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("closed clean submission");
    let accepted_projection = clean
        .service
        .store
        .role_projection_bytes()
        .await
        .expect("projection after clean submission");
    let accepted_retry = clean
        .service
        .submit_closed(request, &caller)
        .await
        .expect("closed clean exact retry");
    assert_eq!(accepted_retry, accepted);
    assert_eq!(accepted.before.state, AssignmentStateInput::CheckedOut);
    assert_eq!(accepted.after.state, AssignmentStateInput::Accepted);
    assert_eq!(accepted.outcome, SubmissionDisposition::Accepted);
    assert!(accepted.review_receipt.is_some());
    assert_eq!(
        clean
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("projection after clean retry"),
        accepted_projection
    );
}
