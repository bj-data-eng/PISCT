use std::collections::{BTreeMap, BTreeSet};

use turso::Value;

use super::{
    command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
    direct_reopen_storage,
    document::NormalizedPublishSnapshot,
    domain::{
        CanonicalRepositoryRoot, CommandId, ContentDigest, ContextDigest, PlanningSnapshotId,
        WorkspaceAllocationCursor, WorkspaceId, WorkspaceProvenanceKey,
    },
    lifecycle::{
        LifecycleError, StoredActionKind, sequence_materialization::AuthoredCycleMaterialization,
    },
    path::HierarchyPath,
    planning_review::NormalizedPlanningReviewReport,
    review_graph::{
        BoundaryReviewBasis, ReviewDecisionFact, ReviewDisposition, ReviewGraphFact,
        ReviewGraphMutation,
    },
    review_graph_storage,
    role::{
        CoordinatorCreateReference, CoordinatorEditRequest, LifecycleStageInput,
        PlanningReviewDispositionInput, PlanningReviewReportInput, PlanningSessionStateInput,
        SequenceEditInput, SpecificationSectionInput, SubmissionOutcome,
        control_contract::PredecessorPublicationInput,
        direct_reopen_contract::{CoordinatorReopenRequest, CoordinatorReopenResult},
    },
    role_tests::{
        PolicyRepository, checkout_lifecycle_action, complete_project,
        lifecycle_store_isolated_with_task_count, lifecycle_store_with_task_count_and_dependencies,
        lifecycle_unstarted_store_from_observed, record_not_applicable_lifecycle_verification,
        record_passed_lifecycle_verification_with_id, return_lifecycle_action_observed,
    },
    sequence::AuthoredSequenceEdits,
    sha256,
    store::CoordinationStore,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
    workflow::LifecycleStage,
};

async fn specification_section_binding(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &HierarchyPath,
) -> SpecificationSectionInput {
    let draft = store
        .read_document(workspace, path, 0, 1, 1)
        .await
        .expect("authored specification section readback");
    let section = draft
        .sections()
        .first()
        .expect("authored specification section");
    SpecificationSectionInput {
        path: path.to_string(),
        section_id: section.section_id().to_string(),
    }
}

async fn publish_guarded_planning_snapshot(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
    command: NormalizedPublishSnapshot,
) -> Result<super::store::CommandResult, LifecycleError> {
    let mut ignore_boundary = |_: &'static str| {};
    Box::pin(publish_guarded_planning_snapshot_observed(
        store,
        workspace,
        project,
        repository,
        command,
        &mut ignore_boundary,
    ))
    .await
}

async fn publish_guarded_planning_snapshot_observed(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
    command: NormalizedPublishSnapshot,
    observe_boundary: &mut dyn FnMut(&'static str),
) -> Result<super::store::CommandResult, LifecycleError> {
    let identity = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical planning repository identity");
    let runtime = store
        .workspace_for_repository(&identity.to_string_lossy())
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("planning repository is not registered".into()))?;
    let worktree = CanonicalRepositoryRoot::normalize(
        repository
            .path()
            .canonicalize()
            .expect("canonical planning worktree")
            .to_string_lossy(),
    )?;
    let session = store
        .open_planning_session(
            workspace,
            project,
            runtime.canonical_repository(),
            &worktree,
        )
        .await?;
    observe_boundary("planning-session-opened");
    let context_digest = ContextDigest::parse(&session.context_digest)?;
    let repository_basis_digest = ContentDigest::parse(&session.repository_basis_digest)?;
    let result = store
        .publish_planning_candidate(
            command,
            &session.session_id,
            session.generation,
            &context_digest,
            &repository_basis_digest,
        )
        .await?;
    observe_boundary("planning-candidate-published");
    Ok(result)
}

pub(super) async fn accepted_sequence_fixture(
    materialize_first: bool,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    WorkspaceProvenanceKey,
) {
    Box::pin(accepted_sequence_fixture_from(
        CoordinationStore::open_memory_isolated()
            .await
            .expect("sequence coordination store"),
        materialize_first,
    ))
    .await
}

async fn accepted_sequence_fixture_from(
    store: CoordinationStore,
    materialize_first: bool,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    WorkspaceProvenanceKey,
) {
    let mut ignore_boundary = |_: &'static str| {};
    Box::pin(accepted_sequence_fixture_from_mode(
        store,
        materialize_first,
        false,
        &mut ignore_boundary,
    ))
    .await
}

