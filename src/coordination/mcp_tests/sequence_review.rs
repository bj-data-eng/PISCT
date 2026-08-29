use super::support::*;
use super::*;
use crate::coordination::{
    command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
    role::{
        CoordinatorEditRequest, CoordinatorPublishOperation, CoordinatorPublishRequest,
        CoordinatorSubmitRequest, DocumentReadRequest, FindingSeverityInput,
        PlanningReviewDispositionInput, PlanningReviewFindingInput, PlanningReviewReportInput,
        SequenceEditInput, SubmissionOutcome,
    },
};
use rmcp::handler::server::wrapper::Parameters;
use turso::Value;

#[tokio::test]
async fn sequence_review_accepts_only_exact_candidate() {
    verify_sequence_review_accepts_only_exact_candidate().await;
}

#[tokio::test]
async fn review_prompt_and_generated_plan_emit_no_numeric_section_labels() {
    verify_sequence_review_accepts_only_exact_candidate().await;
}

pub(crate) async fn verify_sequence_review_accepts_only_exact_candidate() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let creation = planning_context_for(&service, &repository, &workspace_id, &project).await;
    let planning_guard = creation.authorization;
    let cursor = service.store.workspace_cursor(&workspace_id).await.unwrap();
    let specification_section_id = specification_section(&service, &workspace_id).await;

    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: "P02/I01/S01".into(),
                planning_session: Some(planning_guard.clone()),
                expected_generation: 0,
                document_operations: Vec::new(),
                dependency_operations: Vec::new(),
                sequence_operations: vec![declaration(
                    "Reviewed declaration",
                    &specification_section_id,
                )],
                expected_workspace_cursor: Some(cursor),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("sequence edit");

    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new("P02/I01/S01".into(), 1),
        )
        .await
        .expect("frozen sequence revision");
    let revision = latest_revision(&service, &workspace_id, "P02/I01/S01").await;
    let read = boundary
        .read_document(
            caller.workspace_key(),
            DocumentReadRequest {
                path: revision.clone(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
            },
        )
        .await
        .expect("immutable sequence revision read");
    let frozen = read.sequence_candidate.expect("frozen sequence candidate");
    assert_eq!(frozen.generation, 1);
    assert_eq!(frozen.revision_path, revision);
    assert!(frozen.markdown.contains("Reviewed declaration"));

    let prior = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .unwrap();
    let revisions = prior
        .revisions()
        .iter()
        .map(|(path, prior)| {
            if path.to_string() == "P02/I01/S01" {
                revision.clone()
            } else {
                prior.to_string()
            }
        })
        .collect();
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: planning_guard.session_id,
                    generation: planning_guard.generation,
                    context_digest: planning_guard.context_digest,
                    repository_basis_digest: service
                        .store
                        .planning_session_view(&workspace_id, &project)
                        .await
                        .unwrap()
                        .unwrap()
                        .repository_basis_digest,
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("candidate snapshot");
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .unwrap();
    let review = service.checkout_action(review, &caller).await.unwrap();
    assert_eq!(
        review.sequence_candidates.as_slice(),
        std::slice::from_ref(&frozen)
    );
    let response = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: review.path.clone(),
                generation: review.generation,
                context_digest: review.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("frozen sequence review prompt");
    assert!(response.structured_content.is_none());
    let prompt = frozen_prompt_for_assignment(&service, &workspace_id, &review).await;
    assert_eq!(
        prompt.sequence_candidates.as_slice(),
        std::slice::from_ref(&frozen)
    );
    let prompt_json = serde_json::to_value(&prompt).expect("planning review prompt JSON");
    for section in prompt_json["relevant_sections"]
        .as_array()
        .expect("prompt sections")
    {
        assert!(section.get("revision_path").is_some());
        assert!(section.get("section_id").is_some());
        assert!(section.get("number").is_none());
        assert!(section.get("document_path").is_none());
    }

    let candidate = service
        .store
        .render_latest_project_candidate(&workspace_id, &project)
        .await
        .expect("generated project candidate");
    let manifest_file = candidate
        .files()
        .iter()
        .find(|file| file.path().as_str().ends_with("/manifest.json"))
        .expect("generated manifest");
    let manifest: serde_json::Value =
        serde_json::from_slice(manifest_file.bytes()).expect("generated manifest JSON");
    assert_eq!(
        manifest["schema_version"],
        "pisct:coordination:generated-plans-manifest:v3"
    );
    assert_eq!(
        manifest["renderer_version"],
        "pisct:coordination:planning-renderer:v2"
    );
    for document in manifest["documents"]
        .as_array()
        .expect("manifest documents")
    {
        for section in document["sections"].as_array().expect("manifest sections") {
            assert!(section.get("section_id").is_some());
            assert!(section.get("number").is_none());
        }
    }
    for file in candidate.files().iter().filter(|file| {
        file.path()
            .as_str()
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension == "md")
    }) {
        let markdown = std::str::from_utf8(file.bytes()).expect("generated Markdown UTF-8");
        assert!(
            !markdown.lines().any(|line| {
                line.starts_with("## ")
                    && line
                        .trim_start_matches('#')
                        .trim_start()
                        .split_once('.')
                        .is_some_and(|(prefix, _)| {
                            prefix.chars().all(|value| value.is_ascii_digit())
                        })
            }),
            "generated Markdown retained numbered headings in {}",
            file.path().as_str()
        );
    }

    let target = prompt
        .relevant_sections
        .iter()
        .find(|section| section.revision_path == frozen.revision_path)
        .expect("sequence finding target belongs to frozen revision");
    service
        .submit(
            CoordinatorSubmitRequest {
                path: review.path.clone(),
                generation: review.generation,
                context_digest: review.context_digest.clone(),
                outcome: SubmissionOutcome::Returned,
                summary: None,
                review_report: Some(PlanningReviewReportInput {
                    disposition: PlanningReviewDispositionInput::ChangesRequested,
                    findings: vec![PlanningReviewFindingInput {
                        revision_path: target.revision_path.clone(),
                        section_id: target.section_id.clone(),
                        severity: FindingSeverityInput::High,
                        summary: "Sequence candidate needs a semantic edit".into(),
                        detail: "Revise the frozen declaration before publishing a replacement."
                            .into(),
                    }],
                }),
            },
            &caller,
        )
        .await
        .expect("changes requested preserves rejected candidate");

    let replacement = service
        .store
        .planning_session_view(&workspace_id, &project)
        .await
        .unwrap()
        .expect("resumed planning session");
    let replacement_guard = CoordinatorCreateReference {
        session_id: replacement.session_id,
        project_path: replacement.project_path,
        generation: replacement.generation,
        context_digest: replacement.context_digest,
    };
    let unchanged = boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new("P02/I01/S01".into(), 1),
        )
        .await
        .expect_err("rejected digest cannot be republished unchanged");
    let unchanged = tool_failure_json(unchanged);
    assert_eq!(unchanged["code"], "coordination_rejected", "{unchanged}");
    assert!(
        unchanged["message"]
            .as_str()
            .unwrap()
            .contains("requires a semantic graph edit")
    );

    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: "P02/I01/S01".into(),
                planning_session: Some(replacement_guard.clone()),
                expected_generation: 1,
                document_operations: Vec::new(),
                dependency_operations: Vec::new(),
                sequence_operations: vec![revise_declaration(
                    "P02/I01/S01/C02",
                    &specification_section_id,
                )],
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("replacement semantic edit");
    boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new("P02/I01/S01".into(), 2),
        )
        .await
        .expect("replacement frozen sequence revision");
    let replacement_revision = latest_revision(&service, &workspace_id, "P02/I01/S01").await;
    let prior = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .unwrap();
    let revisions = prior
        .revisions()
        .iter()
        .map(|(path, prior)| {
            if path.to_string() == "P02/I01/S01" {
                replacement_revision.clone()
            } else {
                prior.to_string()
            }
        })
        .collect();
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: replacement_guard.session_id,
                    generation: replacement_guard.generation,
                    context_digest: replacement_guard.context_digest,
                    repository_basis_digest: service
                        .store
                        .planning_session_view(&workspace_id, &project)
                        .await
                        .unwrap()
                        .unwrap()
                        .repository_basis_digest,
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("replacement candidate snapshot");
    let replacement_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .unwrap();
    let replacement_review = service
        .checkout_action(replacement_review, &caller)
        .await
        .unwrap();
    let replacement_frozen = replacement_review.sequence_candidates[0].clone();
    assert_eq!(replacement_frozen.generation, 2);
    assert_ne!(replacement_frozen.sequence_digest, frozen.sequence_digest);
    assert_eq!(
        verify_outcome(&service, &replacement_review, None).await["state"],
        "not_applicable"
    );
    submit_outcome(&service, &replacement_review, SubmissionOutcome::Completed)
        .await
        .unwrap();
    let connection = service.store.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_sequence_projection SET sequence_digest = ?
             WHERE workspace_id = ? AND sequence_path = ?",
            vec![
                Value::Text(format!("sha256:{}", "0".repeat(64))),
                Value::Text(workspace_id.to_string()),
                Value::Text(replacement_frozen.sequence_path.clone()),
            ],
        )
        .await
        .unwrap();
    let stale = submit_outcome(&service, &replacement_review, SubmissionOutcome::Accepted)
        .await
        .expect_err("review cannot accept a mismatched live graph");
    let failure = tool_failure_json(stale);
    assert_eq!(failure["code"], "coordination_rejected", "{failure}");
    assert_eq!(failure["message"], "assignment context is stale");
    connection
        .sql_execute(
            "UPDATE coordination_sequence_projection SET sequence_digest = ?
             WHERE workspace_id = ? AND sequence_path = ?",
            vec![
                Value::Text(replacement_frozen.sequence_digest.clone()),
                Value::Text(workspace_id.to_string()),
                Value::Text(replacement_frozen.sequence_path.clone()),
            ],
        )
        .await
        .unwrap();
    drop(connection);
    submit_outcome(&service, &replacement_review, SubmissionOutcome::Accepted)
        .await
        .expect("exact replacement candidate accepts");

    let connection = service.store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT generation, review_status
             FROM coordination_sequence_candidate_projection
             WHERE workspace_id = ? AND sequence_path = ? ORDER BY generation",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(frozen.sequence_path.clone()),
            ],
        )
        .await
        .unwrap();
    let rejected = rows.next().await.unwrap().unwrap();
    assert_eq!(rejected.get::<i64>(0).unwrap(), 1);
    assert_eq!(rejected.get::<String>(1).unwrap(), "rejected");
    let accepted = rows.next().await.unwrap().unwrap();
    assert_eq!(accepted.get::<i64>(0).unwrap(), 2);
    assert_eq!(accepted.get::<String>(1).unwrap(), "accepted");
    assert!(rows.next().await.unwrap().is_none());
    drop(rows);
    drop(connection);

    let reread = boundary
        .read_document(
            caller.workspace_key(),
            DocumentReadRequest {
                path: frozen.revision_path.clone(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
            },
        )
        .await
        .expect("accepted frozen candidate remains addressable");
    assert_eq!(reread.sequence_candidate.unwrap(), frozen);
}

