use super::support::*;
use super::*;
use crate::coordination::role::{
    FindingSeverityInput, PlanningReviewDispositionInput, PlanningReviewFindingInput,
    PlanningReviewReportInput,
};

pub(super) struct PlanningReviewFixture {
    pub(super) repository: SubmitRepository,
    pub(super) service: CoordinationService,
    pub(super) workspace_id: WorkspaceId,
    pub(super) project: HierarchyPath,
    pub(super) assignment: AssignmentView,
    pub(super) targets: Vec<(String, String)>,
}

pub(super) async fn planning_review_fixture() -> PlanningReviewFixture {
    planning_review_fixture_with_sections(1).await
}

pub(super) async fn planning_review_fixture_with_sections(
    section_count: usize,
) -> PlanningReviewFixture {
    assert!((1..=99).contains(&section_count));
    let mut entries = bootstrap_entries();
    let mut project_markdown = (1..=section_count)
        .map(|ordinal| {
            format!("## {ordinal:02}. Objective {ordinal}\n\nPlanning target {ordinal}.\n\n")
        })
        .fold(
            "# P02 Coordination Plane\n\n".to_owned(),
            |mut markdown, section| {
                markdown.push_str(&section);
                markdown
            },
        );
    project_markdown.pop();
    entries[0].1 = project_markdown.into_bytes();
    let (repository, service, workspace_id, project) = submit_project_fixture_with_entries(
        include_bytes!("../../../.surgeist/checks.json"),
        entries,
    )
    .await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("planning review action");
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("planning review checkout");
    let response = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("planning review prompt");
    assert!(response.structured_content.is_none());
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context = ContextDigest::parse(&assignment.context_digest).expect("assignment context");
    let (_, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &path, assignment.generation, &context)
        .await
        .expect("frozen planning prompt");
    let prompt: PromptEnvelope =
        serde_json::from_str(&frozen.prompt_json).expect("typed planning prompt");
    let targets = prompt
        .relevant_sections
        .into_iter()
        .map(|section| (section.revision_path, section.section_id))
        .collect();
    PlanningReviewFixture {
        repository,
        service,
        workspace_id,
        project,
        assignment,
        targets,
    }
}

pub(super) fn clean_report() -> PlanningReviewReportInput {
    PlanningReviewReportInput {
        disposition: PlanningReviewDispositionInput::Clean,
        findings: Vec::new(),
    }
}

pub(super) fn changes_report(targets: &[(String, String)]) -> PlanningReviewReportInput {
    PlanningReviewReportInput {
        disposition: PlanningReviewDispositionInput::ChangesRequested,
        findings: targets
            .iter()
            .enumerate()
            .map(
                |(index, (revision_path, section_id))| PlanningReviewFindingInput {
                    revision_path: revision_path.clone(),
                    section_id: section_id.clone(),
                    severity: if index == 0 {
                        FindingSeverityInput::High
                    } else {
                        FindingSeverityInput::Low
                    },
                    summary: format!("Finding {}", index + 1),
                    detail: format!("Detailed planning-review finding {}.", index + 1),
                },
            )
            .collect(),
    }
}

pub(super) async fn complete_planning_review(fixture: &PlanningReviewFixture) {
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    fixture
        .service
        .submit(
            CoordinatorSubmitRequest {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                context_digest: fixture.assignment.context_digest.clone(),
                outcome: SubmissionOutcome::Completed,
                summary: None,
                review_report: None,
            },
            &caller,
        )
        .await
        .expect("complete planning review");
}

pub(super) async fn submit_planning_decision(
    fixture: &PlanningReviewFixture,
    outcome: SubmissionOutcome,
    review_report: PlanningReviewReportInput,
) -> Result<OperationResult, ToolError> {
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    fixture
        .service
        .submit(
            CoordinatorSubmitRequest {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                context_digest: fixture.assignment.context_digest.clone(),
                outcome,
                summary: None,
                review_report: Some(review_report),
            },
            &caller,
        )
        .await
}

pub(super) async fn public_status(
    fixture: &PlanningReviewFixture,
    path: &str,
) -> serde_json::Value {
    let path = HierarchyPath::parse(path).expect("public review status path");
    let status = fixture
        .service
        .store
        .lifecycle_status(&fixture.workspace_id, &path)
        .await
        .expect("public review status");
    serde_json::to_value(status).expect("public review status JSON")
}

pub(super) async fn latest_role_event(
    fixture: &PlanningReviewFixture,
) -> (String, serde_json::Value) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("role event connection");
    let mut rows = connection
        .sql_query(
            "SELECT command_kind, payload_json FROM coordination_role_events
             WHERE workspace_id = ? ORDER BY workspace_sequence DESC LIMIT 1",
            vec![Value::Text(fixture.workspace_id.to_string())],
        )
        .await
        .expect("latest role event query");
    let row = rows
        .next()
        .await
        .expect("latest role event row")
        .expect("latest role event exists");
    (
        row.get::<String>(0).expect("role command kind"),
        serde_json::from_str(&row.get::<String>(1).expect("role payload"))
            .expect("role payload JSON"),
    )
}