pub(super) async fn accepted_sequence_fixture_from_structured_observed(
    store: CoordinationStore,
    materialize_first: bool,
    observe_boundary: &mut dyn FnMut(&'static str),
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    WorkspaceProvenanceKey,
) {
    Box::pin(accepted_sequence_fixture_from_mode(
        store,
        materialize_first,
        true,
        observe_boundary,
    ))
    .await
}

async fn accepted_sequence_fixture_from_mode(
    store: CoordinationStore,
    materialize_first: bool,
    structured_acceptance: bool,
    observe_boundary: &mut dyn FnMut(&'static str),
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    WorkspaceProvenanceKey,
) {
    let (store, workspace, project, repository) = Box::pin(
        lifecycle_unstarted_store_from_observed(store, 1, false, observe_boundary),
    )
    .await;
    store
        .start_project_lifecycle(&workspace, &project)
        .await
        .expect("start imported sequence lifecycle");
    observe_boundary("lifecycle-started");
    let imported_review = store
        .next_action(&workspace, &project)
        .await
        .expect("initial imported planning review");
    return_lifecycle_action_observed(
        &store,
        &workspace,
        &repository,
        imported_review,
        0,
        observe_boundary,
    )
    .await;
    let sequence = HierarchyPath::parse("P02/I01/S01").expect("sequence path");
    let project_binding = specification_section_binding(&store, &workspace, &project).await;
    let initiative_binding = specification_section_binding(
        &store,
        &workspace,
        &HierarchyPath::parse("P02/I01").expect("initiative path"),
    )
    .await;
    let cursor = store
        .workspace_cursor(&workspace)
        .await
        .expect("workspace cursor");
    let operation = |value| serde_json::from_value::<SequenceEditInput>(value).unwrap();
    let declaration = |title: &str, binding: SpecificationSectionInput| {
        operation(serde_json::json!({
            "operation": "declare_cycle",
            "title": title,
            "outcome": "Implement the reviewed future cycle",
            "repository": "pisct",
            "specification_sections": [binding],
            "entry_conditions": ["Reviewed predecessor authority"],
            "exit_evidence": ["Published immutable candidate"],
            "handoff": "Next reviewed declaration"
        }))
    };
    let edits = AuthoredSequenceEdits::new(vec![
        declaration("Materialized reviewed cycle", project_binding),
        declaration("Future reviewed cycle", initiative_binding),
        operation(serde_json::json!({
            "operation": "add_predecessor",
            "cycle_path": "P02/I01/S01/C03",
            "depends_on": "P02/I01/S01/C02"
        })),
    ])
    .unwrap()
    .normalize(&sequence)
    .unwrap();
    store
        .edit_sequence(
            &workspace,
            &sequence,
            0,
            Some(cursor),
            edits,
            None,
            Vec::new(),
            Vec::new(),
        )
        .await
        .expect("reviewed sequence graph authoring");
    observe_boundary("sequence-edited");
    CoordinationCommandBoundary::new(store.clone())
        .publish_revision_in_workspace(
            &workspace,
            PublishDocumentRevision::new(sequence.to_string(), 1),
        )
        .await
        .expect("immutable sequence candidate");
    observe_boundary("sequence-revision-published");
    let connection = store
        .database
        .connect()
        .expect("sequence revision connection");
    let mut revision_rows = connection
        .sql_query(
            "SELECT revision_path FROM coordination_document_revisions
             WHERE workspace_id = ? AND entity_path = ?
             ORDER BY revision_number DESC LIMIT 1",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(sequence.to_string()),
            ],
        )
        .await
        .expect("latest sequence revision query");
    let sequence_revision = revision_rows
        .next()
        .await
        .unwrap()
        .expect("latest sequence revision")
        .get::<String>(0)
        .unwrap();
    drop(revision_rows);
    drop(connection);
    let accepted = store
        .latest_snapshot(&workspace, &project)
        .await
        .expect("imported planning snapshot");
    let mut revisions = accepted
        .revisions()
        .iter()
        .map(|(path, revision)| {
            if path == &sequence {
                sequence_revision.clone()
            } else {
                revision.to_string()
            }
        })
        .collect::<Vec<_>>();
    revisions.sort();
    publish_guarded_planning_snapshot_observed(
        &store,
        &workspace,
        &project,
        &repository,
        NormalizedPublishSnapshot::new(
            CommandId::generate(),
            workspace.clone(),
            store.core_workspace_cursor(&workspace).await.unwrap(),
            project.clone(),
            revisions
                .into_iter()
                .map(|path| super::path::RevisionPath::parse(&path).unwrap())
                .collect(),
        )
        .unwrap(),
        observe_boundary,
    )
    .await
    .expect("reviewed planning snapshot");
    if structured_acceptance {
        let review = store
            .next_action(&workspace, &project)
            .await
            .expect("structured sequence planning review");
        let context = checkout_lifecycle_action(&store, &repository, review.clone(), 200).await;
        observe_boundary("candidate-review-checked-out");
        let (checked_out, frozen) = store
            .current_action_for_request(
                &workspace,
                &review.target_path,
                review.generation,
                &context,
            )
            .await
            .expect("checked-out structured sequence planning review");
        record_not_applicable_lifecycle_verification(
            &store,
            &workspace,
            &repository,
            &checked_out,
            &frozen,
        )
        .await;
        observe_boundary("candidate-review-verification-recorded");
        store
            .transition_assignment(
                &workspace,
                &review.target_path,
                review.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete structured sequence planning review");
        observe_boundary("candidate-review-completed");
        let report = NormalizedPlanningReviewReport::for_submission(
            LifecycleStage::PlanningReview,
            SubmissionOutcome::Accepted,
            None,
            Some(PlanningReviewReportInput {
                disposition: PlanningReviewDispositionInput::Clean,
                findings: Vec::new(),
            }),
        )
        .expect("valid structured clean planning report")
        .expect("present structured clean planning report");
        store
            .transition_structured_planning_review(
                &workspace,
                &review.target_path,
                review.generation,
                &context,
                SubmissionOutcome::Accepted,
                report,
            )
            .await
            .expect("accept structured sequence planning review");
        observe_boundary("candidate-review-accepted");
    } else {
        complete_project(&store, &workspace, &project, &repository).await;
        transition_latest_accepted_sequence_candidates(&store, &workspace, &project).await;
    }
    let identity = repository.path().join(".git").canonicalize().unwrap();
    let runtime = store
        .workspace_for_repository(&identity.to_string_lossy())
        .await
        .unwrap()
        .unwrap();
    let actor = runtime.provenance_key().clone();

    if materialize_first {
        materialize_first_available_cycle(&store, &workspace, &sequence, &actor).await;
        observe_boundary("cycle-materialized");
    }

    (store, workspace, project, repository, actor)
}

async fn materialize_first_available_cycle(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    sequence: &HierarchyPath,
    actor: &WorkspaceProvenanceKey,
) {
    let available = store
        .sequence_availability(workspace, sequence)
        .await
        .expect("reviewed sequence availability")
        .into_iter()
        .next()
        .expect("first future cycle");
    assert_eq!(available.declaration.path, "P02/I01/S01/C02");
    let runtime = store
        .workspace_for_provenance(actor)
        .await
        .expect("materialization workspace lookup")
        .expect("materialization workspace");
    let authority = runtime.frozen_authority();
    store
        .materialize_cycle(
            AuthoredCycleMaterialization {
                actor_workspace: actor.clone(),
                path: HierarchyPath::parse(&available.declaration.path).unwrap(),
                expected_workspace_cursor: WorkspaceAllocationCursor::new(
                    store.workspace_cursor(workspace).await.unwrap(),
                )
                .unwrap(),
                authorization: CoordinatorCreateReference {
                    session_id: uuid::Uuid::now_v7().to_string(),
                    project_path: available.sequence_path.clone(),
                    generation: available.sequence_generation,
                    context_digest: available.sequence_digest.clone(),
                },
                sequence_path: sequence.clone(),
                sequence_generation: available.sequence_generation,
                sequence_digest: available.sequence_digest,
                predecessor_publications: available
                    .predecessor_publications
                    .into_iter()
                    .map(|receipt| PredecessorPublicationInput {
                        cycle_path: receipt.cycle_path,
                        cycle_generation: receipt.cycle_generation,
                        publication_receipt_id: receipt.publication_receipt_id,
                        remote: receipt.remote,
                        remote_main_commit: receipt.remote_main_commit,
                    })
                    .collect(),
                availability_digest: available.availability_digest,
            },
            authority.clone(),
            authority,
        )
        .await
        .expect("materialize reviewed declaration");
}

async fn transition_latest_accepted_sequence_candidates(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    project: &HierarchyPath,
) {
    let connection = store
        .database
        .connect()
        .expect("candidate acceptance connection");
    let mut rows = connection
        .sql_query(
            "SELECT planning.accepted_snapshot_id, MAX(event.sequence)
             FROM coordination_project_planning_projection planning
             JOIN coordination_role_events event
               ON event.workspace_id = planning.workspace_id
              AND event.command_kind IN (
                  'planning_snapshot_accepted',
                  'planning_snapshot_accepted_with_review'
              )
             WHERE planning.workspace_id = ? AND planning.project_path = ?
             GROUP BY planning.accepted_snapshot_id LIMIT 2",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("accepted sequence snapshot authority query");
    let row = rows
        .next()
        .await
        .unwrap()
        .expect("accepted sequence snapshot authority");
    let snapshot_id = PlanningSnapshotId::parse(row.get::<String>(0).unwrap()).unwrap();
    let event_sequence = u64::try_from(row.get::<i64>(1).unwrap()).unwrap();
    assert!(rows.next().await.unwrap().is_none());
    drop(rows);
    super::sequence_storage::transition_snapshot_candidates(
        &connection,
        workspace,
        &snapshot_id,
        true,
        event_sequence,
    )
    .await
    .expect("apply accepted sequence candidate projection");
}

pub(super) async fn completed_fixture(
    task_count: usize,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    WorkspaceProvenanceKey,
) {
    let (store, workspace, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(task_count, false).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let identity = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical repository identity");
    let actor = store
        .workspace_for_repository(&identity.to_string_lossy())
        .await
        .expect("workspace lookup")
        .expect("workspace runtime")
        .provenance_key()
        .clone();
    (store, workspace, project, repository, actor)
}

pub(super) async fn document_generations(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
) -> BTreeMap<String, u64> {
    let connection = store.database.connect().expect("generation connection");
    let mut rows = connection
        .sql_query(
            "SELECT entity.canonical_path,
                    COALESCE(
                        (
                            SELECT reopened.document_generation
                            FROM coordination_direct_reopen_document_projection AS reopened
                            WHERE reopened.workspace_id = entity.workspace_id
                              AND reopened.path = entity.canonical_path
                            ORDER BY reopened.last_event_sequence DESC LIMIT 1
                        ),
                        (
                            SELECT MAX(review.review_generation)
                            FROM coordination_review_receipt_projection AS review
                            WHERE review.workspace_id = entity.workspace_id
                              AND review.review_path = entity.canonical_path
                              AND review.disposition = 'accepted' AND review.current = 1
                        ),
                        0
                    )
             FROM coordination_entity_projection AS entity
             WHERE entity.workspace_id = ? AND entity.archived = 0
             ORDER BY entity.canonical_path",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("generation query");
    let mut generations = BTreeMap::new();
    while let Some(row) = rows.next().await.expect("generation row") {
        generations.insert(
            row.get::<String>(0).expect("generation path"),
            u64::try_from(row.get::<i64>(1).expect("generation value"))
                .expect("nonnegative generation"),
        );
    }
    generations
}

async fn canonical_document_generation(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &str,
) -> u64 {
    let connection = store.database.connect().expect("generation connection");
    let mut rows = connection
        .sql_query(
            "SELECT document.generation
             FROM coordination_document_projection AS document
             JOIN coordination_entity_projection AS entity
               ON entity.entity_id = document.entity_id
              AND entity.workspace_id = document.workspace_id
             WHERE document.workspace_id = ? AND entity.canonical_path = ?
             LIMIT 2",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("canonical generation query");
    let generation = u64::try_from(
        rows.next()
            .await
            .expect("canonical generation row")
            .expect("canonical document")
            .get::<i64>(0)
            .expect("canonical generation"),
    )
    .expect("nonnegative canonical generation");
    assert!(
        rows.next()
            .await
            .expect("canonical generation uniqueness")
            .is_none()
    );
    generation
}

async fn reopen(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    actor: &WorkspaceProvenanceKey,
    path: &str,
    generation: u64,
    reason: &str,
) -> CoordinatorReopenResult {
    store
        .direct_reopen(
            actor,
            workspace,
            CoordinatorReopenRequest {
                path: path.to_owned(),
                expected_generation: generation,
                reason: reason.to_owned(),
            },
        )
        .await
        .expect("direct reopen")
}

async fn current_review_receipt(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &str,
) -> (String, String, i64) {
    let connection = store.database.connect().expect("review connection");
    let mut rows = connection
        .sql_query(
            "SELECT receipt.receipt_id, receipt.action_id, action.generation
             FROM coordination_review_receipt_projection AS receipt
             JOIN coordination_action_projection AS action
               ON action.workspace_id = receipt.workspace_id
              AND action.action_id = receipt.action_id
             WHERE receipt.workspace_id = ? AND receipt.review_path = ?
               AND receipt.disposition = 'accepted' AND receipt.current = 1
               AND action.invalidated_sequence IS NULL
             LIMIT 2",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("review query");
    let row = rows
        .next()
        .await
        .expect("review row read")
        .unwrap_or_else(|| panic!("current review receipt for {path}"));
    let result = (
        row.get::<String>(0).expect("receipt identity"),
        row.get::<String>(1).expect("action identity"),
        row.get::<i64>(2).expect("action generation"),
    );
    assert!(
        rows.next().await.expect("review uniqueness").is_none(),
        "current review receipt must be unique"
    );
    result
}

pub(super) async fn durable_state(store: &CoordinationStore, workspace: &WorkspaceId) -> Vec<u8> {
    let connection = store.database.connect().expect("reopen connection");
    serde_json::to_vec(&serde_json::json!({
        "role": String::from_utf8(store.role_projection_bytes().await.expect("role bytes"))
            .expect("role UTF-8"),
        "review": String::from_utf8(
            review_graph_storage::projection_bytes(&store.database)
                .await
                .expect("review bytes")
        )
        .expect("review UTF-8"),
        "reopen": String::from_utf8(
            direct_reopen_storage::projection_bytes(&connection)
                .await
                .expect("reopen bytes")
        )
        .expect("reopen UTF-8"),
        "sequence": String::from_utf8(
            super::sequence_storage::projection_snapshot_bytes(&connection)
                .await
                .expect("sequence bytes")
        )
        .expect("sequence UTF-8"),
        "documents": document_generations(store, workspace).await,
    }))
    .expect("durable state")
}

async fn projection_state_without_role_events(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
) -> Vec<u8> {
    let connection = store.database.connect().expect("projection connection");
    serde_json::to_vec(&serde_json::json!({
        "assignments": String::from_utf8(
            store
                .assignment_projection_bytes()
                .await
                .expect("assignment projection bytes")
        )
        .expect("assignment projection UTF-8"),
        "review": String::from_utf8(
            review_graph_storage::projection_bytes(&store.database)
                .await
                .expect("review bytes")
        )
        .expect("review UTF-8"),
        "reopen": String::from_utf8(
            direct_reopen_storage::projection_bytes(&connection)
                .await
                .expect("reopen bytes")
        )
        .expect("reopen UTF-8"),
        "sequence": String::from_utf8(
            super::sequence_storage::projection_snapshot_bytes(&connection)
                .await
                .expect("sequence bytes")
        )
        .expect("sequence UTF-8"),
        "documents": document_generations(store, workspace).await,
    }))
    .expect("projection state")
}

async fn action_prerequisites(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    action_id: &str,
) -> (u64, Vec<(String, String)>) {
    let connection = store.database.connect().expect("prerequisite connection");
    let mut set_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_action_prerequisite_set_projection
             WHERE workspace_id = ? AND action_id = ?",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await
        .expect("prerequisite set count query");
    let set_count = u64::try_from(
        set_rows
            .next()
            .await
            .expect("prerequisite set count row")
            .expect("prerequisite set count")
            .get::<i64>(0)
            .expect("prerequisite set count value"),
    )
    .expect("nonnegative prerequisite set count");
    let mut rows = connection
        .sql_query(
            "SELECT prerequisite_path, prerequisite_receipt_id
             FROM coordination_action_prerequisite_projection
             WHERE workspace_id = ? AND action_id = ?
             ORDER BY prerequisite_path",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await
        .expect("prerequisite query");
    let mut prerequisites = Vec::new();
    while let Some(row) = rows.next().await.expect("prerequisite row") {
        prerequisites.push((
            row.get::<String>(0).expect("prerequisite path"),
            row.get::<String>(1).expect("prerequisite receipt"),
        ));
    }
    (set_count, prerequisites)
}

async fn latest_project_finalization_action_id(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    project: &str,
) -> String {
    let connection = store.database.connect().expect("finalization connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ?
               AND lifecycle_stage = 'project_finalization'
             ORDER BY generation DESC, action_id LIMIT 1",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(project.to_owned()),
            ],
        )
        .await
        .expect("finalization action query");
    rows.next()
        .await
        .expect("finalization action row")
        .expect("finalization action exists")
        .get::<String>(0)
        .expect("finalization action id")
}

async fn accept_reseeded_review(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    action_id: &str,
    ordinal: usize,
) -> String {
    let connection = store
        .database
        .connect()
        .expect("reseeded review connection");
    let action = super::lifecycle::read_action(&connection, action_id)
        .await
        .expect("reseeded review action");
    assert_eq!(action.action, StoredActionKind::Review);
    let prerequisites = super::lifecycle::freeze_action_prerequisites(&connection, &action)
        .await
        .expect("fresh reconciliation prerequisites");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace.clone(),
            format!("direct-reopen-checkout-{ordinal}"),
            ReviewGraphFact::ActionPrerequisites(prerequisites.clone()),
        )
        .expect("reseeded checkout mutation"),
    )
    .await
    .expect("persist fresh reconciliation prerequisites");
    let basis = BoundaryReviewBasis::freeze(
        action.target_path.to_string(),
        action.generation,
        prerequisites.prerequisites,
        sha256::digest_hex(format!("reconciliation-git-{ordinal}").as_bytes()),
    )
    .expect("fresh reconciliation basis");
    let receipt_id = sha256::digest_hex(
        format!("reconciliation-receipt:{ordinal}:{}", action.action_id).as_bytes(),
    );
    let decision = ReviewDecisionFact::new(
        action.action_id,
        basis,
        ReviewDisposition::Accepted,
        receipt_id.clone(),
        sha256::digest_hex(format!("reconciliation-evidence-{ordinal}").as_bytes()),
        Vec::new(),
    )
    .expect("fresh reconciliation decision");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace.clone(),
            format!("direct-reopen-accept-{ordinal}"),
            ReviewGraphFact::ReviewDecision(decision),
        )
        .expect("reseeded acceptance mutation"),
    )
    .await
    .expect("persist fresh reconciliation acceptance");
    receipt_id
}

async fn reseeded_review_action_id(
    store: &CoordinationStore,
    result: &CoordinatorReopenResult,
    path: &str,
) -> String {
    let connection = store
        .database
        .connect()
        .expect("reseeded action connection");
    let mut matches = Vec::new();
    for row in result
        .reseeded_actions
        .iter()
        .filter(|row| row.path == path)
    {
        let action = super::lifecycle::read_action(&connection, &row.action_id)
            .await
            .expect("reseeded action");
        if action.action == StoredActionKind::Review
            && matches!(
                action.stage,
                LifecycleStage::TaskReview
                    | LifecycleStage::HolisticCycleReview
                    | LifecycleStage::InitiativeReview
                    | LifecycleStage::ProjectReview
            )
        {
            matches.push(row.action_id.clone());
        }
    }
    assert_eq!(matches.len(), 1, "one reseeded review action for {path}");
    matches.pop().expect("reseeded review action identity")
}

async fn corrupt_direct_reopen_replacement_event(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    corruption: &str,
) {
    let connection = store.database.connect().expect("corruption connection");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("drop immutable-event update trigger");
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("direct reopen event query");
    let mut payload = serde_json::from_str::<serde_json::Value>(
        &rows
            .next()
            .await
            .expect("direct reopen event row")
            .expect("direct reopen event")
            .get::<String>(0)
            .expect("direct reopen payload"),
    )
    .expect("direct reopen payload JSON");
    assert!(
        rows.next()
            .await
            .expect("direct reopen event uniqueness")
            .is_none()
    );
    let replacements = payload["replacement_actions"]
        .as_array_mut()
        .expect("replacement action array");
    assert!(replacements.len() >= 2);
    match corruption {
        "omission" => {
            replacements.pop();
        }
        "duplicate" => replacements[1] = replacements[0].clone(),
        "later_state" => replacements[0]["state"] = serde_json::json!("accepted"),
        "substitution" => replacements[0]["precedence"] = serde_json::json!(4_096),
        _ => unreachable!("closed event corruption"),
    }
    connection
        .sql_execute(
            "UPDATE coordination_role_events SET payload_json = ?
             WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
            vec![
                Value::Text(serde_json::to_string(&payload).expect("corrupt payload JSON")),
                Value::Text(workspace.to_string()),
            ],
        )
        .await
        .expect("corrupt direct reopen event");
}

async fn assert_exact_action_currentness(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    result: &CoordinatorReopenResult,
) -> BTreeSet<String> {
    assert_eq!(
        result.invalidated_reviews.len(),
        result.reseeded_actions.len(),
        "every invalidated action must have one fresh replacement"
    );
    let connection = store.database.connect().expect("action connection");
    let mut stages = BTreeSet::new();
    for row in &result.invalidated_reviews {
        let mut actions = connection
            .sql_query(
                "SELECT lifecycle_stage, state FROM coordination_action_projection
                 WHERE workspace_id = ? AND action_id = ?
                   AND invalidated_sequence IS NOT NULL LIMIT 2",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(row.action_id.clone()),
                ],
            )
            .await
            .expect("invalidated action query");
        let action = actions
            .next()
            .await
            .expect("invalidated action row")
            .expect("invalidated action");
        stages.insert(action.get::<String>(0).expect("lifecycle stage"));
        assert_eq!(action.get::<String>(1).expect("returned state"), "returned");
        assert!(
            actions
                .next()
                .await
                .expect("invalidated action uniqueness")
                .is_none()
        );
        if let Some(receipt_id) = &row.receipt_id {
            let mut receipts = connection
                .sql_query(
                    "SELECT current FROM coordination_review_receipt_projection
                     WHERE workspace_id = ? AND receipt_id = ? LIMIT 2",
                    vec![
                        Value::Text(workspace.to_string()),
                        Value::Text(receipt_id.clone()),
                    ],
                )
                .await
                .expect("invalidated receipt query");
            assert_eq!(
                receipts
                    .next()
                    .await
                    .expect("invalidated receipt row")
                    .expect("invalidated receipt")
                    .get::<i64>(0)
                    .expect("receipt currentness"),
                0
            );
            assert!(
                receipts
                    .next()
                    .await
                    .expect("invalidated receipt uniqueness")
                    .is_none()
            );
        }
    }
    for row in &result.reseeded_actions {
        let mut actions = connection
            .sql_query(
                "SELECT state, generation FROM coordination_action_projection
                 WHERE workspace_id = ? AND action_id = ?
                   AND invalidated_sequence IS NULL LIMIT 2",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(row.action_id.clone()),
                ],
            )
            .await
            .expect("reseeded action query");
        let action = actions
            .next()
            .await
            .expect("reseeded action row")
            .expect("reseeded action");
        assert_eq!(action.get::<String>(0).expect("pending state"), "pending");
        assert_eq!(
            u64::try_from(action.get::<i64>(1).expect("action generation"))
                .expect("nonnegative action generation"),
            row.action_generation
        );
        assert!(
            actions
                .next()
                .await
                .expect("reseeded action uniqueness")
                .is_none()
        );
        let mut prerequisites = connection
            .sql_query(
                "SELECT prerequisite_receipt_id
                 FROM coordination_action_prerequisite_projection
                 WHERE workspace_id = ? AND action_path = ?
                   AND action_generation = ? AND action_id = ?
                 ORDER BY prerequisite_receipt_id",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(row.path.clone()),
                    Value::Integer(
                        i64::try_from(row.action_generation).expect("SQL action generation"),
                    ),
                    Value::Text(row.action_id.clone()),
                ],
            )
            .await
            .expect("reseeded prerequisite query");
        let mut waits_for = Vec::new();
        while let Some(prerequisite) = prerequisites
            .next()
            .await
            .expect("reseeded prerequisite row")
        {
            waits_for.push(
                prerequisite
                    .get::<String>(0)
                    .expect("prerequisite receipt identity"),
            );
        }
        assert_eq!(waits_for, row.waits_for);
    }
    stages
}

