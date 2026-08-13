use super::support::*;
use super::*;
use crate::coordination::domain::DocumentRevisionId;
use crate::coordination::{
    path::{HierarchyPath, RevisionPath},
    renderer::render_sequence_candidate_markdown,
    role::control_contract::CoordinatorNextRequest,
    sequence::{FrozenSequenceCandidate, StoredSequenceDeclaration, validate_stored_graph},
};

fn independent_task_entries() -> Vec<(String, Vec<u8>)> {
    let mut entries = bootstrap_entries();
    entries.push((
        "tasks/P02-I01-S01-C01-T02-independent.md".into(),
        b"# P02/I01/S01/C01/T02 Independent\n\n## 01. Objective\n\nComplete independent work.\n"
            .to_vec(),
    ));
    entries
}

fn declaration(path: &str, title: &str) -> StoredSequenceDeclaration {
    StoredSequenceDeclaration {
        path: path.to_owned(),
        title: title.to_owned(),
        outcome: format!("Deliver {title}"),
        repository: "surgeist-agent".into(),
        specification_sections: vec!["P09-S06.2".into()],
        entry_conditions: vec!["Reviewed sequence".into()],
        exit_evidence: vec!["Focused checks pass".into()],
        handoff: "Return the bounded candidate".into(),
    }
}

async fn install_ready_cycles(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    sequence: &HierarchyPath,
) {
    let declarations = vec![
        declaration(&format!("{sequence}/C02"), "Second cycle"),
        declaration(&format!("{sequence}/C03"), "Third cycle"),
    ];
    let digest = validate_stored_graph(sequence, declarations.clone(), Vec::new())
        .expect("valid declaration graph")
        .as_str()
        .to_owned();
    let revision = RevisionPath::parse("P02/I01/S01/V01").expect("revision path");
    let markdown =
        render_sequence_candidate_markdown(sequence, 1, &revision, &digest, &declarations, &[]);
    let candidate = FrozenSequenceCandidate::new(
        sequence.clone(),
        1,
        revision,
        declarations.clone(),
        Vec::new(),
        markdown,
    )
    .expect("frozen candidate");
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_sequence_projection (
                 workspace_id, sequence_path, generation, sequence_digest,
                 declarations_json, edges_json, last_event_sequence
             ) VALUES (?, ?, 1, ?, ?, '[]', 1)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence.to_string()),
                Value::Text(digest.clone()),
                Value::Text(serde_json::to_string(&declarations).expect("declarations JSON")),
            ],
        )
        .await
        .expect("sequence projection");
    for declaration in &declarations {
        connection
            .sql_execute(
                "INSERT INTO coordination_sequence_declaration_projection (
                     workspace_id, sequence_path, cycle_path, declaration_json,
                     status, sequence_generation, sequence_digest,
                     materialized_cycle_generation, publication_basis_json,
                     last_event_sequence
                 ) VALUES (?, ?, ?, ?, 'declared', 1, ?, NULL, NULL, 1)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(sequence.to_string()),
                    Value::Text(declaration.path.clone()),
                    Value::Text(serde_json::to_string(declaration).expect("declaration JSON")),
                    Value::Text(digest.clone()),
                ],
            )
            .await
            .expect("declaration projection");
    }
    connection
        .sql_execute(
            "INSERT INTO coordination_sequence_candidate_projection (
                 workspace_id, sequence_path, generation, revision_id,
                 sequence_digest, candidate_json, review_status, last_event_sequence
             ) VALUES (?, ?, 1, ?, ?, ?, 'accepted', 1)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence.to_string()),
                Value::Text(DocumentRevisionId::generate().to_string()),
                Value::Text(digest),
                Value::Text(serde_json::to_string(&candidate).expect("candidate JSON")),
            ],
        )
        .await
        .expect("candidate projection");
}

async fn fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
) {
    let (repository, service, workspace_id, project) = submit_project_fixture_with_entries(
        include_bytes!("../../../.surgeist/checks.json"),
        independent_task_entries(),
    )
    .await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    install_ready_cycles(
        &service,
        &workspace_id,
        &HierarchyPath::parse("P02/I01/S01").expect("sequence"),
    )
    .await;
    (repository, service, workspace_id, project)
}