fn declaration(title: &str, section_id: &str) -> SequenceEditInput {
    serde_json::from_value(serde_json::json!({
        "operation": "declare_cycle",
        "title": title,
        "outcome": "Implement the bounded cycle",
        "repository": "pisct",
        "specification_sections": [{"path":"P02","section_id":section_id}],
        "entry_conditions": ["Reviewed sequence"],
        "exit_evidence": ["Published candidate"],
        "handoff": "Next declaration"
    }))
    .unwrap()
}

fn revise_declaration(path: &str, section_id: &str) -> SequenceEditInput {
    serde_json::from_value(serde_json::json!({
        "operation": "revise_cycle",
        "path": path,
        "title": "Semantically revised declaration",
        "outcome": "Implement the revised bounded cycle",
        "repository": "pisct",
        "specification_sections": [{"path":"P02","section_id":section_id}],
        "entry_conditions": ["Rejected candidate retained"],
        "exit_evidence": ["Replacement candidate accepted"],
        "handoff": "Next declaration"
    }))
    .unwrap()
}

async fn specification_section(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
) -> String {
    let connection = service.store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id
             FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.document_id = section.document_id
             JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
             WHERE section.workspace_id = ? AND entity.canonical_path = 'P02'
               AND section.archived = 0
             ORDER BY section.ordinal LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .unwrap();
    rows.next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap()
}

async fn latest_revision(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    path: &str,
) -> String {
    let connection = service.store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT revision_path FROM coordination_document_revisions
             WHERE workspace_id = ? AND entity_path = ?
             ORDER BY revision_number DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .unwrap();
    rows.next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap()
}