pub(super) mod scope {
    use super::*;

    #[tokio::test]
    async fn planning_return_and_reopen_preserve_immutable_generation_history() {
        let (store, workspace, project, repository, actor) = completed_fixture(1).await;
        let selected = "P02/I01/S01/C01/T01";
        let generation = document_generations(&store, &workspace).await[selected];
        let reopened = reopen(
            &store,
            &workspace,
            &actor,
            selected,
            generation,
            "open selected closure for unified project planning",
        )
        .await;
        let identity = repository.path().join(".git").canonicalize().unwrap();
        let runtime = store
            .workspace_for_repository(&identity.to_string_lossy())
            .await
            .unwrap()
            .unwrap();
        let worktree = CanonicalRepositoryRoot::normalize(
            repository.path().canonicalize().unwrap().to_string_lossy(),
        )
        .expect("canonical planning worktree");
        let session = store
            .open_planning_session(
                &workspace,
                &project,
                runtime.canonical_repository(),
                &worktree,
            )
            .await
            .expect("direct-reopen planning session");
        assert_eq!(session.state, PlanningSessionStateInput::Drafting);
        assert_eq!(session.opened_stage, LifecycleStageInput::Complete);

        let (returned, _) = store
            .return_planning_session(
                &workspace,
                &project,
                &session.session_id,
                session.generation,
                &super::super::domain::ContextDigest::parse(&session.context_digest).unwrap(),
                runtime.canonical_repository(),
                &worktree,
            )
            .await
            .expect("return direct-reopen planning session");
        assert_eq!(returned.state, PlanningSessionStateInput::Returned);
        assert_eq!(
            canonical_document_generation(&store, &workspace, selected).await,
            reopened.to_generation,
            "return must preserve the immutable reopened generation"
        );
        store
            .rebuild_projections()
            .await
            .expect("replay direct-reopen planning return");
        let connection = store.database.connect().expect("history connection");
        let mut rows = connection
            .sql_query(
                "SELECT state FROM coordination_planning_session_history
                 WHERE workspace_id = ? AND session_id = ? ORDER BY event_sequence",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(session.session_id),
                ],
            )
            .await
            .expect("planning history query");
        let mut states = Vec::new();
        while let Some(row) = rows.next().await.expect("history row") {
            states.push(row.get::<String>(0).expect("history state"));
        }
        assert_eq!(states, ["drafting", "returned"]);
    }

    #[tokio::test]
    async fn direct_task_reopen_rejects_old_canonical_authoring_basis() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
        let selected = "P02/I01/S01/C01/T01";
        let prior_canonical = canonical_document_generation(&store, &workspace, selected).await;
        let generation = document_generations(&store, &workspace).await[selected];
        let result = reopen(
            &store,
            &workspace,
            &actor,
            selected,
            generation,
            "advance the selected canonical authoring basis",
        )
        .await;

        assert_eq!(
            canonical_document_generation(&store, &workspace, selected).await,
            result.to_generation,
            "direct reopen must advance the canonical selected document generation"
        );
        let stale_edit = serde_json::from_value::<CoordinatorEditRequest>(serde_json::json!({
            "path": selected,
            "expected_generation": prior_canonical,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 1,
                "heading": "Reopened task",
                "body": "Author only from the reopened generation.",
                "section_kind": "objective"
            }]
        }))
        .expect("stale edit request");
        let before_stale = store.event_count().await.expect("event count");
        assert!(
            CoordinationCommandBoundary::new(store.clone())
                .edit_in_workspace(&workspace, stale_edit)
                .await
                .is_err(),
            "the pre-reopen canonical generation must be stale"
        );
        assert_eq!(
            store.event_count().await.expect("event count"),
            before_stale,
            "a stale pre-reopen edit must write nothing"
        );

        let reopened_edit = serde_json::from_value::<CoordinatorEditRequest>(serde_json::json!({
            "path": selected,
            "expected_generation": result.to_generation,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 1,
                "heading": "Reopened task",
                "body": "Author only from the reopened generation.",
                "section_kind": "objective"
            }]
        }))
        .expect("reopened edit request");
        CoordinationCommandBoundary::new(store.clone())
            .edit_in_workspace(&workspace, reopened_edit)
            .await
            .expect("reopened generation authoring");
        assert_eq!(
            canonical_document_generation(&store, &workspace, selected).await,
            result.to_generation + 1
        );
    }

    #[tokio::test]
    async fn direct_task_reopen_rejects_old_canonical_publication_basis() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
        let selected = "P02/I01/S01/C01/T01";
        let prior_canonical = canonical_document_generation(&store, &workspace, selected).await;
        let generation = document_generations(&store, &workspace).await[selected];
        let result = reopen(
            &store,
            &workspace,
            &actor,
            selected,
            generation,
            "advance the selected canonical publication basis",
        )
        .await;
        let boundary = CoordinationCommandBoundary::new(store.clone());
        let before_stale = store.event_count().await.expect("event count");
        assert!(
            boundary
                .publish_revision_in_workspace(
                    &workspace,
                    PublishDocumentRevision::new(selected.into(), prior_canonical),
                )
                .await
                .is_err(),
            "the pre-reopen canonical generation must not publish"
        );
        assert_eq!(
            store.event_count().await.expect("event count"),
            before_stale,
            "a stale pre-reopen publication must write nothing"
        );
        boundary
            .publish_revision_in_workspace(
                &workspace,
                PublishDocumentRevision::new(selected.into(), result.to_generation),
            )
            .await
            .expect("publish reopened generation");
    }

    #[tokio::test]
    async fn direct_pict_reopen_advances_only_selected_generation() {
        for selected in ["P02", "P02/I01", "P02/I01/S01/C01", "P02/I01/S01/C01/T01"] {
            let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
            let before = document_generations(&store, &workspace).await;
            let generation = before[selected];

            let result = reopen(
                &store,
                &workspace,
                &actor,
                selected,
                generation,
                "reuse the selected closed generation",
            )
            .await;

            assert_eq!(result.path, selected);
            assert_eq!(result.from_generation, generation);
            assert_eq!(result.to_generation, generation + 1);
            let after = document_generations(&store, &workspace).await;
            for (path, prior) in before {
                assert_eq!(
                    after[&path],
                    prior + u64::from(path == selected),
                    "only the selected document generation may advance for {selected}"
                );
            }
            assert!(
                result
                    .opened_reconciliation
                    .iter()
                    .all(|opened| after[&opened.path] == opened.document_generation),
                "ancestor reconciliation must retain its document generations"
            );
            let stages = assert_exact_action_currentness(&store, &workspace, &result).await;
            assert!(
                stages.contains("generated_planning_snapshot")
                    && stages.contains("authorized_publication"),
                "project generation and publication currentness must be invalidated"
            );
        }
    }

    #[tokio::test]
    async fn direct_task_reopen_preserves_unaffected_sibling_receipts() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
        let selected = "P02/I01/S01/C01/T01";
        let sibling = "P02/I01/S01/C01/T02";
        let sibling_before = current_review_receipt(&store, &workspace, sibling).await;
        let generation = document_generations(&store, &workspace).await[selected];

        let result = reopen(
            &store,
            &workspace,
            &actor,
            selected,
            generation,
            "reuse one task without repeating its sibling",
        )
        .await;

        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before,
            "unaffected sibling review evidence must retain exact identity"
        );
        assert!(
            result
                .invalidated_reviews
                .iter()
                .all(|row| row.path != sibling),
            "the sibling action and receipt must not join the selected closure"
        );
        assert!(result.retained_sibling_receipt_count >= 1);
    }

    #[tokio::test]
    async fn reopened_task_recloses_with_fresh_ordered_ancestor_receipts_once() {
        let root = std::env::temp_dir().join(format!(
            "pisct-direct-reopen-reclosure-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).expect("reclosure test directory");
        let database_path = root.join("coordination.db");
        let (store, workspace, project, repository) =
            lifecycle_store_isolated_with_task_count(&database_path, 2).await;
        complete_project(&store, &workspace, &project, &repository).await;
        let identity = repository
            .path()
            .join(".git")
            .canonicalize()
            .expect("canonical repository identity");
        let actor = store
            .workspace_for_repository(&identity.to_string_lossy())
            .await
            .expect("workspace lookup")
            .expect("workspace runtime")
            .provenance_key()
            .clone();
        let selected = "P02/I01/S01/C01/T01";
        let sibling = "P02/I01/S01/C01/T02";
        let cycle = "P02/I01/S01/C01";
        let initiative = "P02/I01";
        let project_path = "P02";
        let selected_before = current_review_receipt(&store, &workspace, selected).await;
        let sibling_before = current_review_receipt(&store, &workspace, sibling).await;
        let cycle_before = current_review_receipt(&store, &workspace, cycle).await;
        let initiative_before = current_review_receipt(&store, &workspace, initiative).await;
        let project_before = current_review_receipt(&store, &workspace, project_path).await;

        let result = reopen(
            &store,
            &workspace,
            &actor,
            selected,
            document_generations(&store, &workspace).await[selected],
            "reconcile one changed task through fresh ancestor receipts",
        )
        .await;

        for action in &result.reseeded_actions {
            assert_eq!(
                action_prerequisites(&store, &workspace, &action.action_id).await,
                (0, Vec::new()),
                "a pending replacement must not freeze invalidated receipt authority"
            );
        }

        let selected_action = reseeded_review_action_id(&store, &result, selected).await;
        let cycle_action = reseeded_review_action_id(&store, &result, cycle).await;
        let initiative_action = reseeded_review_action_id(&store, &result, initiative).await;
        let project_action = reseeded_review_action_id(&store, &result, project_path).await;
        let selected_receipt =
            accept_reseeded_review(&store, &workspace, &selected_action, 1).await;
        let cycle_receipt = accept_reseeded_review(&store, &workspace, &cycle_action, 2).await;
        let initiative_receipt =
            accept_reseeded_review(&store, &workspace, &initiative_action, 3).await;
        let project_receipt = accept_reseeded_review(&store, &workspace, &project_action, 4).await;

        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before,
            "the unaffected sibling must retain its exact accepted receipt"
        );

        let selected_after = current_review_receipt(&store, &workspace, selected).await;
        let cycle_after = current_review_receipt(&store, &workspace, cycle).await;
        let initiative_after = current_review_receipt(&store, &workspace, initiative).await;
        let project_after = current_review_receipt(&store, &workspace, project_path).await;
        assert_eq!(selected_after.0, selected_receipt);
        assert_eq!(cycle_after.0, cycle_receipt);
        assert_eq!(initiative_after.0, initiative_receipt);
        assert_eq!(project_after.0, project_receipt);
        for (prior, fresh) in [
            (&selected_before, &selected_after),
            (&cycle_before, &cycle_after),
            (&initiative_before, &initiative_after),
            (&project_before, &project_after),
        ] {
            assert_ne!(
                prior.0, fresh.0,
                "reconciliation must issue a fresh receipt"
            );
        }
        assert_eq!(
            action_prerequisites(&store, &workspace, &selected_after.1).await,
            (1, Vec::new()),
            "task review freezes its empty prerequisite closure exactly once"
        );
        assert_eq!(
            action_prerequisites(&store, &workspace, &cycle_after.1).await,
            (
                1,
                vec![
                    (selected.into(), selected_after.0.clone()),
                    (sibling.into(), sibling_before.0.clone()),
                ],
            ),
            "cycle review freezes fresh changed-task and retained-sibling receipts in path order"
        );
        assert_eq!(
            action_prerequisites(&store, &workspace, &initiative_after.1).await,
            (1, vec![(cycle.into(), cycle_after.0.clone())]),
            "initiative review freezes only the fresh cycle receipt"
        );
        assert_eq!(
            action_prerequisites(&store, &workspace, &project_after.1).await,
            (
                1,
                vec![
                    (
                        project_path.into(),
                        latest_project_finalization_action_id(&store, &workspace, project_path,)
                            .await,
                    ),
                    (initiative.into(), initiative_after.0.clone()),
                ],
            ),
            "project review freezes exact finalization and fresh initiative evidence"
        );

        direct_reopen_storage::validate_read_only(
            &store.database.connect().expect("validation connection"),
        )
        .await
        .expect("later authorized lifecycle state validates against reopen history");
        let committed = durable_state(&store, &workspace).await;
        drop(store);

        let reopened = CoordinationStore::open_isolated(&database_path)
            .await
            .expect("reopen after fresh reconciliation");
        assert_eq!(durable_state(&reopened, &workspace).await, committed);
        reopened
            .rebuild_projections()
            .await
            .expect("full rebuild after fresh reconciliation");
        assert_eq!(durable_state(&reopened, &workspace).await, committed);
        drop(reopened);
        drop(repository);
        std::fs::remove_dir_all(root).expect("remove reclosure test directory");
    }
}