async fn inspect(
    service: &CoordinationService,
    repository: &SubmitRepository,
    scope: &HierarchyPath,
) -> serde_json::Value {
    let result = service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: scope.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("inspect legal work");
    serde_json::to_value(result.0).expect("inspect JSON")
}

async fn mutation_census(service: &CoordinationService) -> Vec<i64> {
    let connection = service.store.database.connect().expect("census connection");
    let mut census = Vec::new();
    for table in [
        "coordination_role_events",
        "coordination_assignments",
        "coordination_git_operations",
        "coordination_git_events",
        "coordination_sequence_events",
        "coordination_sequence_receipts",
    ] {
        let mut rows = connection
            .sql_query(
                &format!("SELECT COUNT(*) FROM {table}"),
                Vec::<Value>::new(),
            )
            .await
            .expect("census query");
        census.push(
            rows.next()
                .await
                .expect("census read")
                .expect("census row")
                .get::<i64>(0)
                .expect("census value"),
        );
    }
    census
}

#[tokio::test]
async fn inspect_returns_all_independent_tasks_and_ready_cycles() {
    verify_inspect_returns_all_independent_tasks_and_ready_cycles().await;
}

pub(crate) async fn verify_inspect_returns_all_independent_tasks_and_ready_cycles() {
    let (repository, service, _workspace_id, project) = fixture().await;
    let result = inspect(&service, &repository, &project).await;

    assert_eq!(result["mode"], "inspect");
    assert_eq!(result["checkout"]["disposition"], "inspected");
    assert_eq!(result["assignment"], serde_json::Value::Null);
    assert_eq!(
        result["eligible_tasks"]
            .as_array()
            .expect("eligible tasks")
            .iter()
            .map(|row| row["path"].as_str().expect("task path"))
            .collect::<Vec<_>>(),
        ["P02/I01/S01/C01/T01", "P02/I01/S01/C01/T02"]
    );
    assert_eq!(
        result["available_cycles"]
            .as_array()
            .expect("available cycles")
            .iter()
            .map(|row| row["path"].as_str().expect("cycle path"))
            .collect::<Vec<_>>(),
        ["P02/I01/S01/C02", "P02/I01/S01/C03"]
    );
}

#[tokio::test]
async fn inspect_is_no_write_and_never_silently_truncates() {
    verify_inspect_is_no_write_and_never_silently_truncates().await;
}

pub(crate) async fn verify_inspect_is_no_write_and_never_silently_truncates() {
    let (repository, service, _workspace_id, project) = fixture().await;
    let before = mutation_census(&service).await;
    let first = inspect(&service, &repository, &project).await;
    let second = inspect(&service, &repository, &project).await;

    assert_eq!(first, second);
    assert_eq!(mutation_census(&service).await, before);
    assert_eq!(first["eligible_tasks"].as_array().expect("tasks").len(), 2);
    assert_eq!(
        first["available_cycles"].as_array().expect("cycles").len(),
        2
    );
}

#[tokio::test]
async fn checkout_revalidates_exact_affordance_before_reservation() {
    verify_checkout_revalidates_exact_affordance_before_reservation().await;
}

pub(crate) async fn verify_checkout_revalidates_exact_affordance_before_reservation() {
    let (repository, service, _workspace_id, project) = fixture().await;
    let inspected = inspect(&service, &repository, &project).await;
    let selection: crate::coordination::role::control_contract::CheckoutSelectionInput =
        serde_json::from_value(
            inspected["eligible_tasks"][0]["checkout_request"]["selection"].clone(),
        )
        .expect("selection");
    let before = mutation_census(&service).await;
    let mut stale = serde_json::to_value(selection).expect("selection JSON");
    stale["eligibility_digest"] = serde_json::Value::String(format!("sha256:{}", "f".repeat(64)));
    let error = match service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Checkout {
                scope: project.to_string(),
                selection: serde_json::from_value(stale).expect("stale selection"),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Ok(_) => panic!("stale affordance must fail"),
        Err(error) => error,
    };
    let failure = tool_failure_json(error);

    assert!(matches!(
        failure["code"].as_str(),
        Some("stale_generation" | "action_unavailable")
    ));
    assert_eq!(mutation_census(&service).await, before);
}
