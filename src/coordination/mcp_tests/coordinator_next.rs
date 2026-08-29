use super::support::*;
use super::*;
use crate::coordination::domain::DocumentRevisionId;
use crate::coordination::{
    lifecycle::{
        CheckoutReceiptTestCorruption, corrupt_latest_checkout_receipt_for_test,
        sequence::specification_section_digest,
    },
    path::{HierarchyPath, RevisionPath},
    renderer::render_sequence_candidate_markdown,
    role::{FrozenSpecificationSectionTarget, control_contract::CoordinatorNextRequest},
    role_tests::{accept_initial_imported_planning, lifecycle_store_isolated},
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

fn declaration(
    path: &str,
    title: &str,
    specification_target: &FrozenSpecificationSectionTarget,
) -> StoredSequenceDeclaration {
    StoredSequenceDeclaration {
        path: path.to_owned(),
        title: title.to_owned(),
        outcome: format!("Deliver {title}"),
        repository: "pisct".into(),
        specification_sections: vec![specification_target.clone()],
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
    let specification_target =
        authoritative_specification_target(service, workspace_id, "P02").await;
    let declarations = vec![
        declaration(
            &format!("{sequence}/C02"),
            "Second cycle",
            &specification_target,
        ),
        declaration(
            &format!("{sequence}/C03"),
            "Third cycle",
            &specification_target,
        ),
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

async fn authoritative_specification_target(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    path: &str,
) -> FrozenSpecificationSectionTarget {
    let connection = service.store.database.connect().expect("connection");
    let document_path = HierarchyPath::parse(path).expect("specification document path");
    let (document_id, draft) = crate::coordination::planning_store::load_document(
        &connection,
        workspace_id,
        &document_path,
    )
    .await
    .expect("authoritative specification document");
    let section = draft
        .sections()
        .iter()
        .find(|section| !section.archived())
        .expect("active specification section");
    let basis_digest = draft
        .content_digest()
        .expect("specification document digest");
    let section_digest = specification_section_digest(
        section.parent_section_id().map(ToString::to_string),
        section.ordinal().get(),
        section.heading().as_str(),
        section.body().as_str(),
        section.kind(),
        section.archived(),
    )
    .expect("specification section digest");
    let mut rows = connection
        .sql_query(
            "SELECT revision_path
             FROM coordination_document_revisions
             WHERE workspace_id = ? AND document_id = ?
             ORDER BY revision_number DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(document_id.to_string()),
            ],
        )
        .await
        .expect("specification revision query");
    let revision_path = rows
        .next()
        .await
        .expect("specification revision read")
        .expect("published specification revision")
        .get::<String>(0)
        .expect("specification revision path");
    FrozenSpecificationSectionTarget {
        revision_path,
        section_id: section.section_id().to_string(),
        path: Some(document_path.to_string()),
        document_id: Some(document_id.to_string()),
        generation: Some(draft.generation()),
        basis_digest: Some(basis_digest.as_str().to_owned()),
        section_digest: Some(section_digest),
    }
}

async fn fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
) {
    let (repository, service, workspace_id, project) = submit_project_fixture_with_entries(
        include_bytes!("../../../.pisct/checks.json"),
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
    inspect_at_path(service, &repository.canonical_path(), scope).await
}

async fn inspect_at_path(
    service: &CoordinationService,
    repository_path: &std::path::Path,
    scope: &HierarchyPath,
) -> serde_json::Value {
    let result = service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: scope.to_string(),
            }),
            caller_metadata(repository_path),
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
async fn stale_materialization_cursor_is_retryable_and_recovers_from_sequence_inspection() {
    let (store, workspace_id, _project, repository, _actor) =
        crate::coordination::direct_reopen_tests::accepted_sequence_fixture(false).await;
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("coordination service");
    let repository_path = repository.path().canonicalize().expect("repository path");
    let sequence = HierarchyPath::parse("P02/I01/S01").expect("sequence path");
    let inspected = inspect_at_path(&service, &repository_path, &sequence).await;
    let available = inspected["available_cycles"]
        .as_array()
        .expect("available cycles");
    let stale_request = serde_json::from_value::<CoordinatorCreateRequest>(
        available[0]["materialize_request"].clone(),
    )
    .expect("materialization request");
    let requested_cursor = service
        .store
        .workspace_cursor(&workspace_id)
        .await
        .expect("requested workspace cursor");

    service
        .coordinator_create(
            Parameters(CoordinatorCreateRequest::Allocate {
                parent: None,
                title: "Independent cursor advance".into(),
                expected_workspace_cursor: requested_cursor,
                authorization: None,
            }),
            caller_metadata(&repository_path),
        )
        .await
        .expect("independent allocation advances cursor");
    let current_cursor = service
        .store
        .workspace_cursor(&workspace_id)
        .await
        .expect("current workspace cursor");
    let events_before_stale = service.store.event_count().await.expect("event count");
    let mutations_before_stale = mutation_census(&service).await;

    let stale = match service
        .coordinator_create(Parameters(stale_request), caller_metadata(&repository_path))
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("stale second materialization must fail"),
    };
    let stale = tool_failure_json(stale);
    assert_eq!(stale["code"], "stale_generation");
    assert_eq!(stale["retryable"], true);
    assert_eq!(stale["path"], "P02/I01/S01/C02");
    assert_eq!(stale["requested_cursor"], requested_cursor);
    assert_eq!(stale["current_cursor"], current_cursor);
    assert_eq!(
        stale["recovery"],
        serde_json::json!({"mode": "inspect", "scope": "P02/I01/S01"})
    );
    assert!(stale.get("expected_generation").is_none());
    assert!(stale.get("observed_generation").is_none());
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        events_before_stale,
        "stale materialization must not append an event"
    );
    assert_eq!(
        mutation_census(&service).await,
        mutations_before_stale,
        "stale materialization must not partially mutate role or sequence state"
    );
    assert_eq!(
        service
            .store
            .workspace_cursor(&workspace_id)
            .await
            .expect("workspace cursor after stale request"),
        current_cursor
    );

    let refreshed = inspect_at_path(&service, &repository_path, &sequence).await;
    let retry_request = refreshed["available_cycles"]
        .as_array()
        .expect("refreshed cycles")
        .iter()
        .find(|cycle| cycle["path"] == "P02/I01/S01/C02")
        .and_then(|cycle| cycle.get("materialize_request"))
        .cloned()
        .expect("fresh C02 materialization request");
    let retry_request = serde_json::from_value::<CoordinatorCreateRequest>(retry_request)
        .expect("typed fresh materialization request");
    let retry = service
        .coordinator_create(Parameters(retry_request), caller_metadata(&repository_path))
        .await
        .expect("fresh inspected materialization retry")
        .0;
    let CoordinatorCreateResult::CycleMaterialized(retry) = retry else {
        panic!("materialization retry returned allocation receipt");
    };
    assert_eq!(retry.path, "P02/I01/S01/C02");
    assert_eq!(retry.workspace_cursor, current_cursor + 1);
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

#[tokio::test]
async fn checkout_rejects_cursor_advanced_after_async_preparation_without_reservation() {
    use crate::coordination::mcp::{
        CheckoutPreTransactionInterleaving, with_checkout_pre_transaction_interleaving,
    };

    let (repository, service, _workspace_id, project) = fixture().await;
    let request = checkout_request(&service, &repository, &project).await;
    let before = mutation_census(&service).await;
    let result = with_checkout_pre_transaction_interleaving(
        CheckoutPreTransactionInterleaving::AdvanceAffordanceCursor,
        service.coordinator_next(
            Parameters(request),
            caller_metadata(&repository.canonical_path()),
        ),
    )
    .await;

    assert!(result.is_err(), "cursor-stale checkout must be rejected");
    let after = mutation_census(&service).await;
    assert_eq!(
        after[0],
        before[0] + 1,
        "only the interleaved role fact is new"
    );
    assert_eq!(
        after[1..],
        before[1..],
        "checkout wrote no reservation or receipt"
    );
}

#[tokio::test]
async fn checkout_rejects_sequence_readiness_changed_after_async_preparation_without_reservation() {
    use crate::coordination::mcp::{
        CheckoutPreTransactionInterleaving, with_checkout_pre_transaction_interleaving,
    };

    let (repository, service, _workspace_id, project) = fixture().await;
    let request = checkout_request(&service, &repository, &project).await;
    let before = mutation_census(&service).await;
    let result = with_checkout_pre_transaction_interleaving(
        CheckoutPreTransactionInterleaving::InvalidateSequenceReadiness {
            sequence_path: HierarchyPath::parse("P02/I01/S01").expect("sequence path"),
        },
        service.coordinator_next(
            Parameters(request),
            caller_metadata(&repository.canonical_path()),
        ),
    )
    .await;

    let error = match result {
        Ok(_) => panic!("readiness-stale checkout must be rejected"),
        Err(error) => error,
    };
    let failure = tool_failure_json(error);
    assert_eq!(
        failure["code"], "stale_generation",
        "readiness change must be the rejection cause: {failure}"
    );
    assert_eq!(
        mutation_census(&service).await,
        before,
        "checkout wrote no action, reservation, or receipt"
    );
}

#[tokio::test]
async fn checkout_exact_retry_returns_original_reserved_response_without_mutation() {
    verify_checkout_exact_retry_returns_original_reserved_response_without_mutation().await;
}

pub(crate) async fn verify_checkout_exact_retry_returns_original_reserved_response_without_mutation()
 {
    let (repository, service, _workspace_id, project) = fixture().await;
    let inspected = inspect(&service, &repository, &project).await;
    let selection = serde_json::from_value(
        inspected["eligible_tasks"][0]["checkout_request"]["selection"].clone(),
    )
    .expect("checkout selection");
    let request = CoordinatorNextRequest::Checkout {
        scope: project.to_string(),
        selection,
    };
    let metadata = caller_metadata(&repository.canonical_path());

    let original = service
        .coordinator_next(Parameters(request.clone()), metadata.clone())
        .await
        .expect("initial checkout")
        .0;
    let after_checkout = mutation_census(&service).await;
    let retry = service
        .coordinator_next(Parameters(request.clone()), metadata.clone())
        .await
        .expect("exact checkout retry")
        .0;

    assert_eq!(
        serde_json::to_vec(&retry).expect("retry bytes"),
        serde_json::to_vec(&original).expect("original bytes")
    );
    assert_eq!(mutation_census(&service).await, after_checkout);

    let mut changed = serde_json::to_value(request).expect("checkout request JSON");
    changed["selection"]["eligibility_digest"] =
        serde_json::Value::String(format!("sha256:{}", "e".repeat(64)));
    let changed = serde_json::from_value(changed).expect("changed checkout request");
    let changed_result = service
        .coordinator_next(Parameters(changed), metadata)
        .await;
    assert!(
        changed_result.is_err(),
        "changed checkout request must not collide with the exact receipt"
    );
    assert_eq!(mutation_census(&service).await, after_checkout);
}

#[tokio::test]
async fn checkout_transaction_rolls_back_before_commit_and_recovers_lost_ack() {
    use crate::coordination::transaction_boundary::{
        InterruptionPoint, MutationClassification, with_interruption,
    };

    for point in [
        InterruptionPoint::BeforeCommit,
        InterruptionPoint::AfterCommitBeforeAcknowledge,
    ] {
        let (repository, service, _workspace_id, project) = fixture().await;
        let request = checkout_request(&service, &repository, &project).await;
        let metadata = caller_metadata(&repository.canonical_path());
        let before = mutation_census(&service).await;

        let interrupted = with_interruption(
            MutationClassification::LifecycleCheckout,
            point,
            service.coordinator_next(Parameters(request.clone()), metadata.clone()),
        )
        .await;
        assert!(
            interrupted.is_err(),
            "{point:?} must suppress the acknowledgement"
        );

        if point == InterruptionPoint::BeforeCommit {
            assert_eq!(
                mutation_census(&service).await,
                before,
                "before-commit interruption must roll back reservation, action, receipt, and cursors"
            );
        }
        let committed = mutation_census(&service).await;
        let retry = service
            .coordinator_next(Parameters(request), metadata)
            .await
            .expect("an exact retry must recover a rollback or committed lost acknowledgement")
            .0;
        assert_eq!(
            serde_json::to_value(retry).expect("retry JSON")["checkout"]["disposition"],
            "reserved"
        );
        if point == InterruptionPoint::AfterCommitBeforeAcknowledge {
            assert_eq!(
                mutation_census(&service).await,
                committed,
                "lost-ack retry must return the committed receipt without another mutation"
            );
        }
    }
}

#[tokio::test]
async fn resumed_and_returned_checkout_roll_back_as_one_receipt_mutation() {
    use crate::coordination::transaction_boundary::{
        InterruptionPoint, MutationClassification, with_interruption,
    };

    for (outcome, disposition) in [
        (SubmissionOutcome::Blocked, "resumed"),
        (SubmissionOutcome::Returned, "reserved"),
    ] {
        let (repository, service, workspace_id, project) = fixture().await;
        let initial_request = checkout_request(&service, &repository, &project).await;
        let initial = checkout_result(&service, &repository, initial_request).await;
        let assignment = assignment_from_result(&service, &workspace_id, &initial).await;
        submit_outcome(&service, &assignment, outcome)
            .await
            .expect("prepare recovery state");
        let task = HierarchyPath::parse(&assignment.path).expect("recovery task");
        let request = checkout_request(&service, &repository, &task).await;
        let before = mutation_census(&service).await;
        let interrupted = with_interruption(
            MutationClassification::LifecycleCheckout,
            InterruptionPoint::BeforeCommit,
            service.coordinator_next(
                Parameters(request.clone()),
                caller_metadata(&repository.canonical_path()),
            ),
        )
        .await;
        assert!(interrupted.is_err());
        assert_eq!(mutation_census(&service).await, before);
        let retry = checkout_result(&service, &repository, request).await;
        assert_eq!(
            serde_json::to_value(retry).expect("recovery JSON")["checkout"]["disposition"],
            disposition
        );
    }
}

#[tokio::test]
async fn checkout_retry_rejects_canonical_substituted_receipt_result() {
    let (repository, service, _workspace_id, project) = fixture().await;
    let request = checkout_request(&service, &repository, &project).await;
    checkout_result(&service, &repository, request.clone()).await;

    let connection = service
        .store
        .database
        .connect()
        .expect("corruption connection");
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json FROM coordination_role_events
             WHERE command_kind = 'checkout_receipt_recorded'
             ORDER BY sequence DESC LIMIT 1",
            Vec::<Value>::new(),
        )
        .await
        .expect("receipt query");
    let row = rows
        .next()
        .await
        .expect("receipt read")
        .expect("receipt row");
    let sequence = row.get::<i64>(0).expect("receipt sequence");
    let mut payload =
        serde_json::from_str::<serde_json::Value>(&row.get::<String>(1).expect("receipt payload"))
            .expect("receipt payload JSON");
    let result_json = payload["receipt"]["result_json"]
        .as_str()
        .expect("stored result JSON");
    let mut substituted =
        serde_json::from_str::<serde_json::Value>(result_json).expect("stored result value");
    substituted["checkout"]["disposition"] = serde_json::json!("existing");
    substituted["checkout"]["reason"] = serde_json::json!("active_assignment");
    let substituted = serde_json::from_value::<
        crate::coordination::role::control_contract::CoordinatorNextResult,
    >(substituted)
    .expect("well-formed substituted result");
    payload["receipt"]["result_json"] = serde_json::Value::String(
        serde_json::to_string(&substituted).expect("canonical substituted result"),
    );
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("drop append-only guard for corruption fixture");
    connection
        .sql_execute(
            "UPDATE coordination_role_events SET payload_json = ? WHERE sequence = ?",
            vec![
                Value::Text(serde_json::to_string(&payload).expect("corrupt payload JSON")),
                Value::Integer(sequence),
            ],
        )
        .await
        .expect("install canonical substitution");

    assert!(
        service
            .coordinator_next(
                Parameters(request),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .is_err(),
        "canonical receipt substitution must fail closed before returning stored bytes"
    );
}

async fn checkout_request(
    service: &CoordinationService,
    repository: &SubmitRepository,
    scope: &HierarchyPath,
) -> CoordinatorNextRequest {
    let inspected = inspect(service, repository, scope).await;
    let selection = inspected["scope_action"]
        .get("checkout_request")
        .or_else(|| {
            inspected["eligible_tasks"]
                .as_array()
                .and_then(|tasks| tasks.first())
                .and_then(|task| task.get("checkout_request"))
        })
        .and_then(|request| request.get("selection"))
        .cloned()
        .expect("one checkout selection");
    CoordinatorNextRequest::Checkout {
        scope: scope.to_string(),
        selection: serde_json::from_value(selection).expect("typed checkout selection"),
    }
}

async fn checkout_result(
    service: &CoordinationService,
    repository: &SubmitRepository,
    request: CoordinatorNextRequest,
) -> crate::coordination::role::control_contract::CoordinatorNextResult {
    service
        .coordinator_next(
            Parameters(request),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("checkout")
        .0
}

async fn assignment_from_result(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    result: &crate::coordination::role::control_contract::CoordinatorNextResult,
) -> AssignmentView {
    let result = serde_json::to_value(result).expect("checkout result JSON");
    let path = HierarchyPath::parse(
        result["assignment"]["path"]
            .as_str()
            .expect("assignment path"),
    )
    .expect("assignment hierarchy path");
    let action = service
        .store
        .next_action(workspace_id, &path)
        .await
        .expect("current assignment action");
    service
        .store
        .assignment_view_for_action(&action)
        .await
        .expect("assignment view")
}

async fn assert_exact_retry_without_mutation(
    service: &CoordinationService,
    repository: &SubmitRepository,
    request: CoordinatorNextRequest,
) -> crate::coordination::role::control_contract::CoordinatorNextResult {
    let original = checkout_result(service, repository, request.clone()).await;
    let after_checkout = mutation_census(service).await;
    let retry = checkout_result(service, repository, request).await;
    assert_eq!(
        serde_json::to_vec(&retry).expect("retry bytes"),
        serde_json::to_vec(&original).expect("original bytes")
    );
    assert_eq!(mutation_census(service).await, after_checkout);
    original
}

#[tokio::test]
async fn checkout_exact_retries_preserve_resumed_and_returned_work_receipts() {
    verify_checkout_exact_retries_preserve_resumed_and_returned_work_receipts().await;
}

pub(crate) async fn verify_checkout_exact_retries_preserve_resumed_and_returned_work_receipts() {
    let (repository, service, workspace_id, project) = fixture().await;
    let initial_request = checkout_request(&service, &repository, &project).await;
    let historical_request = initial_request.clone();
    let initial = assert_exact_retry_without_mutation(&service, &repository, initial_request).await;
    let assignment = assignment_from_result(&service, &workspace_id, &initial).await;
    submit_outcome(&service, &assignment, SubmissionOutcome::Blocked)
        .await
        .expect("block assignment");
    let after_progress = mutation_census(&service).await;
    let historical_retry = checkout_result(&service, &repository, historical_request).await;
    assert_eq!(
        serde_json::to_vec(&historical_retry).expect("historical blocked retry bytes"),
        serde_json::to_vec(&initial).expect("initial reserved bytes"),
        "later blocked progress must not invalidate the original historical receipt"
    );
    assert_eq!(mutation_census(&service).await, after_progress);
    let task = HierarchyPath::parse(&assignment.path).expect("blocked task path");
    let resume_request = checkout_request(&service, &repository, &task).await;
    let resumed = assert_exact_retry_without_mutation(&service, &repository, resume_request).await;
    assert_eq!(
        serde_json::to_value(resumed).expect("resumed JSON")["checkout"]["disposition"],
        "resumed"
    );

    let (repository, service, workspace_id, project) = fixture().await;
    let initial_request = checkout_request(&service, &repository, &project).await;
    let historical_request = initial_request.clone();
    let initial = assert_exact_retry_without_mutation(&service, &repository, initial_request).await;
    let assignment = assignment_from_result(&service, &workspace_id, &initial).await;
    submit_outcome(&service, &assignment, SubmissionOutcome::Returned)
        .await
        .expect("return assignment");
    let after_progress = mutation_census(&service).await;
    let historical_retry = checkout_result(&service, &repository, historical_request).await;
    assert_eq!(
        serde_json::to_vec(&historical_retry).expect("historical returned retry bytes"),
        serde_json::to_vec(&initial).expect("initial reserved bytes"),
        "later returned progress must not invalidate the original historical receipt"
    );
    assert_eq!(mutation_census(&service).await, after_progress);
    let task = HierarchyPath::parse(&assignment.path).expect("returned task path");
    let retry_request = checkout_request(&service, &repository, &task).await;
    let retried = assert_exact_retry_without_mutation(&service, &repository, retry_request).await;
    let retried = serde_json::to_value(retried).expect("returned retry JSON");
    assert_eq!(retried["checkout"]["disposition"], "reserved");
    assert_eq!(
        retried["assignment"]["generation"].as_u64(),
        Some(assignment.generation + 1)
    );
}

#[tokio::test]
async fn checkout_receipt_survives_reopen_and_rejects_foreign_caller_collision() {
    verify_checkout_receipt_survives_reopen_and_rejects_foreign_caller_collision().await;
}

async fn corrupt_checkout_receipt(
    service: &CoordinationService,
    corruption: CheckoutReceiptTestCorruption,
) {
    corrupt_latest_checkout_receipt_for_test(&service.store.database, corruption)
        .await
        .expect("install coherent checkout receipt corruption");
}

#[tokio::test]
async fn corrupt_checkout_receipt_fails_closed_on_retry_rebuild_and_startup() {
    for corruption in [
        CheckoutReceiptTestCorruption::ResultDigest,
        CheckoutReceiptTestCorruption::AuthoritativeAction,
        CheckoutReceiptTestCorruption::RepositoryBasis,
        CheckoutReceiptTestCorruption::EligibilityDigest,
    ] {
        let root = std::env::temp_dir().join(format!(
            "pisct-checkout-receipt-corrupt-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).expect("corrupt receipt test directory");
        let database_path = root.join("coordination.db");
        let (store, workspace_id, project, repository) =
            lifecycle_store_isolated(&database_path).await;
        accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
        let service = CoordinationService::from_store(
            store,
            CoordinationServiceConfig {
                dashboard: DashboardInfo {
                    dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                    binding: "127.0.0.1:1".into(),
                    local_only: true,
                },
            },
        )
        .expect("corrupt receipt service");
        let caller_path = repository.path().canonicalize().expect("caller path");
        let inspected = service
            .coordinator_next(
                Parameters(CoordinatorNextRequest::Inspect {
                    scope: project.to_string(),
                }),
                caller_metadata(&caller_path),
            )
            .await
            .expect("persistent corruption inspect");
        let inspected = serde_json::to_value(inspected.0).expect("persistent inspect JSON");
        let request = CoordinatorNextRequest::Checkout {
            scope: project.to_string(),
            selection: serde_json::from_value(
                inspected["eligible_tasks"][0]["checkout_request"]["selection"].clone(),
            )
            .expect("persistent corruption selection"),
        };
        service
            .coordinator_next(Parameters(request.clone()), caller_metadata(&caller_path))
            .await
            .expect("persistent corruption checkout");
        corrupt_checkout_receipt(&service, corruption).await;
        let after_corruption = mutation_census(&service).await;

        let retry = service
            .coordinator_next(Parameters(request), caller_metadata(&caller_path))
            .await;
        assert!(retry.is_err(), "corrupt receipt retry must fail closed");
        assert_eq!(
            mutation_census(&service).await,
            after_corruption,
            "corrupt receipt retry must not mutate persisted state"
        );
        assert!(
            service.store.rebuild_projections().await.is_err(),
            "corrupt receipt rebuild must fail closed"
        );
        assert_eq!(
            mutation_census(&service).await,
            after_corruption,
            "corrupt receipt rebuild must fail before projection mutation"
        );
        drop(service);
        drop(repository);
        assert!(
            CoordinationStore::open_isolated(&database_path)
                .await
                .is_err(),
            "corrupt receipt startup must fail closed"
        );
        std::fs::remove_dir_all(root).expect("corrupt receipt test cleanup");
    }
}

pub(crate) async fn verify_checkout_receipt_survives_reopen_and_rejects_foreign_caller_collision() {
    let root = std::env::temp_dir().join(format!(
        "pisct-checkout-receipt-reopen-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("checkout receipt test directory");
    let database_path = root.join("coordination.db");
    let (store, workspace_id, project, repository) = lifecycle_store_isolated(&database_path).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("file-backed checkout service");
    let caller_path = repository.path().canonicalize().expect("caller path");
    let inspected = service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: project.to_string(),
            }),
            caller_metadata(&caller_path),
        )
        .await
        .expect("persistent inspect");
    let inspected = serde_json::to_value(inspected.0).expect("persistent inspect JSON");
    let request = CoordinatorNextRequest::Checkout {
        scope: project.to_string(),
        selection: serde_json::from_value(
            inspected["eligible_tasks"][0]["checkout_request"]["selection"].clone(),
        )
        .expect("persistent checkout selection"),
    };
    let original = service
        .coordinator_next(Parameters(request.clone()), caller_metadata(&caller_path))
        .await
        .expect("persistent checkout")
        .0;
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild projections with checkout receipt");
    drop(service);

    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .expect("reopen receipt store");
    let service = CoordinationService::from_store(
        reopened,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("reopened checkout service");
    let before_retry = mutation_census(&service).await;
    let retry = service
        .coordinator_next(Parameters(request.clone()), caller_metadata(&caller_path))
        .await
        .expect("checkout retry after reopen")
        .0;
    assert_eq!(
        serde_json::to_vec(&retry).expect("reopened retry bytes"),
        serde_json::to_vec(&original).expect("persistent original bytes")
    );
    assert_eq!(mutation_census(&service).await, before_retry);

    let foreign = SubmitRepository::new();
    foreign.write_policy(include_bytes!("../../../.pisct/checks.json"));
    foreign.commit_all("foreign checkout caller");
    let before_foreign = mutation_census(&service).await;
    let foreign_result = service
        .coordinator_next(
            Parameters(request),
            caller_metadata(&foreign.canonical_path()),
        )
        .await;
    assert!(
        foreign_result.is_err(),
        "foreign caller must not recover receipt"
    );
    assert_eq!(mutation_census(&service).await, before_foreign);

    drop(service);
    drop(repository);
    std::fs::remove_dir_all(root).expect("checkout receipt test cleanup");
}