pub(super) mod reclosure {
    use super::*;

    async fn accept_reopened_planning(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
        project: &HierarchyPath,
        repository: &PolicyRepository,
        path: &HierarchyPath,
        _generation: u64,
        ordinal: usize,
    ) {
        let connection = store.database.connect().expect("document connection");
        let mut generation_rows = connection
            .sql_query(
                "SELECT document.generation
                 FROM coordination_document_projection AS document
                 JOIN coordination_entity_projection AS entity
                   ON entity.entity_id = document.entity_id
                 WHERE document.workspace_id = ? AND entity.canonical_path = ?",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(path.to_string()),
                ],
            )
            .await
            .expect("document generation query");
        let document_generation = u64::try_from(
            generation_rows
                .next()
                .await
                .unwrap()
                .expect("document generation")
                .get::<i64>(0)
                .unwrap(),
        )
        .unwrap();
        drop(generation_rows);
        drop(connection);
        CoordinationCommandBoundary::new(store.clone())
            .publish_revision_in_workspace(
                workspace,
                PublishDocumentRevision::new(path.to_string(), document_generation),
            )
            .await
            .expect("fresh immutable reopened revision");
        let accepted = store
            .latest_snapshot(workspace, project)
            .await
            .expect("accepted planning snapshot");
        let connection = store.database.connect().expect("revision connection");
        let mut rows = connection
            .sql_query(
                "SELECT revision_path FROM coordination_document_revisions
                 WHERE workspace_id = ? AND entity_path = ?
                 ORDER BY revision_number DESC LIMIT 1",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(path.to_string()),
                ],
            )
            .await
            .expect("reopened revision query");
        let revision_path = rows
            .next()
            .await
            .unwrap()
            .expect("reopened revision")
            .get::<String>(0)
            .unwrap();
        drop(rows);
        drop(connection);
        let mut revisions = accepted
            .revisions()
            .iter()
            .map(|(selected, revision)| {
                if selected == path {
                    revision_path.clone()
                } else {
                    revision.to_string()
                }
            })
            .collect::<Vec<_>>();
        revisions.sort();
        publish_guarded_planning_snapshot(
            store,
            workspace,
            project,
            repository,
            NormalizedPublishSnapshot::new(
                CommandId::generate(),
                workspace.clone(),
                store.core_workspace_cursor(workspace).await.unwrap(),
                project.clone(),
                revisions
                    .into_iter()
                    .map(|revision| super::super::path::RevisionPath::parse(&revision).unwrap())
                    .collect(),
            )
            .unwrap(),
        )
        .await
        .expect("publish reopened planning snapshot");
        let review = store
            .next_action(workspace, project)
            .await
            .expect("reopened planning review");
        assert_eq!(
            review.stage,
            super::super::domain::LifecycleStage::PlanningReview
        );
        let context = checkout_lifecycle_action(store, repository, review.clone(), ordinal).await;
        let (checked_out, frozen) = store
            .current_action_for_request(workspace, &review.target_path, review.generation, &context)
            .await
            .expect("checked-out reopened planning review");
        record_not_applicable_lifecycle_verification(
            store,
            workspace,
            repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                workspace,
                project,
                review.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete reopened planning review");
        let report = NormalizedPlanningReviewReport::for_submission(
            LifecycleStage::PlanningReview,
            SubmissionOutcome::Accepted,
            None,
            Some(PlanningReviewReportInput {
                disposition: PlanningReviewDispositionInput::Clean,
                findings: Vec::new(),
            }),
        )
        .expect("valid clean reopened planning report")
        .expect("present clean reopened planning report");
        store
            .transition_structured_planning_review(
                workspace,
                &review.target_path,
                review.generation,
                &context,
                SubmissionOutcome::Accepted,
                report,
            )
            .await
            .expect("accept reopened planning review");
    }

    async fn complete_implementation(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
        repository: &PolicyRepository,
        task: &HierarchyPath,
        ordinal: usize,
    ) {
        let implementation = store
            .next_action(workspace, task)
            .await
            .expect("fresh task implementation");
        assert_eq!(implementation.action, StoredActionKind::Implement);
        let context =
            checkout_lifecycle_action(store, repository, implementation.clone(), ordinal).await;
        let (checked_out, frozen) = store
            .current_action_for_request(workspace, task, implementation.generation, &context)
            .await
            .expect("checked-out fresh task implementation");
        record_passed_lifecycle_verification_with_id(
            store,
            workspace,
            repository,
            &checked_out,
            &frozen,
            "worker-task-review-only",
        )
        .await;
        store
            .transition_assignment(
                workspace,
                task,
                implementation.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete fresh task implementation");
    }

    async fn accept_review(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
        repository: &PolicyRepository,
        path: &HierarchyPath,
        ordinal: usize,
    ) -> String {
        let review = store
            .next_action(workspace, path)
            .await
            .expect("fresh boundary review");
        assert_eq!(review.action, StoredActionKind::Review);
        let context = checkout_lifecycle_action(store, repository, review.clone(), ordinal).await;
        let (checked_out, frozen) = store
            .current_action_for_request(workspace, path, review.generation, &context)
            .await
            .expect("checked-out fresh boundary review");
        record_not_applicable_lifecycle_verification(
            store,
            workspace,
            repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                workspace,
                path,
                review.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete fresh boundary review");
        store
            .transition_assignment(
                workspace,
                path,
                review.generation,
                &context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("accept fresh boundary review");
        current_review_receipt(store, workspace, &path.to_string())
            .await
            .0
    }

    async fn accept_closure_action(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
        repository: &PolicyRepository,
        path: &HierarchyPath,
        ordinal: usize,
    ) {
        let action = store
            .next_action(workspace, path)
            .await
            .expect("fresh closure action");
        assert_ne!(action.action, StoredActionKind::Implement);
        let context = checkout_lifecycle_action(store, repository, action.clone(), ordinal).await;
        let (checked_out, frozen) = store
            .current_action_for_request(workspace, path, action.generation, &context)
            .await
            .expect("checked-out fresh closure action");
        record_not_applicable_lifecycle_verification(
            store,
            workspace,
            repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                workspace,
                path,
                action.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete fresh closure action");
        store
            .transition_assignment(
                workspace,
                path,
                action.generation,
                &context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("accept fresh closure action");
    }

    #[tokio::test]
    async fn reclosure_waits_for_fresh_changed_child_receipts() {
        let (store, workspace, project, repository, actor) = completed_fixture(2).await;
        let task = HierarchyPath::parse("P02/I01/S01/C01/T01").unwrap();
        let sibling = "P02/I01/S01/C01/T02";
        let cycle = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
        let sibling_before = current_review_receipt(&store, &workspace, sibling).await;
        let reopened = reopen(
            &store,
            &workspace,
            &actor,
            &task.to_string(),
            document_generations(&store, &workspace).await[&task.to_string()],
            "require fresh child receipts before ancestor reclosure",
        )
        .await;

        assert!(matches!(
            store.next_action(&workspace, &cycle).await,
            Err(LifecycleError::NoEligibleAction(_))
        ));
        accept_reopened_planning(
            &store,
            &workspace,
            &project,
            &repository,
            &task,
            reopened.to_generation,
            2_000,
        )
        .await;
        complete_implementation(&store, &workspace, &repository, &task, 2_001).await;
        assert!(matches!(
            store.next_action(&workspace, &cycle).await,
            Ok(action) if action.target_path == task && action.action == StoredActionKind::Review
        ));
        let task_receipt = accept_review(&store, &workspace, &repository, &task, 2_002).await;
        let cycle_review = store
            .next_action(&workspace, &cycle)
            .await
            .expect("cycle review after fresh changed task review");
        assert_eq!(cycle_review.action, StoredActionKind::Review);
        let (_, prerequisites) =
            action_prerequisites(&store, &workspace, &cycle_review.action_id).await;
        assert!(prerequisites.is_empty(), "prerequisites freeze at checkout");
        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before,
            "unaffected sibling receipt remains byte-identical"
        );
        assert_ne!(
            task_receipt,
            reopened
                .invalidated_reviews
                .iter()
                .find(|row| row.path == task.to_string() && row.receipt_id.is_some())
                .and_then(|row| row.receipt_id.clone())
                .expect("invalidated task review receipt"),
            "the changed task checkpoint must be fresh"
        );
    }

    #[tokio::test]
    async fn fresh_project_review_alone_restores_generation_publication() {
        let (store, workspace, project, repository, actor) = completed_fixture(2).await;
        let task = HierarchyPath::parse("P02/I01/S01/C01/T01").unwrap();
        let cycle = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
        let initiative = HierarchyPath::parse("P02/I01").unwrap();
        let reopened = reopen(
            &store,
            &workspace,
            &actor,
            &task.to_string(),
            document_generations(&store, &workspace).await[&task.to_string()],
            "restore generation and publication through fresh project review",
        )
        .await;

        accept_reopened_planning(
            &store,
            &workspace,
            &project,
            &repository,
            &task,
            reopened.to_generation,
            2_100,
        )
        .await;

        complete_implementation(&store, &workspace, &repository, &task, 2_101).await;
        accept_review(&store, &workspace, &repository, &task, 2_102).await;
        accept_review(&store, &workspace, &repository, &cycle, 2_103).await;
        accept_closure_action(&store, &workspace, &repository, &cycle, 2_104).await;
        accept_closure_action(&store, &workspace, &repository, &cycle, 2_105).await;
        accept_review(&store, &workspace, &repository, &initiative, 2_106).await;
        accept_closure_action(&store, &workspace, &repository, &initiative, 2_107).await;
        accept_closure_action(&store, &workspace, &repository, &project, 2_108).await;
        assert!(matches!(
            store.next_action(&workspace, &project).await,
            Ok(action) if action.action == StoredActionKind::Review
        ));
        accept_review(&store, &workspace, &repository, &project, 2_109).await;

        let generation = store
            .next_action(&workspace, &project)
            .await
            .expect("generation after fresh project review");
        assert_eq!(generation.action, StoredActionKind::Generate);
        let generation_context =
            checkout_lifecycle_action(&store, &repository, generation.clone(), 2_110).await;
        let (checked_out, frozen) = store
            .current_action_for_request(
                &workspace,
                &generation.target_path,
                generation.generation,
                &generation_context,
            )
            .await
            .expect("checked-out fresh generation");
        record_not_applicable_lifecycle_verification(
            &store,
            &workspace,
            &repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                &workspace,
                &project,
                generation.generation,
                &generation_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete freshly eligible generation");
        store
            .transition_assignment(
                &workspace,
                &project,
                generation.generation,
                &generation_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("accept freshly completed generation");
        let publication = store
            .next_action(&workspace, &project)
            .await
            .expect("explicit publication after fresh generation");
        assert_eq!(publication.action, StoredActionKind::Publish);
        let publication_context =
            checkout_lifecycle_action(&store, &repository, publication.clone(), 2_107).await;
        let (checked_out, frozen) = store
            .current_action_for_request(
                &workspace,
                &publication.target_path,
                publication.generation,
                &publication_context,
            )
            .await
            .expect("checked-out explicit publication");
        record_not_applicable_lifecycle_verification(
            &store,
            &workspace,
            &repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                &workspace,
                &project,
                publication.generation,
                &publication_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete explicit publication");
        store
            .transition_assignment(
                &workspace,
                &project,
                publication.generation,
                &publication_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("accept explicit publication");
        let reclosed_state = durable_state(&store, &workspace).await;
        store
            .rebuild_projections()
            .await
            .expect("rebuild exact reclosure state");
        assert_eq!(durable_state(&store, &workspace).await, reclosed_state);
        let nested = reopen(
            &store,
            &workspace,
            &actor,
            &task.to_string(),
            reopened.to_generation,
            "begin a later generation only after exact reclosure",
        )
        .await;
        assert_eq!(nested.from_generation, reopened.to_generation);
        assert_eq!(nested.to_generation, reopened.to_generation + 1);
    }

    #[tokio::test]
    async fn sequence_only_reclosure_accepts_i_p_then_generates_and_publishes() {
        let root = std::env::temp_dir().join(format!(
            "pisct-sequence-only-reclosure-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).expect("sequence-only reclosure directory");
        let database = root.join("sequence-only-reclosure.db");
        let (store, workspace, project, repository, actor) = accepted_sequence_fixture_from(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("file-backed sequence-only reclosure store"),
            false,
        )
        .await;
        let sequence = HierarchyPath::parse("P02/I01/S01").unwrap();
        let initiative = HierarchyPath::parse("P02/I01").unwrap();
        let cycle_task_actions_before =
            super::sequence::cycle_task_actions(&store, &workspace).await;
        let request = CoordinatorReopenRequest {
            path: sequence.to_string(),
            expected_generation: 1,
            reason: "reconcile only future sequence authority through initiative and project"
                .into(),
        };
        let before_stale = durable_state(&store, &workspace).await;
        let stale = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    expected_generation: 2,
                    reason: "reject stale sequence generation before availability work".into(),
                    ..request.clone()
                },
            )
            .await;
        assert!(matches!(
            stale,
            Err(LifecycleError::Reopen(
                super::super::reopen_contracts::ReopenModelError::StaleGeneration
            ))
        ));
        assert_eq!(durable_state(&store, &workspace).await, before_stale);
        let reopened = store
            .direct_reopen(&actor, &workspace, request.clone())
            .await
            .expect("reopen reviewed sequence through production reducer");
        assert!(
            reopened
                .reseeded_actions
                .iter()
                .all(|action| !action.path.contains("/C") && !action.path.contains("/T")),
            "sequence reopen must seed no cycle or task work"
        );

        let edits = AuthoredSequenceEdits::new(vec![super::sequence::future_revision(vec![
            specification_section_binding(&store, &workspace, &project).await,
            specification_section_binding(
                &store,
                &workspace,
                &HierarchyPath::parse("P02/I01").expect("initiative path"),
            )
            .await,
        ])])
        .unwrap()
        .normalize(&sequence)
        .unwrap();
        store
            .edit_sequence(
                &workspace,
                &sequence,
                reopened.to_generation,
                None,
                edits,
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("edit only future unmaterialized sequence authority");
        accept_reopened_planning(
            &store,
            &workspace,
            &project,
            &repository,
            &sequence,
            reopened.to_generation,
            2_200,
        )
        .await;

        let initiative_review = store
            .next_action(&workspace, &project)
            .await
            .expect("initiative review after accepted sequence planning");
        assert_eq!(initiative_review.target_path, initiative);
        assert_eq!(initiative_review.action, StoredActionKind::Review);
        accept_review(&store, &workspace, &repository, &initiative, 2_201).await;
        accept_closure_action(&store, &workspace, &repository, &initiative, 2_202).await;
        accept_closure_action(&store, &workspace, &repository, &project, 2_203).await;
        assert!(matches!(
            store.next_action(&workspace, &project).await,
            Ok(action)
                if action.target_path == project && action.action == StoredActionKind::Review
        ));
        accept_review(&store, &workspace, &repository, &project, 2_204).await;

        let generation = store
            .next_action(&workspace, &project)
            .await
            .expect("generation after sequence-only initiative and project review");
        assert_eq!(generation.action, StoredActionKind::Generate);
        let generation_context =
            checkout_lifecycle_action(&store, &repository, generation.clone(), 2_205).await;
        let (checked_out, frozen) = store
            .current_action_for_request(
                &workspace,
                &generation.target_path,
                generation.generation,
                &generation_context,
            )
            .await
            .expect("checked-out sequence-only generation");
        record_not_applicable_lifecycle_verification(
            &store,
            &workspace,
            &repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                &workspace,
                &project,
                generation.generation,
                &generation_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete sequence-only generation");
        store
            .transition_assignment(
                &workspace,
                &project,
                generation.generation,
                &generation_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("accept sequence-only generation");
        let publication = store
            .next_action(&workspace, &project)
            .await
            .expect("explicit publication after sequence-only generation");
        assert_eq!(publication.action, StoredActionKind::Publish);
        let publication_context =
            checkout_lifecycle_action(&store, &repository, publication.clone(), 2_204).await;
        let (checked_out, frozen) = store
            .current_action_for_request(
                &workspace,
                &publication.target_path,
                publication.generation,
                &publication_context,
            )
            .await
            .expect("checked-out explicit sequence-only publication");
        record_not_applicable_lifecycle_verification(
            &store,
            &workspace,
            &repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                &workspace,
                &project,
                publication.generation,
                &publication_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete explicit sequence-only publication");
        store
            .transition_assignment(
                &workspace,
                &project,
                publication.generation,
                &publication_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("accept explicit sequence-only publication");
        assert_eq!(
            super::sequence::cycle_task_actions(&store, &workspace).await,
            cycle_task_actions_before,
            "accepted S planning and reclosure must create no C/T work"
        );

        let reclosed = durable_state(&store, &workspace).await;
        assert_eq!(
            store
                .direct_reopen(&actor, &workspace, request)
                .await
                .expect("exact sequence reopen retry after reclosure"),
            reopened
        );
        assert_eq!(durable_state(&store, &workspace).await, reclosed);
        drop(store);
        drop(repository);

        let restarted = CoordinationStore::open_isolated(&database)
            .await
            .expect("restart exact sequence-only reclosure state");
        assert_eq!(durable_state(&restarted, &workspace).await, reclosed);
        restarted
            .rebuild_projections()
            .await
            .expect("rebuild exact sequence-only reclosure state");
        assert_eq!(durable_state(&restarted, &workspace).await, reclosed);
        drop(restarted);
        std::fs::remove_dir_all(root).expect("sequence-only reclosure cleanup");
    }
}

pub(super) mod atomicity {
    use super::*;

    #[tokio::test]
    async fn obsolete_parent_session_ledger_facts_fail_closed_without_projection_writes() {
        let (store, workspace, _project, _repository, _actor) = completed_fixture(1).await;
        let before = projection_state_without_role_events(&store, &workspace).await;
        let connection = store
            .database
            .connect()
            .expect("obsolete ledger corruption connection");
        connection
            .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
            .await
            .expect("drop immutable role-event trigger for corruption test");
        assert_eq!(
            connection
                .sql_execute(
                    "UPDATE coordination_role_events
                     SET payload_json = json_set(payload_json, '$.parent_reauthoring', json('{}'))
                     WHERE sequence = (
                         SELECT MIN(sequence) FROM coordination_role_events
                         WHERE workspace_id = ?
                     )",
                    vec![Value::Text(workspace.to_string())],
                )
                .await
                .expect("inject obsolete parent-session authority"),
            1
        );
        drop(connection);

        let error = store
            .rebuild_projections()
            .await
            .expect_err("obsolete P08 authority must reject replay before mutation");
        assert!(
            error
                .to_string()
                .contains("obsolete P08 parent-session authority"),
            "unexpected corruption error: {error}"
        );
        assert_eq!(
            projection_state_without_role_events(&store, &workspace).await,
            before,
            "failed obsolete-ledger rebuild must preserve every projection"
        );
    }

    #[tokio::test]
    async fn reopen_retry_rollback_and_concurrent_sibling_progress_are_atomic() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
        let selected = "P02/I01/S01/C01/T01";
        let sibling = "P02/I01/S01/C01/T02";
        let generation = document_generations(&store, &workspace).await[selected];
        let sibling_before = current_review_receipt(&store, &workspace, sibling).await;
        let request = CoordinatorReopenRequest {
            path: selected.to_owned(),
            expected_generation: generation,
            reason: "serialize retry rollback and sibling currentness".into(),
        };
        let before = durable_state(&store, &workspace).await;

        let interrupted = with_interruption(
            MutationClassification::LifecycleDirectReopen,
            InterruptionPoint::BeforeCommit,
            store.direct_reopen(&actor, &workspace, request.clone()),
        )
        .await;
        assert!(interrupted.is_err(), "pre-commit interruption must surface");
        assert_eq!(durable_state(&store, &workspace).await, before);
        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before
        );

        let first = store
            .direct_reopen(&actor, &workspace, request.clone())
            .await
            .expect("clean reopen after rollback");
        let committed = durable_state(&store, &workspace).await;
        let retry = store
            .direct_reopen(&actor, &workspace, request)
            .await
            .expect("exact receipt-first retry");
        assert_eq!(retry, first, "exact retry must be byte-equivalent");
        assert_eq!(durable_state(&store, &workspace).await, committed);
        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before,
            "serialized sibling progress/currentness must remain untouched"
        );
    }

    #[tokio::test]
    async fn changed_stale_conflicting_and_oversized_reopen_requests_write_nothing() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
        let first_path = "P02/I01/S01/C01/T01";
        let second_path = "P02/I01/S01/C01/T02";
        let generations = document_generations(&store, &workspace).await;
        let before = durable_state(&store, &workspace).await;

        let stale = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: first_path.into(),
                    expected_generation: generations[first_path] + 1,
                    reason: "stale generation".into(),
                },
            )
            .await;
        assert!(matches!(
            stale,
            Err(LifecycleError::Reopen(
                super::super::reopen_contracts::ReopenModelError::StaleGeneration
            ))
        ));
        assert_eq!(durable_state(&store, &workspace).await, before);

        let oversized = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: first_path.into(),
                    expected_generation: generations[first_path],
                    reason: "x".repeat(2_049),
                },
            )
            .await;
        assert!(matches!(oversized, Err(LifecycleError::Reopen(_))));
        assert_eq!(durable_state(&store, &workspace).await, before);

        let original = CoordinatorReopenRequest {
            path: first_path.into(),
            expected_generation: generations[first_path],
            reason: "first normalized receipt".into(),
        };
        store
            .direct_reopen(&actor, &workspace, original.clone())
            .await
            .expect("first reopen");
        let committed = durable_state(&store, &workspace).await;

        let changed = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    reason: "changed occupied retry".into(),
                    ..original
                },
            )
            .await;
        assert!(matches!(
            changed,
            Err(LifecycleError::Reopen(
                super::super::reopen_contracts::ReopenModelError::CoordinationRejected
            ))
        ));
        assert_eq!(durable_state(&store, &workspace).await, committed);

        let conflicting = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: second_path.into(),
                    expected_generation: generations[second_path],
                    reason: "conflicting sibling reconciliation".into(),
                },
            )
            .await;
        assert!(matches!(
            conflicting,
            Err(LifecycleError::Reopen(
                super::super::reopen_contracts::ReopenModelError::ReopenUnavailable
            ))
        ));
        assert_eq!(durable_state(&store, &workspace).await, committed);
    }

    #[tokio::test]
    async fn direct_reopen_event_rejects_reseed_omission_duplicate_substitution_or_later_state() {
        for corruption in ["omission", "duplicate", "substitution", "later_state"] {
            let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
            let selected = "P02/I01/S01/C01/T01";
            reopen(
                &store,
                &workspace,
                &actor,
                selected,
                document_generations(&store, &workspace).await[selected],
                "retain exact event-point replacement authority",
            )
            .await;
            let before_reopen = direct_reopen_storage::projection_bytes(
                &store
                    .database
                    .connect()
                    .expect("reopen projection connection"),
            )
            .await
            .expect("reopen projection bytes");
            let before_review = review_graph_storage::projection_bytes(&store.database)
                .await
                .expect("review projection bytes");
            corrupt_direct_reopen_replacement_event(&store, &workspace, corruption).await;

            let error = direct_reopen_storage::validate_read_only(
                &store.database.connect().expect("validation connection"),
            )
            .await
            .expect_err("corrupt event-point reseed authority must fail closed");
            assert!(
                error.to_string().contains("direct reopen event-point"),
                "unexpected {corruption} error: {error}"
            );
            assert_eq!(
                direct_reopen_storage::projection_bytes(
                    &store
                        .database
                        .connect()
                        .expect("reopen projection connection"),
                )
                .await
                .expect("reopen projection bytes"),
                before_reopen
            );
            assert_eq!(
                review_graph_storage::projection_bytes(&store.database)
                    .await
                    .expect("review projection bytes"),
                before_review
            );
        }
    }

    #[tokio::test]
    async fn commit_before_ack_recovers_the_original_complete_receipt() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
        let path = "P02/I01/S01/C01/T01";
        let request = CoordinatorReopenRequest {
            path: path.into(),
            expected_generation: document_generations(&store, &workspace).await[path],
            reason: "recover committed receipt after lost acknowledgement".into(),
        };
        let before = durable_state(&store, &workspace).await;

        let interrupted = with_interruption(
            MutationClassification::LifecycleDirectReopen,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
            store.direct_reopen(&actor, &workspace, request.clone()),
        )
        .await;
        assert!(interrupted.is_err(), "lost acknowledgement must surface");
        let committed = durable_state(&store, &workspace).await;
        assert_ne!(
            committed, before,
            "the immediate transaction must be committed"
        );

        let recovered = store
            .direct_reopen(&actor, &workspace, request.clone())
            .await
            .expect("receipt-first recovery");
        let exact = store
            .direct_reopen(&actor, &workspace, request)
            .await
            .expect("byte-exact retry");
        assert_eq!(recovered, exact);
        assert_eq!(durable_state(&store, &workspace).await, committed);
        store
            .rebuild_projections()
            .await
            .expect("direct lifecycle rebuild");
        assert_eq!(
            durable_state(&store, &workspace).await,
            committed,
            "rebuild must replay the same selected closure"
        );
    }
}

pub(super) mod sequence {
    use super::*;

    async fn graph_state(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
    ) -> (u64, String, String, String) {
        let connection = store.database.connect().expect("sequence graph connection");
        let mut rows = connection
            .sql_query(
                "SELECT generation, sequence_digest, declarations_json, edges_json
                 FROM coordination_sequence_projection
                 WHERE workspace_id = ? AND sequence_path = 'P02/I01/S01' LIMIT 2",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("sequence graph query");
        let row = rows.next().await.unwrap().expect("sequence graph");
        let graph = (
            u64::try_from(row.get::<i64>(0).unwrap()).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<String>(3).unwrap(),
        );
        assert!(rows.next().await.unwrap().is_none());
        graph
    }

    async fn declaration_state(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
        path: &str,
    ) -> Vec<String> {
        let connection = store.database.connect().expect("declaration connection");
        let mut rows = connection
            .sql_query(
                "SELECT declaration_json, status, sequence_generation, sequence_digest,
                        COALESCE(materialized_cycle_generation, 0),
                        COALESCE(publication_basis_json, ''), last_event_sequence
                 FROM coordination_sequence_declaration_projection
                 WHERE workspace_id = ? AND cycle_path = ? LIMIT 2",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(path.to_owned()),
                ],
            )
            .await
            .expect("declaration state query");
        let row = rows.next().await.unwrap().expect("declaration state");
        let state = (0..row.column_count())
            .map(|column| match row.get_value(column).unwrap() {
                Value::Null => "null".into(),
                Value::Integer(value) => value.to_string(),
                Value::Real(value) => value.to_string(),
                Value::Text(value) => value,
                Value::Blob(value) => format!("{value:?}"),
            })
            .collect();
        assert!(rows.next().await.unwrap().is_none());
        state
    }

    async fn accepted_candidate_states(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
    ) -> Vec<(u64, String, String)> {
        let connection = store.database.connect().expect("candidate connection");
        let mut rows = connection
            .sql_query(
                "SELECT generation, sequence_digest, review_status
                 FROM coordination_sequence_candidate_projection
                 WHERE workspace_id = ? AND sequence_path = 'P02/I01/S01'
                 ORDER BY generation, sequence_digest",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("candidate query");
        let mut states = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            states.push((
                u64::try_from(row.get::<i64>(0).unwrap()).unwrap(),
                row.get::<String>(1).unwrap(),
                row.get::<String>(2).unwrap(),
            ));
        }
        states
    }

    pub(super) async fn cycle_task_actions(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
    ) -> Vec<Vec<String>> {
        let connection = store.database.connect().expect("action connection");
        let mut rows = connection
            .sql_query(
                "SELECT target_path, action_kind, generation, state
                 FROM coordination_action_projection
                 WHERE workspace_id = ?
                   AND (target_path LIKE '%/C%' OR target_path LIKE '%/T%')
                 ORDER BY target_path, action_kind, generation",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("cycle/task action query");
        let mut actions = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            actions.push(vec![
                row.get::<String>(0).unwrap(),
                row.get::<String>(1).unwrap(),
                row.get::<i64>(2).unwrap().to_string(),
                row.get::<String>(3).unwrap(),
            ]);
        }
        actions
    }

    pub(super) fn future_revision(
        specification_sections: Vec<SpecificationSectionInput>,
    ) -> SequenceEditInput {
        serde_json::from_value(serde_json::json!({
            "operation": "revise_cycle",
            "path": "P02/I01/S01/C03",
            "title": "Reconciled future reviewed cycle",
            "outcome": "Implement only future reviewed authority",
            "repository": "pisct",
            "specification_sections": specification_sections,
            "entry_conditions": ["Reviewed predecessor remains immutable"],
            "exit_evidence": ["Fresh sequence candidate accepted"],
            "handoff": "Reconciled initiative review"
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn sequence_reopen_copies_exact_reviewed_graph() {
        let root =
            std::env::temp_dir().join(format!("pisct-sequence-reopen-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&root).expect("sequence reopen directory");
        let database = root.join("sequence-reopen.db");
        let (store, workspace, _project, repository, actor) = accepted_sequence_fixture_from(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("file-backed sequence store"),
            false,
        )
        .await;
        let prior = graph_state(&store, &workspace).await;
        let prior_candidates = accepted_candidate_states(&store, &workspace).await;
        assert_eq!(prior.0, 1);
        assert_eq!(
            prior_candidates,
            vec![(1, prior.1.clone(), "accepted".into())]
        );
        let request = CoordinatorReopenRequest {
            path: "P02/I01/S01".into(),
            expected_generation: 1,
            reason: "copy the exact accepted reviewed sequence graph".into(),
        };
        let before = durable_state(&store, &workspace).await;
        let interrupted = with_interruption(
            MutationClassification::LifecycleDirectReopen,
            InterruptionPoint::BeforeCommit,
            store.direct_reopen(&actor, &workspace, request.clone()),
        )
        .await;
        assert!(interrupted.is_err());
        assert_eq!(durable_state(&store, &workspace).await, before);
        let result = store
            .direct_reopen(&actor, &workspace, request.clone())
            .await
            .expect("sequence reopen after rollback");

        assert_eq!((result.from_generation, result.to_generation), (1, 2));
        let copied = graph_state(&store, &workspace).await;
        assert_eq!(copied.0, 2);
        assert_eq!(
            (&copied.1, &copied.2, &copied.3),
            (&prior.1, &prior.2, &prior.3)
        );
        assert_eq!(
            accepted_candidate_states(&store, &workspace).await,
            prior_candidates,
            "accepted reviewed history remains addressable while the copied graph is authoring"
        );
        assert_exact_action_currentness(&store, &workspace, &result).await;
        let committed = durable_state(&store, &workspace).await;
        assert_eq!(
            store
                .direct_reopen(&actor, &workspace, request.clone())
                .await
                .expect("exact sequence reopen retry"),
            result
        );
        assert_eq!(durable_state(&store, &workspace).await, committed);
        drop(store);
        drop(repository);

        let restarted = CoordinationStore::open_isolated(&database)
            .await
            .expect("restart exact sequence reopen authority");
        assert_eq!(durable_state(&restarted, &workspace).await, committed);
        restarted
            .rebuild_projections()
            .await
            .expect("rebuild exact sequence reopen authority");
        assert_eq!(durable_state(&restarted, &workspace).await, committed);
        let connection = restarted.database.connect().expect("corruption connection");
        connection
            .sql_execute_batch(
                "DROP TRIGGER coordination_role_events_no_update;
                 DROP TRIGGER coordination_sequence_events_no_update;",
            )
            .await
            .expect("drop immutable linked-event triggers for corruption test");
        assert_eq!(
            connection
                .sql_execute(
                    "UPDATE coordination_role_events
                     SET payload_json = json_set(
                         payload_json,
                         '$.sequence_reopen.accepted_revision_path', 'P02/I01/S01/V99'
                     )
                     WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
                    vec![Value::Text(workspace.to_string())],
                )
                .await
                .expect("corrupt role-event sequence reopen fact"),
            1
        );
        assert_eq!(
            connection
                .sql_execute(
                    "UPDATE coordination_sequence_events
                     SET fact_json = json_set(
                         fact_json,
                         '$.accepted_revision_path', 'P02/I01/S01/V99'
                     )
                     WHERE workspace_id = ? AND kind = 'reopened'",
                    vec![Value::Text(workspace.to_string())],
                )
                .await
                .expect("corrupt linked sequence reopen fact"),
            1
        );
        drop(connection);
        let projection_before_corruption = durable_state(&restarted, &workspace).await;
        restarted
            .direct_reopen(&actor, &workspace, request)
            .await
            .expect_err("live retry must reject coherently corrupt linked reopen authority");
        let projection_after_retry = durable_state(&restarted, &workspace).await;
        assert_eq!(
            projection_after_retry, projection_before_corruption,
            "live retry must not mutate projections"
        );
        restarted
            .rebuild_projections()
            .await
            .expect_err("rebuild must reject coherently corrupt linked reopen authority");
        assert_eq!(
            durable_state(&restarted, &workspace).await,
            projection_before_corruption,
            "failed rebuild must not mutate projections"
        );
        drop(restarted);
        assert!(
            CoordinationStore::open_isolated(&database).await.is_err(),
            "startup must reject coherently corrupt linked reopen authority"
        );
        std::fs::remove_dir_all(root).expect("sequence reopen cleanup");
    }

    #[tokio::test]
    async fn sequence_reopen_stale_graph_or_materialization_race_writes_nothing() {
        let (store, workspace, _project, _repository, actor) =
            accepted_sequence_fixture(false).await;
        let connection = store.database.connect().unwrap();
        connection
            .sql_execute(
                "UPDATE coordination_sequence_candidate_projection
                 SET review_status = 'rejected'
                 WHERE workspace_id = ? AND sequence_path = 'P02/I01/S01'
                   AND review_status = 'accepted'",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        drop(connection);
        let before_graph = graph_state(&store, &workspace).await;
        let before_candidates = accepted_candidate_states(&store, &workspace).await;
        let stale = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: "P02/I01/S01".into(),
                    expected_generation: 1,
                    reason: "reject stale reviewed graph currentness".into(),
                },
            )
            .await;
        assert!(matches!(stale, Err(LifecycleError::Reopen(_))));
        assert_eq!(graph_state(&store, &workspace).await, before_graph);
        assert_eq!(
            accepted_candidate_states(&store, &workspace).await,
            before_candidates
        );

        let (store, workspace, _project, _repository, actor) =
            accepted_sequence_fixture(true).await;
        let connection = store.database.connect().unwrap();
        connection
            .sql_execute(
                "UPDATE coordination_sequence_declaration_projection
                 SET publication_basis_json = '{}'
                 WHERE workspace_id = ? AND cycle_path = 'P02/I01/S01/C02'",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        drop(connection);
        let before = graph_state(&store, &workspace).await;
        let raced = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: "P02/I01/S01".into(),
                    expected_generation: 1,
                    reason: "reject divergent materialization race".into(),
                },
            )
            .await;
        assert!(matches!(raced, Err(LifecycleError::Corrupt(_))));
        assert_eq!(graph_state(&store, &workspace).await, before);
    }

    #[tokio::test]
    async fn sequence_reauthoring_rejects_materialized_or_published_targets() {
        let (store, workspace, _project, _repository, actor) =
            accepted_sequence_fixture(true).await;
        let materialized_before = declaration_state(&store, &workspace, "P02/I01/S01/C02").await;
        assert_eq!(materialized_before[1], "materialized");
        let result = reopen(
            &store,
            &workspace,
            &actor,
            "P02/I01/S01",
            1,
            "preserve materialized and published sequence identities",
        )
        .await;

        let materialized_binding = specification_section_binding(
            &store,
            &workspace,
            &HierarchyPath::parse("P02").expect("project path"),
        )
        .await;

        let revise_materialized = AuthoredSequenceEdits::new(vec![
            serde_json::from_value(serde_json::json!({
                "operation": "revise_cycle",
                "path": "P02/I01/S01/C02",
                "title": "Forbidden materialized rewrite",
                "outcome": "Must fail",
                "repository": "pisct",
                "specification_sections": [materialized_binding],
                "entry_conditions": ["Materialized"],
                "exit_evidence": ["No mutation"],
                "handoff": "None"
            }))
            .unwrap(),
        ])
        .unwrap()
        .normalize(&HierarchyPath::parse("P02/I01/S01").unwrap())
        .unwrap();
        let error = store
            .edit_sequence(
                &workspace,
                &HierarchyPath::parse("P02/I01/S01").unwrap(),
                result.to_generation,
                None,
                revise_materialized,
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect_err("materialized declaration is immutable through sequence reopen");
        assert!(matches!(
            error,
            LifecycleError::Sequence(
                super::super::sequence::SequenceModelError::IllegalEditTarget { .. }
            )
        ));
        assert_eq!(
            declaration_state(&store, &workspace, "P02/I01/S01/C02").await,
            materialized_before,
            "materialization receipt, generation, and predecessor publication basis are immutable"
        );
    }

    #[tokio::test]
    async fn accepted_reopened_sequence_preserves_historical_reopen_authority() {
        let root = std::env::temp_dir().join(format!(
            "pisct-accepted-sequence-reopen-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).expect("accepted sequence reopen directory");
        let database = root.join("accepted-sequence-reopen.db");
        let (store, workspace, project, repository, actor) = accepted_sequence_fixture_from(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("file-backed accepted sequence store"),
            false,
        )
        .await;
        let sequence = HierarchyPath::parse("P02/I01/S01").expect("sequence path");
        let request = CoordinatorReopenRequest {
            path: sequence.to_string(),
            expected_generation: 1,
            reason: "reauthor only future unmaterialized sequence authority".into(),
        };
        let result = store
            .direct_reopen(&actor, &workspace, request.clone())
            .await
            .expect("reopen accepted sequence");
        assert!(
            result
                .opened_reconciliation
                .iter()
                .map(|row| row.path.as_str())
                .eq(["P02", "P02/I01"])
        );
        assert!(
            result
                .reseeded_actions
                .iter()
                .all(|row| !row.path.contains("/C") && !row.path.contains("/T"))
        );

        CoordinationCommandBoundary::new(store.clone())
            .publish_revision_in_workspace(
                &workspace,
                PublishDocumentRevision::new("P02/I01/S01".into(), result.to_generation),
            )
            .await
            .expect("fresh immutable reopened candidate");
        let accepted = store
            .latest_snapshot(&workspace, &project)
            .await
            .expect("accepted planning snapshot");
        let connection = store.database.connect().expect("acceptance connection");
        let mut rows = connection
            .sql_query(
                "SELECT revision_path FROM coordination_document_revisions
                 WHERE workspace_id = ? AND entity_path = 'P02/I01/S01'
                 ORDER BY revision_number DESC LIMIT 2",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("reopened candidate revision query");
        let revision_path = rows
            .next()
            .await
            .unwrap()
            .expect("reopened candidate revision")
            .get::<String>(0)
            .unwrap();
        assert!(rows.next().await.unwrap().is_some());
        drop(rows);
        drop(connection);
        let mut revisions = accepted
            .revisions()
            .iter()
            .map(|(path, revision)| {
                if path.to_string() == "P02/I01/S01" {
                    revision_path.clone()
                } else {
                    revision.to_string()
                }
            })
            .collect::<Vec<_>>();
        revisions.sort();
        publish_guarded_planning_snapshot(
            &store,
            &workspace,
            &project,
            &repository,
            NormalizedPublishSnapshot::new(
                CommandId::generate(),
                workspace.clone(),
                store.core_workspace_cursor(&workspace).await.unwrap(),
                project.clone(),
                revisions
                    .into_iter()
                    .map(|path| super::super::path::RevisionPath::parse(&path).unwrap())
                    .collect(),
            )
            .unwrap(),
        )
        .await
        .expect("publish reopened planning candidate");
        let reviewer = store
            .next_action(&workspace, &project)
            .await
            .expect("reopened sequence planning review");
        let reviewer_context =
            checkout_lifecycle_action(&store, &repository, reviewer.clone(), 200).await;
        let (checked_out, frozen) = store
            .current_action_for_request(
                &workspace,
                &reviewer.target_path,
                reviewer.generation,
                &reviewer_context,
            )
            .await
            .expect("checked-out reopened sequence planning review");
        record_not_applicable_lifecycle_verification(
            &store,
            &workspace,
            &repository,
            &checked_out,
            &frozen,
        )
        .await;
        store
            .transition_assignment(
                &workspace,
                &reviewer.target_path,
                reviewer.generation,
                &reviewer_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete reopened sequence planning review");
        let report = NormalizedPlanningReviewReport::for_submission(
            LifecycleStage::PlanningReview,
            SubmissionOutcome::Accepted,
            None,
            Some(PlanningReviewReportInput {
                disposition: PlanningReviewDispositionInput::Clean,
                findings: Vec::new(),
            }),
        )
        .expect("valid clean reopened planning report")
        .expect("present clean reopened planning report");
        store
            .transition_structured_planning_review(
                &workspace,
                &reviewer.target_path,
                reviewer.generation,
                &reviewer_context,
                SubmissionOutcome::Accepted,
                report,
            )
            .await
            .expect("cleanly accept reconciled sequence candidate");
        let states = accepted_candidate_states(&store, &workspace).await;
        assert!(
            states
                .iter()
                .any(|(generation, _, state)| { *generation == 1 && state == "superseded" })
        );
        assert!(
            states
                .iter()
                .any(|(generation, _, state)| { *generation == 2 && state == "accepted" })
        );
        materialize_first_available_cycle(&store, &workspace, &sequence, &actor).await;
        let committed = durable_state(&store, &workspace).await;
        assert_eq!(
            store
                .direct_reopen(&actor, &workspace, request.clone())
                .await
                .expect("original reopen retry after accepted supersession"),
            result
        );
        assert_eq!(durable_state(&store, &workspace).await, committed);
        drop(store);
        drop(repository);

        let restarted = CoordinationStore::open_isolated(&database)
            .await
            .expect("restart after accepted sequence supersession");
        assert_eq!(durable_state(&restarted, &workspace).await, committed);
        assert_eq!(
            restarted
                .direct_reopen(&actor, &workspace, request)
                .await
                .expect("original reopen retry after restart"),
            result
        );
        restarted
            .rebuild_projections()
            .await
            .expect("full rebuild after accepted sequence supersession");
        assert_eq!(
            restarted
                .direct_reopen(
                    &actor,
                    &workspace,
                    CoordinatorReopenRequest {
                        path: "P02/I01/S01".into(),
                        expected_generation: 1,
                        reason: "reauthor only future unmaterialized sequence authority".into(),
                    }
                )
                .await
                .expect("original reopen retry after full rebuild"),
            result
        );
        let connection = restarted
            .database
            .connect()
            .expect("historical acceptance corruption connection");
        let mut snapshot_rows = connection
            .sql_query(
                "SELECT snapshot_id, content_digest FROM coordination_planning_snapshots
                 WHERE workspace_id = ? ORDER BY published_sequence DESC LIMIT 1",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("latest accepted snapshot query");
        let snapshot_row = snapshot_rows
            .next()
            .await
            .unwrap()
            .expect("later accepted snapshot");
        let later_snapshot_id = snapshot_row.get::<String>(0).unwrap();
        let later_snapshot_digest = snapshot_row.get::<String>(1).unwrap();
        drop(snapshot_rows);
        let mut acceptance_rows = connection
            .sql_query(
                "SELECT sequence, payload_json FROM coordination_role_events
                 WHERE workspace_id = ? AND command_kind = 'planning_snapshot_accepted'
                 ORDER BY sequence LIMIT 1",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("historical acceptance query");
        let acceptance_row = acceptance_rows
            .next()
            .await
            .unwrap()
            .expect("historical sequence acceptance");
        let acceptance_sequence = acceptance_row.get::<i64>(0).unwrap();
        let mut acceptance =
            serde_json::from_str::<serde_json::Value>(&acceptance_row.get::<String>(1).unwrap())
                .unwrap();
        drop(acceptance_rows);
        acceptance["candidate_snapshot"]["id"] = later_snapshot_id.clone().into();
        acceptance["candidate_snapshot"]["digest"] = later_snapshot_digest.clone().into();
        acceptance["action"]["planning_snapshot_id"] = later_snapshot_id.into();
        acceptance["action"]["planning_snapshot_digest"] = later_snapshot_digest.into();
        let acceptance_json = serde_json::to_string(&acceptance).unwrap();
        connection
            .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
            .await
            .expect("drop immutable acceptance trigger for corruption test");
        assert_eq!(
            connection
                .sql_execute(
                    "UPDATE coordination_role_events
                     SET command_json = ?, command_digest = ?, payload_json = ?
                     WHERE sequence = ?",
                    vec![
                        Value::Text(acceptance_json.clone()),
                        Value::Text(sha256::digest_hex(acceptance_json.as_bytes())),
                        Value::Text(acceptance_json),
                        Value::Integer(acceptance_sequence),
                    ],
                )
                .await
                .expect("coherently corrupt historical acceptance envelope"),
            1
        );
        drop(connection);
        let projection_before_corruption = durable_state(&restarted, &workspace).await;
        restarted
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: "P02/I01/S01".into(),
                    expected_generation: 1,
                    reason: "reauthor only future unmaterialized sequence authority".into(),
                },
            )
            .await
            .expect_err("corrupt historical acceptance must reject exact reopen retry");
        assert_eq!(
            durable_state(&restarted, &workspace).await,
            projection_before_corruption,
            "historical acceptance corruption must fail before projection mutation"
        );
        restarted
            .rebuild_projections()
            .await
            .expect_err("corrupt historical acceptance must reject full rebuild");
        assert_eq!(
            durable_state(&restarted, &workspace).await,
            projection_before_corruption,
            "failed corrupt rebuild must leave projections unchanged"
        );
        drop(restarted);
        assert!(
            CoordinationStore::open_isolated(&database).await.is_err(),
            "file restart must reject corrupt historical acceptance"
        );
        std::fs::remove_dir_all(root).expect("accepted sequence reopen cleanup");
    }

    #[tokio::test]
    async fn accepted_reopened_sequence_reconciles_without_rewriting_cycles() {
        let (store, workspace, _project, _repository, actor) =
            accepted_sequence_fixture(true).await;
        let immutable_cycle = declaration_state(&store, &workspace, "P02/I01/S01/C02").await;
        let result = reopen(
            &store,
            &workspace,
            &actor,
            "P02/I01/S01",
            1,
            "reauthor only future unmaterialized sequence authority",
        )
        .await;
        assert!(
            result
                .opened_reconciliation
                .iter()
                .map(|row| row.path.as_str())
                .eq(["P02", "P02/I01"])
        );
        assert!(
            result
                .reseeded_actions
                .iter()
                .all(|row| !row.path.contains("/C") && !row.path.contains("/T"))
        );

        let edits = AuthoredSequenceEdits::new(vec![future_revision(vec![
            specification_section_binding(
                &store,
                &workspace,
                &HierarchyPath::parse("P02").expect("project path"),
            )
            .await,
            specification_section_binding(
                &store,
                &workspace,
                &HierarchyPath::parse("P02/I01").expect("initiative path"),
            )
            .await,
        ])])
        .unwrap()
        .normalize(&HierarchyPath::parse("P02/I01/S01").unwrap())
        .unwrap();
        store
            .edit_sequence(
                &workspace,
                &HierarchyPath::parse("P02/I01/S01").unwrap(),
                result.to_generation,
                None,
                edits,
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("future declaration edit");
        CoordinationCommandBoundary::new(store.clone())
            .publish_revision_in_workspace(
                &workspace,
                PublishDocumentRevision::new("P02/I01/S01".into(), 3),
            )
            .await
            .expect("fresh immutable reopened candidate");
        let actions_before_acceptance = cycle_task_actions(&store, &workspace).await;
        let connection = store.database.connect().expect("acceptance connection");
        let mut rows = connection
            .sql_query(
                "SELECT revision_id FROM coordination_sequence_candidate_projection
                 WHERE workspace_id = ? AND sequence_path = 'P02/I01/S01'
                   AND generation = 3 AND review_status = 'candidate' LIMIT 2",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("reopened candidate revision query");
        let revision_id = rows
            .next()
            .await
            .unwrap()
            .expect("reopened candidate revision")
            .get::<String>(0)
            .unwrap();
        assert!(rows.next().await.unwrap().is_none());
        let snapshot_id = PlanningSnapshotId::generate();
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 ) VALUES (?, ?, 'P02', ?, 900000)",
                vec![
                    Value::Text(snapshot_id.to_string()),
                    Value::Text(workspace.to_string()),
                    Value::Text(sha256::digest_hex(b"accepted-reopened-sequence")),
                ],
            )
            .await
            .expect("reopened acceptance snapshot");
        connection
            .sql_execute(
                "INSERT INTO coordination_snapshot_revisions (
                    snapshot_id, revision_id, entity_path
                 ) VALUES (?, ?, 'P02/I01/S01')",
                vec![
                    Value::Text(snapshot_id.to_string()),
                    Value::Text(revision_id),
                ],
            )
            .await
            .expect("reopened acceptance selection");
        super::super::sequence_storage::transition_snapshot_candidates(
            &connection,
            &workspace,
            &snapshot_id,
            true,
            900_001,
        )
        .await
        .expect("accept reconciled sequence candidate");
        drop(connection);
        let states = accepted_candidate_states(&store, &workspace).await;
        assert!(
            states
                .iter()
                .any(|(generation, _, state)| { *generation == 1 && state == "superseded" })
        );
        assert!(
            states
                .iter()
                .any(|(generation, _, state)| { *generation == 3 && state == "accepted" })
        );
        assert_eq!(
            cycle_task_actions(&store, &workspace).await,
            actions_before_acceptance,
            "clean S acceptance must not seed cycle or task work"
        );
        assert_eq!(
            declaration_state(&store, &workspace, "P02/I01/S01/C02").await,
            immutable_cycle
        );
    }
}
