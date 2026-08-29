use std::collections::BTreeMap;

use super::support::*;
use super::*;
use crate::coordination::closure::ClosureEvent;
use crate::coordination::role::{
    AcceptedPlanningReferenceInput, CycleCleanupStateInput, PlanningResolutionStateInput,
    PlanningResolutionTargetInput, PlanningResolutionTargetKindInput, SprawlVerdictStatusInput,
    control_contract::{
        CompletedDisposition, CompletedSubmissionInput, SprawlDisposition, SprawlSubmissionInput,
        SprawlVerdictInput,
    },
};

#[tokio::test]
async fn populated_closure_status_survives_replay_and_scopes_without_sibling_leakage() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let mut entries = bootstrap_entries();
    entries.extend([
        (
            "cycles/P02-I01-S01-C02-status-sibling.md".into(),
            b"# P02/I01/S01/C02 Status Sibling\n\n## 01. Objective\n\nStay isolated from C01 status.\n".to_vec(),
        ),
        (
            "tasks/P02-I01-S01-C02-T01-status-sibling.md".into(),
            b"# P02/I01/S01/C02/T01 Status Sibling\n\n## 01. Objective\n\nComplete the sibling cycle.\n".to_vec(),
        ),
    ]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, entries).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-status-fixture\"\nversion = \"1.0.0\"\n",
    )
    .expect("initial version file");
    repository.commit_all("establish status fixture version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    Box::pin(accept_planning_actions(
        &service,
        &workspace_id,
        &project,
        &caller,
    ))
    .await;

    let sprawl = Box::pin(advance_two_cycle_initiative_to_sprawl(
        &repository,
        &service,
        &workspace_id,
        &project,
        &caller,
        true,
    ))
    .await;
    let escalation = service
        .submit_closed(
            FinalCoordinatorSubmitRequest {
                path: sprawl.path.clone(),
                session_id: None,
                generation: sprawl.generation,
                context_digest: sprawl.context_digest.clone(),
                outcome: SubmissionOutcomeInput::Sprawl(SprawlSubmissionInput {
                    disposition: SprawlDisposition::Sprawl,
                    verdict: SprawlVerdictInput::ReportWithEscalations,
                    normalized_result:
                        r#"{"verdict":"report_with_escalations","summary":"revise I01"}"#.into(),
                }),
            },
            &caller,
        )
        .await
        .expect("sprawl escalation");
    assert_eq!(
        escalation.outcome,
        SubmissionDisposition::ReturnedAssignment
    );

    let escalated = service
        .store
        .lifecycle_status(
            &workspace_id,
            &HierarchyPath::parse("P02/I01/S01/C01/T01").expect("first task"),
        )
        .await
        .expect("escalated task status")
        .scope
        .expect("escalated task scope");
    assert_eq!(escalated.closure.sprawl.len(), 1);
    assert_eq!(
        escalated.closure.sprawl[0].verdict,
        SprawlVerdictStatusInput::ReportWithEscalations
    );
    assert_eq!(escalated.closure.sprawl[0].initiative_generation, 1);
    assert_eq!(escalated.closure.cleanup.len(), 1);
    assert_eq!(escalated.closure.cleanup[0].cycle_path, "P02/I01/S01/C01");
    assert_eq!(
        escalated.closure.cleanup[0].state,
        CycleCleanupStateInput::Accepted
    );
    assert_closure_concise_equivalent(
        &escalated,
        &concise_scope_status(&service, &repository, "P02/I01/S01/C01/T01").await,
    );
    let source_evidence_id = escalated.closure.sprawl[0].result_id.clone();
    let source_evidence_digest = escalated.closure.sprawl[0].result_digest.clone();

    let planning_context =
        planning_context_for_caller(&service, &workspace_id, &project, &caller).await;
    let revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        &sprawl.path,
        "Resolve the recorded escalation in a new initiative generation.",
    )
    .await;
    let planning_session = service
        .store
        .planning_session_view(&workspace_id, &project)
        .await
        .expect("planning session readback")
        .expect("active planning session");
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: planning_context.authorization.session_id,
                    generation: planning_context.authorization.generation,
                    context_digest: planning_context.authorization.context_digest,
                    repository_basis_digest: planning_session.repository_basis_digest,
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("replacement planning publication");
    Box::pin(accept_planning_actions(
        &service,
        &workspace_id,
        &project,
        &caller,
    ))
    .await;

    let planning = latest_accepted_planning_reference(&service, &workspace_id).await;
    let planning_snapshot_id = planning.snapshot_id.clone();
    let planning_snapshot_digest = planning.snapshot_digest.clone();
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningResolution {
                    path: project.to_string(),
                    link_id: "status-escalation-resolution".into(),
                    planning,
                    source_evidence_id: source_evidence_id.clone(),
                    source_evidence_digest: source_evidence_digest.clone(),
                    targets: vec![PlanningResolutionTargetInput {
                        path: sprawl.path.clone(),
                        generation: 2,
                        target_kind: PlanningResolutionTargetKindInput::Changed,
                    }],
                },
            },
            &caller,
        )
        .await
        .expect("planning resolution");

    let unresolved = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("open resolution status")
        .scope
        .expect("open resolution scope");
    assert_eq!(unresolved.closure.resolutions.len(), 1);
    assert_eq!(
        unresolved.closure.resolutions[0].state,
        PlanningResolutionStateInput::Open
    );
    assert!(unresolved.closure.sprawl.is_empty());
    assert_closure_concise_equivalent(
        &unresolved,
        &concise_scope_status(&service, &repository, "P02").await,
    );

    let resolved_sprawl = Box::pin(advance_two_cycle_initiative_to_sprawl(
        &repository,
        &service,
        &workspace_id,
        &project,
        &caller,
        false,
    ))
    .await;
    submit_completed_through_closed_front_door(&service, &resolved_sprawl, &caller)
        .await
        .expect("resolved sprawl completion");

    let finalization = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project finalization");
    assert_eq!(finalization.stage, LifecycleStage::ProjectFinalization);
    let finalization = service
        .checkout_action(finalization, &caller)
        .await
        .expect("project finalization checkout");
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-status-fixture\"\nversion = \"1.1.0\"\n",
    )
    .expect("result version file");
    repository.commit_all("finalize populated status fixture");
    assert_eq!(
        verify_outcome(&service, &finalization, None).await["state"],
        "passed"
    );
    submit_completed_through_closed_front_door(&service, &finalization, &caller)
        .await
        .expect("project finalization submission");

    let project_status = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("populated project status");
    let project_scope = project_status.scope.as_ref().expect("project scope");
    let accepted = project_scope
        .planning
        .accepted
        .as_ref()
        .expect("current accepted planning");
    assert_eq!(accepted.snapshot_id, planning_snapshot_id);
    assert_eq!(accepted.snapshot_digest, planning_snapshot_digest);
    assert!(project_scope.planning.candidate.is_none());
    assert!(project_scope.planning.session.is_none());
    assert_eq!(project_scope.closure.sprawl.len(), 1);
    assert_eq!(project_scope.closure.resolutions.len(), 1);
    assert_eq!(project_scope.closure.cleanup.len(), 2);
    assert!(project_scope.closure.sprawl.len() <= 256);
    assert!(project_scope.closure.resolutions.len() <= 256);
    assert!(project_scope.closure.cleanup.len() <= 256);
    assert_eq!(
        project_scope.closure.sprawl[0].verdict,
        SprawlVerdictStatusInput::Clean
    );
    assert_eq!(project_scope.closure.sprawl[0].initiative_generation, 2);
    assert_eq!(
        project_scope.closure.resolutions[0].state,
        PlanningResolutionStateInput::Resolved
    );
    assert_eq!(
        project_scope.closure.resolutions[0].source_evidence_id,
        source_evidence_id
    );
    assert_eq!(
        project_scope.closure.resolutions[0].source_evidence_digest,
        source_evidence_digest
    );
    assert_eq!(
        project_scope.closure.resolutions[0].planning_snapshot_id,
        planning_snapshot_id
    );
    assert_eq!(
        project_scope.closure.resolutions[0].planning_snapshot_digest,
        planning_snapshot_digest
    );
    assert_eq!(
        project_scope.closure.resolutions[0].targets[0].path,
        "P02/I01"
    );
    assert_eq!(
        project_scope.closure.resolutions[0].targets[0].generation,
        2
    );
    assert_eq!(
        project_scope
            .closure
            .cleanup
            .iter()
            .map(|row| row.cycle_path.as_str())
            .collect::<Vec<_>>(),
        ["P02/I01/S01/C01", "P02/I01/S01/C02"]
    );
    assert!(
        project_scope
            .closure
            .cleanup
            .iter()
            .all(|row| row.state == CycleCleanupStateInput::Accepted)
    );
    let finalized = project_scope
        .closure
        .finalization
        .as_ref()
        .expect("current finalization");
    assert_eq!(finalized.project_path, project.to_string());
    assert_eq!(finalized.project_generation, 1);
    assert_eq!(finalized.version_path, "Cargo.toml");
    assert_eq!(finalized.version_decision.prior_version, "1.0.0");
    assert_eq!(finalized.version_decision.result_version, "1.1.0");
    assert_eq!(
        finalized.closure_evidence,
        vec![
            project_scope.closure.sprawl[0]
                .correctness_receipt_id
                .clone(),
            project_scope.closure.sprawl[0].result_id.clone(),
        ]
    );
    for digest in [
        &finalized.version_decision.decision_digest,
        &finalized.version_decision.basis.repository_digest,
        &finalized.version_decision.basis.planning_digest,
        &finalized.version_decision.basis.workflow_digest,
        &finalized.version_decision.basis.checks_digest,
        &finalized.version_decision.basis.constraints_digest,
        &finalized.version_files_digest,
        &finalized.lockfile_digest,
        &finalized.plugin_manifest_digest,
        &finalized.generated_plan_digest,
        &finalized.git_integrity_digest,
        &finalized.finalization_digest,
    ] {
        assert!(
            digest.starts_with("sha256:") && digest.len() == 71,
            "invalid persisted evidence digest {digest}"
        );
    }

    for (scope, expected_cleanup) in [
        ("P02", vec!["P02/I01/S01/C01", "P02/I01/S01/C02"]),
        ("P02/I01", vec!["P02/I01/S01/C01", "P02/I01/S01/C02"]),
        ("P02/I01/S01", vec!["P02/I01/S01/C01", "P02/I01/S01/C02"]),
        ("P02/I01/S01/C01", vec!["P02/I01/S01/C01"]),
        ("P02/I01/S01/C01/T01", vec!["P02/I01/S01/C01"]),
        ("P02/I01/S01/C02", vec!["P02/I01/S01/C02"]),
        ("P02/I01/S01/C02/T01", vec!["P02/I01/S01/C02"]),
    ] {
        let path = HierarchyPath::parse(scope).expect("status scope");
        let structured = service
            .store
            .lifecycle_status(&workspace_id, &path)
            .await
            .expect("structured closure status");
        let scoped = structured.scope.as_ref().expect("structured scope");
        assert_eq!(scoped.scope, scope);
        assert_eq!(scoped.closure.sprawl.len(), 1);
        assert_eq!(scoped.closure.resolutions.len(), 1);
        assert_eq!(
            scoped
                .closure
                .cleanup
                .iter()
                .map(|row| row.cycle_path.as_str())
                .collect::<Vec<_>>(),
            expected_cleanup
        );
        assert!(scoped.closure.finalization.is_some());
        let concise = concise_scope_status(&service, &repository, scope).await;
        assert_closure_concise_equivalent(scoped, &concise);
    }

    let before_replay = serde_json::to_value(&project_status).expect("status JSON");
    let concise_before = concise_scope_status(&service, &repository, "P02").await;
    service
        .store
        .rebuild_projections()
        .await
        .expect("closure status projection replay");
    let after_replay = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("replayed project status");
    assert_eq!(
        serde_json::to_value(&after_replay).expect("replayed status JSON"),
        before_replay
    );
    assert_eq!(
        concise_scope_status(&service, &repository, "P02").await,
        concise_before
    );
}

#[tokio::test]
async fn live_front_door_selects_and_submits_the_closure_protocol_in_order() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"1.5.0\"\n",
    )
    .expect("initial version file");
    repository.commit_all("establish project version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;

    let sprawl =
        advance_to_sprawl_action(&repository, &service, &workspace_id, &project, &caller).await;
    submit_completed_through_closed_front_door(&service, &sprawl, &caller)
        .await
        .expect("sprawl closure submission");

    let status = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("project finalization lifecycle status");
    assert_eq!(
        status.scope.expect("project scope").lifecycle_stage,
        LifecycleStageInput::from_stage(LifecycleStage::ProjectFinalization)
    );

    let finalization = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project finalization");
    assert_eq!(finalization.stage, LifecycleStage::ProjectFinalization);
    let prior_commit = repository.head();
    let prior_tree = git(
        &repository.canonical_path(),
        &["rev-parse", &format!("{prior_commit}^{{tree}}")],
    );
    let prior_blob = git(
        &repository.canonical_path(),
        &["rev-parse", &format!("{prior_commit}:Cargo.toml")],
    );
    let finalization = service
        .checkout_action(finalization, &caller)
        .await
        .expect("finalization checkout");
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"1.7.0\"\n",
    )
    .expect("version file");
    repository.commit_all("finalize project version");
    let result_commit = repository.head();
    let result_tree = git(
        &repository.canonical_path(),
        &["rev-parse", &format!("{result_commit}^{{tree}}")],
    );
    let result_blob = git(
        &repository.canonical_path(),
        &["rev-parse", &format!("{result_commit}:Cargo.toml")],
    );
    assert_eq!(
        verify_outcome(&service, &finalization, None).await["state"],
        "passed"
    );
    submit_completed_through_closed_front_door(&service, &finalization, &caller)
        .await
        .expect("finalization submission");
    let connection = service
        .store
        .database
        .connect()
        .expect("finalization state");
    let mut finalization_rows = connection
        .sql_query(
            "SELECT state, invalidated_sequence FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND generation = ?
               AND lifecycle_stage = 'project_finalization'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(finalization.path.clone()),
                Value::Integer(i64::try_from(finalization.generation).expect("generation")),
            ],
        )
        .await
        .expect("finalization state query");
    let finalization_row = finalization_rows
        .next()
        .await
        .expect("finalization row")
        .expect("finalization exists");
    assert_eq!(
        finalization_row.get::<String>(0).expect("state"),
        "accepted"
    );
    assert_eq!(
        finalization_row
            .get::<Option<i64>>(1)
            .expect("invalidation"),
        None
    );
    let mut version_rows = connection
        .sql_query(
            "SELECT classification, prior_version, result_version
             FROM coordination_version_decisions
             WHERE workspace_id = ? AND project_path = ? AND current = 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("version decision query");
    let version_row = version_rows
        .next()
        .await
        .expect("version decision row")
        .expect("version decision exists");
    assert_eq!(
        version_row.get::<String>(0).expect("classification"),
        "minor"
    );
    assert_eq!(
        version_row.get::<String>(1).expect("prior version"),
        "1.5.0"
    );
    assert_eq!(
        version_row.get::<String>(2).expect("result version"),
        "1.7.0"
    );
    let mut source_rows = connection
        .sql_query(
            "SELECT version_path, prior_version_commit, prior_version_tree,
                    prior_version_blob, prior_version_content_digest,
                    result_version_commit, result_version_tree, result_version_blob,
                    result_version_content_digest
             FROM coordination_project_finalization_receipts
             WHERE workspace_id = ? AND project_path = ? AND current = 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("immutable version source query");
    let source = source_rows
        .next()
        .await
        .expect("immutable version source row")
        .expect("immutable version source exists");
    assert_eq!(source.get::<String>(0).expect("version path"), "Cargo.toml");
    assert_eq!(source.get::<String>(1).expect("prior commit"), prior_commit);
    assert_eq!(source.get::<String>(2).expect("prior tree"), prior_tree);
    assert_eq!(source.get::<String>(3).expect("prior blob"), prior_blob);
    assert_eq!(
        source.get::<String>(4).expect("prior content digest"),
        crate::coordination::sha256::digest_hex(
            b"[package]\nname = \"closure-fixture\"\nversion = \"1.5.0\"\n"
        )
    );
    assert_eq!(
        source.get::<String>(5).expect("result commit"),
        result_commit
    );
    assert_eq!(source.get::<String>(6).expect("result tree"), result_tree);
    assert_eq!(source.get::<String>(7).expect("result blob"), result_blob);
    assert_eq!(
        source.get::<String>(8).expect("result content digest"),
        crate::coordination::sha256::digest_hex(
            b"[package]\nname = \"closure-fixture\"\nversion = \"1.7.0\"\n"
        )
    );

    let project_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project review");
    assert_eq!(project_review.stage, LifecycleStage::ProjectReview);
    assert_eq!(project_review.target_path, project);
    assert_eq!(project_review.dependencies, vec![project.clone()]);
    let project_review = service
        .checkout_action(project_review, &caller)
        .await
        .expect("project review checkout");
    let reviewer_prompt = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: project_review.path.clone(),
                generation: project_review.generation,
                context_digest: project_review.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("project review prompt");
    assert!(reviewer_prompt.structured_content.is_none());
    assert_eq!(
        verify_outcome(&service, &project_review, None).await["state"],
        "passed"
    );
    service
        .submit_closed(
            serde_json::from_value(serde_json::json!({
                "path": project_review.path,
                "session_id": null,
                "generation": project_review.generation,
                "context_digest": project_review.context_digest,
                "outcome": {
                    "disposition": "accepted",
                    "report": {"kind": "boundary", "disposition": "clean"}
                }
            }))
            .expect("project review acceptance request"),
            &caller,
        )
        .await
        .expect("project review acceptance");
    let status = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("generation lifecycle status");
    assert_eq!(
        status.scope.expect("project scope").lifecycle_stage,
        LifecycleStageInput::from_stage(LifecycleStage::GeneratedPlanningSnapshot)
    );
    let generation = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("generation action");
    assert_eq!(generation.stage, LifecycleStage::GeneratedPlanningSnapshot);
    assert_eq!(generation.dependencies, vec![project.clone()]);
    assert_eq!(
        action_dependencies(&service.store, &workspace_id, &project.to_string()).await,
        vec![project.to_string()]
    );

    let closure_tables = [
        ("coordination_closure_events", 11),
        ("coordination_cycle_publication_receipts", 1),
        ("coordination_cycle_cleanup_attempts", 1),
        ("coordination_cycle_cleanup_receipts", 1),
        ("coordination_sprawl_results", 1),
        ("coordination_version_decisions", 1),
        ("coordination_project_finalization_receipts", 1),
    ];
    for (table, expected) in closure_tables {
        assert_eq!(
            table_count(&service.store, table).await,
            expected,
            "{table}"
        );
    }
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"9.9.9\"\n",
    )
    .expect("worktree-only version value");
    service
        .store
        .rebuild_projections()
        .await
        .expect("typed closure projection rebuild");
    for (table, expected) in closure_tables {
        assert_eq!(
            table_count(&service.store, table).await,
            expected,
            "rebuilt {table}"
        );
    }
    service
        .store
        .purge_workspace(&workspace_id)
        .await
        .expect("typed closure purge");
    for (table, _) in closure_tables {
        assert_eq!(
            table_count(&service.store, table).await,
            0,
            "purged {table}"
        );
    }
}

#[tokio::test]
async fn live_project_finalization_classifies_unchanged_version_as_none_for_coupled_file_span() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"2.4.0\"\n",
    )
    .expect("initial version file");
    std::fs::write(
        repository.canonical_path().join("Cargo.lock"),
        "version = 3\n",
    )
    .expect("initial lockfile");
    repository.commit_all("establish project version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;

    let sprawl =
        advance_to_sprawl_action(&repository, &service, &workspace_id, &project, &caller).await;
    submit_completed_through_closed_front_door(&service, &sprawl, &caller)
        .await
        .expect("sprawl closure submission");
    let finalization = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project finalization");
    let finalization = service
        .checkout_action(finalization, &caller)
        .await
        .expect("finalization checkout");
    std::fs::write(
        repository.canonical_path().join("Cargo.lock"),
        "version = 3\n# refreshed coupled metadata\n",
    )
    .expect("coupled lockfile change");
    repository.commit_all("refresh coupled version metadata");
    assert_eq!(
        verify_outcome(&service, &finalization, None).await["state"],
        "passed"
    );
    submit_completed_through_closed_front_door(&service, &finalization, &caller)
        .await
        .expect("unchanged-version finalization submission");

    let connection = service.store.database.connect().expect("version decision");
    let mut rows = connection
        .sql_query(
            "SELECT classification, prior_version, result_version
             FROM coordination_version_decisions
             WHERE workspace_id = ? AND project_path = ? AND current = 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("version decision query");
    let row = rows
        .next()
        .await
        .expect("version decision row")
        .expect("version decision exists");
    assert_eq!(row.get::<String>(0).expect("classification"), "none");
    assert_eq!(row.get::<String>(1).expect("prior version"), "2.4.0");
    assert_eq!(row.get::<String>(2).expect("result version"), "2.4.0");

    let mut span_rows = connection
        .sql_query(
            "SELECT git_span_id FROM coordination_project_finalization_receipts
             WHERE workspace_id = ? AND project_path = ? AND current = 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("finalization span query");
    let span_id = span_rows
        .next()
        .await
        .expect("finalization span row")
        .expect("finalization span exists")
        .get::<String>(0)
        .expect("finalization span id");
    let wrong_parent = serde_json::to_string(&vec![
        crate::coordination::domain::GitObjectId::parse("f".repeat(40))
            .expect("wrong parent identity"),
    ])
    .expect("wrong parent JSON");
    connection
        .sql_execute(
            "UPDATE coordination_git_span_commits SET parents_json = ?
             WHERE git_span_id = ? AND ordinal = 1",
            vec![Value::Text(wrong_parent), Value::Text(span_id)],
        )
        .await
        .expect("tamper finalization predecessor parent");
    assert!(
        service.store.rebuild_projections().await.is_err(),
        "wrong finalization-span predecessor parent must reject replay"
    );
}

#[tokio::test]
async fn live_project_finalization_rejects_worktree_only_version_atomically() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"1.0.0\"\n",
    )
    .expect("initial version file");
    repository.commit_all("establish project version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let sprawl =
        advance_to_sprawl_action(&repository, &service, &workspace_id, &project, &caller).await;
    submit_completed_through_closed_front_door(&service, &sprawl, &caller)
        .await
        .expect("sprawl closure submission");
    let finalization = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project finalization");
    let finalization = service
        .checkout_action(finalization, &caller)
        .await
        .expect("finalization checkout");
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"1.1.0\"\n",
    )
    .expect("committed version file");
    repository.commit_all("commit finalization version");
    assert_eq!(
        verify_outcome(&service, &finalization, None).await["state"],
        "passed"
    );
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"9.9.9\"\n",
    )
    .expect("worktree-only version");
    assert!(
        submit_completed_through_closed_front_door(&service, &finalization, &caller)
            .await
            .is_err(),
        "dirty worktree-only version must not become finalization authority"
    );
    assert_eq!(
        table_count(&service.store, "coordination_version_decisions").await,
        0
    );
    assert_eq!(
        table_count(&service.store, "coordination_project_finalization_receipts").await,
        0
    );
}

#[tokio::test]
async fn tampered_finalization_predecessor_rejects_rebuild_and_restart_atomically() {
    let root = std::env::temp_dir().join(format!(
        "pisct-finalization-predecessor-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("restart directory");
    let database = root.join("coordination.db");
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) =
        submit_project_fixture_at_database(&policy, &database).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"3.2.0\"\n",
    )
    .expect("initial version file");
    repository.commit_all("establish project version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let sprawl =
        advance_to_sprawl_action(&repository, &service, &workspace_id, &project, &caller).await;
    submit_completed_through_closed_front_door(&service, &sprawl, &caller)
        .await
        .expect("sprawl closure submission");
    let finalization = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project finalization");
    let expected_predecessor = repository.head();
    let finalization = service
        .checkout_action(finalization, &caller)
        .await
        .expect("finalization checkout");
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"4.0.0\"\n",
    )
    .expect("major version change");
    repository.commit_all("finalize major project version");
    assert_eq!(
        verify_outcome(&service, &finalization, None).await["state"],
        "passed"
    );
    submit_completed_through_closed_front_door(&service, &finalization, &caller)
        .await
        .expect("project finalization submission");

    let connection = service.store.database.connect().expect("tamper connection");
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json FROM coordination_closure_events
             WHERE workspace_id = ? AND kind = 'project_finalized'",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("finalization event query");
    let row = rows
        .next()
        .await
        .expect("finalization event row")
        .expect("finalization event exists");
    let sequence = row.get::<i64>(0).expect("event sequence");
    let mut event = serde_json::from_str::<ClosureEvent>(
        &row.get::<String>(1).expect("finalization event payload"),
    )
    .expect("typed finalization event");
    let ClosureEvent::ProjectFinalized(receipt) = &mut event else {
        panic!("queried event must be project finalization");
    };
    assert_eq!(receipt.version_source.prior_commit, expected_predecessor);
    receipt.version_source.prior_commit = "f".repeat(40);
    receipt.finalization_digest.clear();
    receipt.finalization_digest = crate::coordination::sha256::digest_hex(
        &serde_json::to_vec(&("project-finalization-receipt:v1", receipt.as_ref()))
            .expect("tampered receipt digest input"),
    );
    let payload = serde_json::to_string(&event).expect("tampered event payload");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_closure_events_no_update;")
        .await
        .expect("drop closure update guard");
    connection
        .sql_execute(
            "UPDATE coordination_closure_events
             SET payload_json = ?, command_digest = ? WHERE sequence = ?",
            vec![
                Value::Text(payload.clone()),
                Value::Text(crate::coordination::sha256::digest_hex(payload.as_bytes())),
                Value::Integer(sequence),
            ],
        )
        .await
        .expect("tamper predecessor evidence");

    assert!(
        service.store.rebuild_projections().await.is_err(),
        "rebuild must reject a receipt rebound to a stale predecessor"
    );
    let mut projection_rows = connection
        .sql_query(
            "SELECT prior_version_commit
             FROM coordination_project_finalization_receipts
             WHERE workspace_id = ? AND project_path = ? AND current = 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("preserved projection query");
    assert_eq!(
        projection_rows
            .next()
            .await
            .expect("preserved projection row")
            .expect("preserved finalization projection")
            .get::<String>(0)
            .expect("preserved predecessor"),
        expected_predecessor,
        "failed rebuild must preserve the last valid projection"
    );
    drop(connection);
    drop(service);
    assert!(
        crate::coordination::store::CoordinationStore::open_isolated(&database)
            .await
            .is_err(),
        "restart must reject the stale predecessor evidence"
    );
    drop(repository);
    std::fs::remove_dir_all(root).expect("restart cleanup");
}

#[tokio::test]
async fn substituted_finalization_commit_with_forged_parent_rejects_rebuild_and_restart() {
    let root = std::env::temp_dir().join(format!(
        "pisct-finalization-object-parent-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("restart directory");
    let database = root.join("coordination.db");
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) =
        submit_project_fixture_at_database(&policy, &database).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"3.2.0\"\n",
    )
    .expect("initial version file");
    repository.commit_all("establish project version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let sprawl =
        advance_to_sprawl_action(&repository, &service, &workspace_id, &project, &caller).await;
    submit_completed_through_closed_front_door(&service, &sprawl, &caller)
        .await
        .expect("sprawl closure submission");
    let finalization = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project finalization");
    let expected_predecessor = repository.head();
    let different_predecessor = git(
        &repository.canonical_path(),
        &["rev-parse", &format!("{expected_predecessor}^")],
    );
    let finalization = service
        .checkout_action(finalization, &caller)
        .await
        .expect("finalization checkout");
    let result_manifest = "[package]\nname = \"closure-fixture\"\nversion = \"4.0.0\"\n";
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        result_manifest,
    )
    .expect("major version change");
    repository.commit_all("finalize major project version");
    assert_eq!(
        verify_outcome(&service, &finalization, None).await["state"],
        "passed"
    );
    submit_completed_through_closed_front_door(&service, &finalization, &caller)
        .await
        .expect("project finalization submission");

    git(
        &repository.canonical_path(),
        &[
            "switch",
            "-c",
            "substituted-finalization",
            &different_predecessor,
        ],
    );
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        result_manifest,
    )
    .expect("substituted result manifest");
    repository.commit_all("substituted finalization object");
    let substituted_commit = repository.head();
    let substituted_tree = git(
        &repository.canonical_path(),
        &["rev-parse", &format!("{substituted_commit}^{{tree}}")],
    );
    let substituted_blob = git(
        &repository.canonical_path(),
        &["rev-parse", &format!("{substituted_commit}:Cargo.toml")],
    );
    let substituted_change = git(
        &repository.canonical_path(),
        &[
            "diff-tree",
            "--no-commit-id",
            "--name-status",
            "-r",
            &substituted_commit,
            "--",
            "Cargo.toml",
        ],
    );
    let substituted_kind = substituted_change
        .split_whitespace()
        .next()
        .expect("substituted Cargo change kind");
    let changed_paths_json = serde_json::to_string(&serde_json::json!({
        "subject": "substituted finalization object",
        "changes": [{"kind": substituted_kind, "path": "Cargo.toml"}]
    }))
    .expect("substituted changed-path evidence");
    assert_eq!(
        git(
            &repository.canonical_path(),
            &["rev-parse", &format!("{substituted_commit}^")],
        ),
        different_predecessor
    );
    git(&repository.canonical_path(), &["switch", "main"]);

    let connection = service.store.database.connect().expect("tamper connection");
    let (span_id, _) = finalization_span_payload(&connection, &workspace_id).await;
    let forged_parents = serde_json::to_string(&vec![
        crate::coordination::domain::GitObjectId::parse(expected_predecessor.clone())
            .expect("expected predecessor identity"),
    ])
    .expect("forged parents JSON");
    connection
        .sql_execute_batch(
            "DROP TRIGGER coordination_git_events_no_update;
             DROP TRIGGER coordination_closure_events_no_update;",
        )
        .await
        .expect("drop immutable-row guards for tamper fixture");
    connection
        .sql_execute(
            "UPDATE coordination_git_span_commits
             SET commit_id = ?, tree_id = ?, parents_json = ?, changed_paths_json = ?
             WHERE git_span_id = ? AND ordinal = 1",
            vec![
                Value::Text(substituted_commit.clone()),
                Value::Text(substituted_tree.clone()),
                Value::Text(forged_parents.clone()),
                Value::Text(changed_paths_json.clone()),
                Value::Text(span_id.clone()),
            ],
        )
        .await
        .expect("substitute persisted finalization commit");
    connection
        .sql_execute(
            "UPDATE coordination_git_spans SET head_commit = ? WHERE git_span_id = ?",
            vec![
                Value::Text(substituted_commit.clone()),
                Value::Text(span_id.clone()),
            ],
        )
        .await
        .expect("substitute persisted finalization head");
    tamper_git_checkpoint_span(
        &connection,
        &span_id,
        &substituted_commit,
        &substituted_tree,
        &forged_parents,
        &changed_paths_json,
    )
    .await;
    tamper_finalization_result_receipt(
        &connection,
        &workspace_id,
        &substituted_commit,
        &substituted_tree,
        &substituted_blob,
        result_manifest.as_bytes(),
    )
    .await;

    let projection_before = service
        .store
        .git_projection_snapshot()
        .await
        .expect("tampered projection snapshot")
        .canonical_bytes()
        .expect("tampered projection bytes");
    assert!(
        service.store.rebuild_projections().await.is_err(),
        "rebuild must reject a substituted object whose persisted parent was forged"
    );
    assert_eq!(
        service
            .store
            .git_projection_snapshot()
            .await
            .expect("projection after rejected rebuild")
            .canonical_bytes()
            .expect("projection bytes after rejected rebuild"),
        projection_before,
        "object validation must fail before rebuilding any Git projection"
    );
    drop(connection);
    drop(service);
    assert!(
        crate::coordination::store::CoordinationStore::open_isolated(&database)
            .await
            .is_err(),
        "restart must reject the substituted object's actual parent"
    );
    drop(repository);
    std::fs::remove_dir_all(root).expect("restart cleanup");
}

#[tokio::test]
async fn multicommit_finalization_rejects_interior_tree_and_path_evidence_tamper() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"5.0.0\"\n",
    )
    .expect("initial version file");
    std::fs::write(
        repository.canonical_path().join("Cargo.lock"),
        "version = 3\n",
    )
    .expect("initial lockfile");
    repository.commit_all("establish project version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let sprawl =
        advance_to_sprawl_action(&repository, &service, &workspace_id, &project, &caller).await;
    submit_completed_through_closed_front_door(&service, &sprawl, &caller)
        .await
        .expect("sprawl closure submission");
    let finalization = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("project finalization");
    let finalization = service
        .checkout_action(finalization, &caller)
        .await
        .expect("finalization checkout");
    std::fs::write(
        repository.canonical_path().join("Cargo.lock"),
        "version = 3\n# regenerated\n",
    )
    .expect("first finalization change");
    repository.commit_all("refresh version lock metadata");
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"5.1.0\"\n",
    )
    .expect("second finalization change");
    repository.commit_all("finalize minor project version");
    assert_eq!(
        verify_outcome(&service, &finalization, None).await["state"],
        "passed"
    );
    submit_completed_through_closed_front_door(&service, &finalization, &caller)
        .await
        .expect("ordinary multi-commit finalization submission");

    let connection = service.store.database.connect().expect("tamper connection");
    let (span_id, _) = finalization_span_payload(&connection, &workspace_id).await;
    let mut rows = connection
        .sql_query(
            "SELECT tree_id, changed_paths_json FROM coordination_git_span_commits
             WHERE git_span_id = ? ORDER BY ordinal",
            vec![Value::Text(span_id.clone())],
        )
        .await
        .expect("multi-commit span query");
    let first = rows
        .next()
        .await
        .expect("first commit row")
        .expect("first commit exists");
    let first_payload = first.get::<String>(1).expect("first change payload");
    let second = rows
        .next()
        .await
        .expect("second commit row")
        .expect("second commit exists");
    let second_tree = second.get::<String>(0).expect("second commit tree");
    let mut forged_payload = serde_json::from_str::<serde_json::Value>(&first_payload)
        .expect("typed first change payload");
    forged_payload["subject"] = serde_json::json!("forged interior evidence");
    forged_payload["changes"][0]["kind"] = serde_json::json!("T");
    connection
        .sql_execute(
            "UPDATE coordination_git_span_commits SET tree_id = ?, changed_paths_json = ?
             WHERE git_span_id = ? AND ordinal = 1",
            vec![
                Value::Text(second_tree),
                Value::Text(serde_json::to_string(&forged_payload).expect("forged payload JSON")),
                Value::Text(span_id),
            ],
        )
        .await
        .expect("tamper interior tree and path evidence");
    assert!(
        service.store.rebuild_projections().await.is_err(),
        "rebuild must reject coordinated interior tree and changed-path tampering"
    );
}

async fn finalization_span_payload(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
) -> (String, String) {
    let mut rows = connection
        .sql_query(
            "SELECT receipt.git_span_id, span_commit.changed_paths_json
             FROM coordination_project_finalization_receipts AS receipt
             JOIN coordination_git_span_commits AS span_commit
               ON span_commit.git_span_id = receipt.git_span_id
             WHERE receipt.workspace_id = ? AND receipt.current = 1
             ORDER BY span_commit.ordinal LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("finalization span payload query");
    let row = rows
        .next()
        .await
        .expect("finalization span payload row")
        .expect("finalization span payload exists");
    (
        row.get::<String>(0).expect("finalization span id"),
        row.get::<String>(1).expect("finalization changed paths"),
    )
}

async fn tamper_git_checkpoint_span(
    connection: &turso::Connection,
    span_id: &str,
    commit_id: &str,
    tree_id: &str,
    parents_json: &str,
    changed_paths_json: &str,
) {
    let mut rows = connection
        .sql_query(
            "SELECT sequence, content_json FROM coordination_git_events ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await
        .expect("Git checkpoint query");
    let mut updates = Vec::new();
    while let Some(row) = rows.next().await.expect("Git checkpoint row") {
        let sequence = row.get::<i64>(0).expect("Git checkpoint sequence");
        let mut content = serde_json::from_str::<serde_json::Value>(
            &row.get::<String>(1).expect("Git checkpoint content"),
        )
        .expect("typed Git checkpoint");
        let mut changed = false;
        for span in content["projection"]["tables"]["coordination_git_spans"]
            .as_array_mut()
            .expect("Git-span checkpoint rows")
        {
            if span[0]["value"].as_str() == Some(span_id) {
                span[5]["value"] = serde_json::json!(commit_id);
                changed = true;
            }
        }
        for commit in content["projection"]["tables"]["coordination_git_span_commits"]
            .as_array_mut()
            .expect("Git-span-commit checkpoint rows")
        {
            if commit[0]["value"].as_str() == Some(span_id)
                && commit[2]["value"].as_i64() == Some(1)
            {
                commit[3]["value"] = serde_json::json!(commit_id);
                commit[4]["value"] = serde_json::json!(tree_id);
                commit[5]["value"] = serde_json::json!(parents_json);
                commit[6]["value"] = serde_json::json!(changed_paths_json);
                changed = true;
            }
        }
        if changed {
            updates.push((
                sequence,
                serde_json::to_string(&content).expect("Git checkpoint JSON"),
            ));
        }
    }
    for (sequence, content) in updates {
        connection
            .sql_execute(
                "UPDATE coordination_git_events SET content_json = ? WHERE sequence = ?",
                vec![Value::Text(content), Value::Integer(sequence)],
            )
            .await
            .expect("tamper Git checkpoint span");
    }
}

async fn tamper_finalization_result_receipt(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    result_commit: &str,
    result_tree: &str,
    result_blob: &str,
    result_content: &[u8],
) {
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json FROM coordination_closure_events
             WHERE workspace_id = ? AND kind = 'project_finalized'",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("finalization event query");
    let row = rows
        .next()
        .await
        .expect("finalization event row")
        .expect("finalization event exists");
    let sequence = row.get::<i64>(0).expect("finalization event sequence");
    let mut event = serde_json::from_str::<ClosureEvent>(
        &row.get::<String>(1).expect("finalization event payload"),
    )
    .expect("typed finalization event");
    let ClosureEvent::ProjectFinalized(receipt) = &mut event else {
        panic!("queried event must be project finalization");
    };
    receipt.version_source.result_commit = result_commit.to_owned();
    receipt.version_source.result_tree = result_tree.to_owned();
    receipt.version_source.result_blob = result_blob.to_owned();
    receipt.version_source.result_content_digest =
        crate::coordination::sha256::digest_hex(result_content);
    receipt.finalization_digest.clear();
    receipt.finalization_digest = crate::coordination::sha256::digest_hex(
        &serde_json::to_vec(&("project-finalization-receipt:v1", receipt.as_ref()))
            .expect("tampered receipt digest input"),
    );
    let payload = serde_json::to_string(&event).expect("tampered event payload");
    connection
        .sql_execute(
            "UPDATE coordination_closure_events SET payload_json = ?, command_digest = ?
             WHERE sequence = ?",
            vec![
                Value::Text(payload.clone()),
                Value::Text(crate::coordination::sha256::digest_hex(payload.as_bytes())),
                Value::Integer(sequence),
            ],
        )
        .await
        .expect("tamper finalization result receipt");
}

#[test]
fn closed_submit_admits_typed_cycle_cleanup_evidence() {
    serde_json::from_value::<FinalCoordinatorSubmitRequest>(serde_json::json!({
        "path": "P02/I01/S01/C01",
        "session_id": null,
        "generation": 1,
        "context_digest": format!("sha256:{}", "a".repeat(64)),
        "outcome": {
            "disposition": "cycle_cleanup",
            "result": "blocked",
            "attempt_generation": 1,
            "publication": {
                "publication_id": "cycle-publication-1",
                "publication_digest": format!("sha256:{}", "b".repeat(64)),
                "remote_readback_sha": "1".repeat(40)
            },
            "process_audit": {
                "all_owned_processes_closed": false,
                "evidence": "reviewer process 42 remained live"
            },
            "authority_roots": [{
                "disposition": "cleaned",
                "authority_root": "/tmp/pisct-cleanup-root",
                "cargo_invocation": "cargo clean",
                "succeeded": false,
                "outcome_evidence": "cargo clean exited with status 1"
            }],
            "failure_summary": "owned process and cargo cleanup remain incomplete"
        }
    }))
    .expect("typed cycle-cleanup coordinator submission");

    assert!(
        serde_json::from_value::<FinalCoordinatorSubmitRequest>(serde_json::json!({
            "path": "P02/I01/S01/C01",
            "session_id": null,
            "generation": 1,
            "context_digest": format!("sha256:{}", "a".repeat(64)),
            "outcome": {
                "disposition": "cycle_cleanup",
                "result": "blocked",
                "attempt_generation": 1,
                "publication": {
                    "publication_id": "cycle-publication-1",
                    "publication_digest": format!("sha256:{}", "b".repeat(64)),
                    "remote_readback_sha": "1".repeat(40)
                },
                "authority_roots": [],
                "failure_summary": "missing process evidence"
            }
        }))
        .is_err(),
        "cleanup process evidence is required by the closed union"
    );
}

#[tokio::test]
async fn live_front_door_blocks_cleanup_until_an_admin_returns_a_fresh_generation() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    Box::pin(accept_planning_actions(
        &service,
        &workspace_id,
        &project,
        &caller,
    ))
    .await;
    let cleanup = Box::pin(advance_to_cycle_cleanup(
        &repository,
        &service,
        &workspace_id,
        &project,
        &caller,
    ))
    .await;
    let cleanup_prompt = Box::pin(frozen_prompt_for_assignment(
        &service,
        &workspace_id,
        &cleanup,
    ))
    .await;
    let cleanup_publication = cleanup_prompt
        .cycle_cleanup_publication
        .expect("cleanup prompt publication readback");
    assert_eq!(cleanup_publication.remote_readback_sha.len(), 40);

    let generic = Box::pin(submit_completed_through_closed_front_door(
        &service, &cleanup, &caller,
    ))
    .await
    .expect_err("cleanup must reject the generic completed outcome");
    assert!(generic.into_failure().message.contains("cleanup"));

    let blocked_request = Box::pin(cycle_cleanup_request(
        &service,
        &workspace_id,
        &cleanup,
        false,
    ))
    .await;
    let mut wrong_value = serde_json::to_value(&blocked_request).expect("cleanup request JSON");
    wrong_value["outcome"]["publication"]["publication_digest"] =
        serde_json::Value::String(format!("sha256:{}", "f".repeat(64)));
    let wrong = Box::pin(service.submit_closed(
        serde_json::from_value(wrong_value).expect("wrong publication request"),
        &caller,
    ))
    .await
    .expect_err("wrong cleanup publication must fail");
    assert!(
        wrong
            .into_failure()
            .message
            .contains("publication evidence")
    );
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_attempts").await,
        0
    );

    let blocked = Box::pin(service.submit_closed(blocked_request.clone(), &caller))
        .await
        .expect("blocked cleanup receipt");
    assert_eq!(blocked.outcome, SubmissionDisposition::Blocked);
    assert!(matches!(
        blocked.cycle_cleanup,
        Some(crate::coordination::closure::CycleCleanupOutcome::Blocked(
            _
        ))
    ));
    let exact_retry = Box::pin(service.submit_closed(blocked_request.clone(), &caller))
        .await
        .expect("exact blocked cleanup retry");
    assert_eq!(blocked, exact_retry);
    let mut changed_value = serde_json::to_value(&blocked_request).expect("blocked request JSON");
    changed_value["outcome"]["failure_summary"] =
        serde_json::Value::String("a different failure under the reused generation".into());
    Box::pin(service.submit_closed(
        serde_json::from_value(changed_value).expect("changed blocked request"),
        &caller,
    ))
    .await
    .expect_err("changed blocked cleanup retry must fail");
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_attempts").await,
        1
    );
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_receipts").await,
        0
    );
    assert_eq!(
        table_count(&service.store, "coordination_cycle_publication_receipts").await,
        1,
        "blocked cleanup preserves publication evidence"
    );
    assert!(matches!(
        service.store.next_action(&workspace_id, &project).await,
        Ok(action) if action.stage == LifecycleStage::CycleCleanup
            && action.state == StoredAssignmentState::Blocked
    ));

    let inspected = service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: cleanup.path.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("inspect blocked cleanup");
    let inspected = serde_json::to_value(inspected.0).expect("inspection JSON");
    let selection = inspected["scope_action"]["checkout_request"]["selection"].clone();
    let resume = service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Checkout {
                scope: cleanup.path.clone(),
                selection: serde_json::from_value(selection).expect("blocked selection"),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .err()
        .expect("blocked cleanup cannot resume the same generation");
    assert!(
        resume
            .into_failure()
            .message
            .contains("administrative return")
    );

    service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReturnAssignment {
                    path: cleanup.path.clone(),
                    generation: cleanup.generation,
                    context_digest: cleanup.context_digest.clone(),
                    reason: "retry cleanup after closing the owned process".into(),
                },
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("return blocked cleanup");
    let cleanup_path = HierarchyPath::parse(&cleanup.path).expect("cleanup path");
    let retry = checkout_next(&service, &repository, &workspace_id, &cleanup_path).await;
    assert_eq!(
        retry.stage,
        LifecycleStageInput::from_stage(LifecycleStage::CycleCleanup)
    );
    assert_eq!(retry.generation, cleanup.generation + 1);
    assert_eq!(
        Box::pin(verify_outcome(&service, &retry, None)).await["state"],
        "not_applicable"
    );

    let accepted_request = cycle_cleanup_request(&service, &workspace_id, &retry, true).await;
    let accepted = service
        .submit_closed(accepted_request.clone(), &caller)
        .await
        .expect("fresh cleanup succeeds");
    assert_eq!(accepted.outcome, SubmissionDisposition::Completed);
    assert!(matches!(
        accepted.cycle_cleanup,
        Some(crate::coordination::closure::CycleCleanupOutcome::Accepted(
            _
        ))
    ));
    assert_eq!(
        service
            .submit_closed(accepted_request, &caller)
            .await
            .expect("accepted cleanup exact retry"),
        accepted
    );
    assert_eq!(
        service
            .submit_closed(blocked_request, &caller)
            .await
            .expect("blocked cleanup retry remains receipt-first after recovery"),
        blocked
    );
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_attempts").await,
        2
    );
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_receipts").await,
        1
    );
    assert_eq!(
        service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("later gate after cleanup")
            .stage,
        LifecycleStage::InitiativeReview
    );

    service
        .store
        .rebuild_projections()
        .await
        .expect("blocked and accepted cleanup rebuild");
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_attempts").await,
        2
    );
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_receipts").await,
        1
    );
    service
        .store
        .purge_workspace(&workspace_id)
        .await
        .expect("cleanup purge");
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_attempts").await,
        0
    );
    assert_eq!(
        table_count(&service.store, "coordination_cycle_cleanup_receipts").await,
        0
    );
}

#[tokio::test]
async fn project_review_rejection_invalidates_finalization_and_reopens_implementation() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"1.0.0\"\n",
    )
    .expect("initial version file");
    repository.commit_all("establish project version");
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let review =
        advance_to_project_review(&repository, &service, &workspace_id, &project, &caller).await;

    let receipt = service
        .submit_closed(
            serde_json::from_value(serde_json::json!({
                "path": review.path,
                "session_id": null,
                "generation": review.generation,
                "context_digest": review.context_digest,
                "outcome": {
                    "disposition": "changes_requested",
                    "report": {
                        "kind": "boundary",
                        "disposition": "changes_requested",
                        "findings": [{
                            "task_path": "P02/I01/S01/C01/T01",
                            "task_generation": 1,
                            "severity": "high",
                            "summary": "Project closure needs correction.",
                            "detail": "The exact task evidence in the finalized project span is rejected."
                        }]
                    }
                }
            }))
            .expect("project changes-request request"),
            &caller,
        )
        .await
        .expect("project review rejection");
    assert_eq!(receipt.outcome, SubmissionDisposition::ChangesRequested);
    let status = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("reopened implementation status");
    assert_eq!(
        status.scope.expect("project status").lifecycle_stage,
        LifecycleStageInput::from_stage(LifecycleStage::Implementation)
    );
    let connection = service
        .store
        .database
        .connect()
        .expect("finalization query");
    let mut rows = connection
        .sql_query(
            "SELECT current FROM coordination_project_finalization_receipts
             WHERE workspace_id = ? AND project_path = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("finalization invalidation query");
    assert_eq!(
        rows.next()
            .await
            .expect("finalization row")
            .expect("finalization receipt")
            .get::<i64>(0)
            .expect("current"),
        0
    );
    assert_eq!(
        service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("reseeded implementation")
            .stage,
        LifecycleStage::Implementation
    );
    service
        .store
        .rebuild_projections()
        .await
        .expect("project rejection rebuild");
    let status = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("rebuilt implementation status");
    assert_eq!(
        status
            .scope
            .expect("rebuilt project status")
            .lifecycle_stage,
        LifecycleStageInput::from_stage(LifecycleStage::Implementation)
    );
}

#[tokio::test]
async fn live_front_door_persists_sprawl_escalation_and_exact_planning_resolution() {
    let policy = required_git_policy(
        &["closure-git-integrity"],
        &["worker", "reviewer", "coordinator"],
        &[
            "task_focused",
            "cycle_unit",
            "initiative_full",
            "project_finalization",
        ],
    );
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let sprawl =
        advance_to_sprawl_action(&repository, &service, &workspace_id, &project, &caller).await;
    let git_spans_before = table_count(&service.store, "coordination_git_spans").await;
    let receipt = service
        .submit_closed(
            FinalCoordinatorSubmitRequest {
                path: sprawl.path.clone(),
                session_id: None,
                generation: sprawl.generation,
                context_digest: sprawl.context_digest.clone(),
                outcome: SubmissionOutcomeInput::Sprawl(SprawlSubmissionInput {
                    disposition: SprawlDisposition::Sprawl,
                    verdict: SprawlVerdictInput::ReportWithEscalations,
                    normalized_result:
                        r#"{"verdict":"report_with_escalations","summary":"split follow-up"}"#
                            .into(),
                }),
            },
            &caller,
        )
        .await
        .expect("sprawl escalation submission");
    assert_eq!(receipt.outcome, SubmissionDisposition::ReturnedAssignment);
    assert!(matches!(
        service.store.next_action(&workspace_id, &project).await,
        Err(LifecycleError::NoEligibleAction(_))
    ));

    let connection = service.store.database.connect().expect("closure read");
    let mut rows = connection
        .sql_query(
            "SELECT result_id, result_digest FROM coordination_sprawl_results
             WHERE workspace_id = ? AND initiative_path = ? AND current = 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sprawl.path.clone()),
            ],
        )
        .await
        .expect("sprawl result query");
    let row = rows
        .next()
        .await
        .expect("sprawl row")
        .expect("sprawl result exists");
    let source_evidence_id = row.get::<String>(0).expect("result id");
    let source_evidence_digest = row.get::<String>(1).expect("result digest");
    drop(rows);
    drop(connection);

    let planning_context =
        planning_context_for_caller(&service, &workspace_id, &project, &caller).await;
    let revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        &sprawl.path,
        "Split the escalated follow-up into a revised initiative generation.",
    )
    .await;
    let planning_session = service
        .store
        .planning_session_view(&workspace_id, &project)
        .await
        .expect("planning session readback")
        .expect("active planning session");
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: planning_context.authorization.session_id,
                    generation: planning_context.authorization.generation,
                    context_digest: planning_context.authorization.context_digest,
                    repository_basis_digest: planning_session.repository_basis_digest,
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("replacement planning publication");
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;

    let connection = service.store.database.connect().expect("closure read");
    let mut planning_rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_closure_events
             WHERE workspace_id = ? AND kind = 'planning_accepted' ORDER BY sequence DESC LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("accepted planning query");
    let planning_event = serde_json::from_str::<crate::coordination::closure::ClosureEvent>(
        &planning_rows
            .next()
            .await
            .expect("planning row")
            .expect("accepted planning exists")
            .get::<String>(0)
            .expect("planning payload"),
    )
    .expect("accepted planning event");
    let crate::coordination::closure::ClosureEvent::PlanningAccepted(planning) = planning_event
    else {
        panic!("planning query returned a different event")
    };
    let exact_planning = AcceptedPlanningReferenceInput {
        project_path: planning.project_path.clone(),
        project_generation: planning.project_generation,
        snapshot_id: planning.snapshot_id.clone(),
        snapshot_digest: planning.snapshot_digest.clone(),
        review_receipt_id: planning.review_receipt_id.clone(),
        review_receipt_digest: planning.review_receipt_digest.clone(),
    };
    let operation = CoordinatorPublishOperation::PlanningResolution {
        path: project.to_string(),
        link_id: "live-escalation-resolution".into(),
        planning: exact_planning,
        source_evidence_id,
        source_evidence_digest,
        targets: vec![PlanningResolutionTargetInput {
            path: sprawl.path.clone(),
            generation: 2,
            target_kind: PlanningResolutionTargetKindInput::Changed,
        }],
    };
    let first = service
        .publish(
            CoordinatorPublishRequest {
                command: operation.clone(),
            },
            &caller,
        )
        .await
        .expect("planning resolution");
    let retry = service
        .publish(CoordinatorPublishRequest { command: operation }, &caller)
        .await
        .expect("planning resolution retry");
    assert_eq!(first, retry);
    assert_eq!(
        table_count(&service.store, "coordination_planning_resolution_links").await,
        1
    );
    let events_before_stale = table_count(&service.store, "coordination_closure_events").await;
    let stale = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningResolution {
                    path: project.to_string(),
                    link_id: "stale-live-resolution".into(),
                    planning: AcceptedPlanningReferenceInput {
                        project_path: planning.project_path,
                        project_generation: planning.project_generation,
                        snapshot_id: planning.snapshot_id,
                        snapshot_digest: format!("sha256:{}", "f".repeat(64)),
                        review_receipt_id: planning.review_receipt_id,
                        review_receipt_digest: planning.review_receipt_digest,
                    },
                    source_evidence_id: "unrelated".into(),
                    source_evidence_digest: format!("sha256:{}", "e".repeat(64)),
                    targets: vec![PlanningResolutionTargetInput {
                        path: sprawl.path.clone(),
                        generation: 2,
                        target_kind: PlanningResolutionTargetKindInput::Changed,
                    }],
                },
            },
            &caller,
        )
        .await;
    assert!(stale.is_err());
    assert_eq!(
        table_count(&service.store, "coordination_closure_events").await,
        events_before_stale
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        git_spans_before
    );

    service
        .store
        .rebuild_projections()
        .await
        .expect("sprawl resolution rebuild");
    assert_eq!(
        table_count(&service.store, "coordination_planning_resolution_links").await,
        1
    );
    service
        .store
        .purge_workspace(&workspace_id)
        .await
        .expect("sprawl resolution purge");
    assert_eq!(
        table_count(&service.store, "coordination_planning_resolution_links").await,
        0
    );
}

async fn advance_to_project_review(
    repository: &SubmitRepository,
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) -> AssignmentView {
    let sprawl = advance_to_sprawl_action(repository, service, workspace_id, project, caller).await;
    submit_completed_through_closed_front_door(service, &sprawl, caller)
        .await
        .expect("sprawl closure submission");
    let finalization = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("project finalization");
    assert_eq!(finalization.stage, LifecycleStage::ProjectFinalization);
    let finalization = service
        .checkout_action(finalization, caller)
        .await
        .expect("project finalization checkout");
    std::fs::write(
        repository.canonical_path().join("Cargo.toml"),
        "[package]\nname = \"closure-fixture\"\nversion = \"1.0.1\"\n",
    )
    .expect("project version change");
    repository.commit_all("finalize project before rejection");
    assert_eq!(
        verify_outcome(service, &finalization, None).await["state"],
        "passed"
    );
    submit_completed_through_closed_front_door(service, &finalization, caller)
        .await
        .expect("project finalization submission");
    let review = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("project review");
    assert_eq!(review.stage, LifecycleStage::ProjectReview);
    assert_eq!(review.dependencies, vec![project.clone()]);
    let review = service
        .checkout_action(review, caller)
        .await
        .expect("project review checkout");
    assert_eq!(
        verify_outcome(service, &review, None).await["state"],
        "passed"
    );
    review
}

async fn latest_accepted_planning_reference(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
) -> AcceptedPlanningReferenceInput {
    let connection = service
        .store
        .database
        .connect()
        .expect("accepted planning connection");
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_closure_events
             WHERE workspace_id = ? AND kind = 'planning_accepted'
             ORDER BY sequence DESC LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("accepted planning query");
    let event = serde_json::from_str::<ClosureEvent>(
        &rows
            .next()
            .await
            .expect("accepted planning row read")
            .expect("accepted planning row")
            .get::<String>(0)
            .expect("accepted planning payload"),
    )
    .expect("accepted planning event");
    let ClosureEvent::PlanningAccepted(planning) = event else {
        panic!("accepted planning query returned another closure event")
    };
    AcceptedPlanningReferenceInput {
        project_path: planning.project_path,
        project_generation: planning.project_generation,
        snapshot_id: planning.snapshot_id,
        snapshot_digest: planning.snapshot_digest,
        review_receipt_id: planning.review_receipt_id,
        review_receipt_digest: planning.review_receipt_digest,
    }
}

async fn advance_two_cycle_initiative_to_sprawl(
    repository: &SubmitRepository,
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
    exercise_blocked_cleanup: bool,
) -> AssignmentView {
    let mut blocked_cleanup_exercised = false;
    loop {
        let action = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("next two-cycle closure action");
        match action.stage {
            LifecycleStage::Implementation => {
                let assignment = service
                    .checkout_action(action, caller)
                    .await
                    .expect("implementation checkout");
                let file_stem = assignment
                    .path
                    .to_ascii_lowercase()
                    .replace(['/', '-'], "_");
                let source = repository
                    .canonical_path()
                    .join("src")
                    .join(format!("{file_stem}_g{}.rs", assignment.generation));
                std::fs::create_dir_all(source.parent().expect("source parent"))
                    .expect("source directory");
                std::fs::write(
                    source,
                    format!("pub fn {file_stem}_g{}() {{}}\n", assignment.generation),
                )
                .expect("implementation source");
                repository.commit_all("implement status fixture task");
                assert_eq!(
                    verify_outcome(service, &assignment, None).await["state"],
                    "passed"
                );
                submit_outcome(service, &assignment, SubmissionOutcome::Completed)
                    .await
                    .expect("implementation completion");
            }
            LifecycleStage::TaskReview | LifecycleStage::HolisticCycleReview => {
                let assignment = service
                    .checkout_action(action, caller)
                    .await
                    .expect("cycle review checkout");
                assert_eq!(
                    verify_outcome(service, &assignment, None).await["state"],
                    "passed"
                );
                service
                    .store
                    .transition_boundary_review_accepted_closed(
                        workspace_id,
                        &HierarchyPath::parse(&assignment.path).expect("cycle review path"),
                        assignment.generation,
                        &ContextDigest::parse(&assignment.context_digest)
                            .expect("cycle review context"),
                        usize::MAX,
                    )
                    .await
                    .expect("cycle review acceptance");
            }
            LifecycleStage::CyclePublication => {
                let assignment = service
                    .checkout_action(action, caller)
                    .await
                    .expect("cycle publication checkout");
                let verification = verify_outcome(service, &assignment, None).await;
                assert!(matches!(
                    verification["state"].as_str(),
                    Some("passed" | "incomplete")
                ));
                let prepared = service
                    .publish(
                        CoordinatorPublishRequest {
                            command: CoordinatorPublishOperation::PublicationPrepare {
                                path: assignment.path.clone(),
                                target: PublicationTargetInput::Fsck,
                                snapshot_digest: assignment.planning_snapshot_digest.clone(),
                            },
                        },
                        caller,
                    )
                    .await
                    .expect("publication prepare");
                let CoordinatorPublishResult::Operation(prepared) = prepared else {
                    panic!("publication prepare returned a document revision receipt");
                };
                let prepared = prepared
                    .publication_preparation
                    .expect("publication preparation");
                service
                    .publish(
                        CoordinatorPublishRequest {
                            command: CoordinatorPublishOperation::PublicationAttestation {
                                path: assignment.path.clone(),
                                target: PublicationTargetInput::Fsck,
                                snapshot_digest: assignment.planning_snapshot_digest.clone(),
                                expected_head: prepared.expected_head,
                                prepared_operation_digest: prepared.prepared_operation_digest,
                                one_use_proof: format!(
                                    "status-readback-{}-{}",
                                    assignment.path.replace('/', "-"),
                                    assignment.generation
                                ),
                            },
                        },
                        caller,
                    )
                    .await
                    .expect("publication attestation");
                submit_completed_through_closed_front_door(service, &assignment, caller)
                    .await
                    .expect("cycle publication completion");
            }
            LifecycleStage::CycleCleanup => {
                let mut assignment = service
                    .checkout_action(action, caller)
                    .await
                    .expect("cycle cleanup checkout");
                assert_eq!(
                    verify_outcome(service, &assignment, None).await["state"],
                    "not_applicable"
                );
                if exercise_blocked_cleanup
                    && !blocked_cleanup_exercised
                    && assignment.path == "P02/I01/S01/C01"
                {
                    let blocked = service
                        .submit_closed(
                            cycle_cleanup_request(service, workspace_id, &assignment, false).await,
                            caller,
                        )
                        .await
                        .expect("blocked cleanup");
                    assert_eq!(blocked.outcome, SubmissionDisposition::Blocked);
                    let blocked_status = service
                        .store
                        .lifecycle_status(
                            workspace_id,
                            &HierarchyPath::parse(&assignment.path).expect("blocked cleanup path"),
                        )
                        .await
                        .expect("blocked cleanup status")
                        .scope
                        .expect("blocked cleanup scope");
                    assert_eq!(blocked_status.closure.cleanup.len(), 1);
                    assert_eq!(
                        blocked_status.closure.cleanup[0].state,
                        CycleCleanupStateInput::Blocked
                    );
                    assert_eq!(
                        blocked_status.closure.cleanup[0].action_generation,
                        assignment.generation
                    );
                    assert_closure_concise_equivalent(
                        &blocked_status,
                        &concise_scope_status(service, repository, &assignment.path).await,
                    );
                    service
                        .admin_correct(
                            Parameters(AdminCorrectionRequest {
                                correction: AdminCorrectionOperation::ReturnAssignment {
                                    path: assignment.path.clone(),
                                    generation: assignment.generation,
                                    context_digest: assignment.context_digest.clone(),
                                    reason: "retry populated status cleanup".into(),
                                },
                            }),
                            caller_metadata(&repository.canonical_path()),
                        )
                        .await
                        .expect("return blocked cleanup");
                    assignment = checkout_next(
                        service,
                        repository,
                        workspace_id,
                        &HierarchyPath::parse(&assignment.path).expect("cleanup retry path"),
                    )
                    .await;
                    assert_eq!(
                        verify_outcome(service, &assignment, None).await["state"],
                        "not_applicable"
                    );
                    blocked_cleanup_exercised = true;
                }
                let accepted = service
                    .submit_closed(
                        cycle_cleanup_request(service, workspace_id, &assignment, true).await,
                        caller,
                    )
                    .await
                    .expect("accepted cleanup");
                assert_eq!(accepted.outcome, SubmissionDisposition::Completed);
            }
            LifecycleStage::InitiativeReview => {
                let assignment = service
                    .checkout_action(action, caller)
                    .await
                    .expect("initiative review checkout");
                assert_eq!(
                    verify_outcome(service, &assignment, None).await["state"],
                    "passed"
                );
                service
                    .store
                    .transition_boundary_review_accepted_closed(
                        workspace_id,
                        &HierarchyPath::parse(&assignment.path).expect("initiative path"),
                        assignment.generation,
                        &ContextDigest::parse(&assignment.context_digest)
                            .expect("initiative review context"),
                        usize::MAX,
                    )
                    .await
                    .expect("initiative review acceptance");
                let sprawl = service
                    .store
                    .next_action(workspace_id, project)
                    .await
                    .expect("sprawl action");
                assert_eq!(sprawl.stage, LifecycleStage::SprawlReview);
                let sprawl = service
                    .checkout_action(sprawl, caller)
                    .await
                    .expect("sprawl checkout");
                assert_eq!(
                    verify_outcome(service, &sprawl, None).await["state"],
                    "not_applicable"
                );
                return sprawl;
            }
            stage => panic!("unexpected two-cycle closure stage {stage:?}"),
        }
    }
}

async fn concise_scope_status(
    service: &CoordinationService,
    repository: &SubmitRepository,
    path: &str,
) -> String {
    let response = service
        .coordinator_status(
            Parameters(status_scope_request(path)),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("concise coordinator status");
    assert!(response.structured_content.is_none());
    assert_eq!(response.content.len(), 1);
    response.content[0]
        .as_text()
        .expect("concise coordinator status text")
        .text
        .clone()
}

fn status_token(value: impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .expect("status enum JSON")
        .as_str()
        .expect("status enum token")
        .to_owned()
}

fn assert_closure_concise_equivalent(
    structured: &crate::coordination::role::ScopedStatusView,
    concise: &str,
) {
    assert!(concise.ends_with('\n'));
    assert!(!concise.contains('\r'));
    assert!(
        concise
            .lines()
            .all(|line| line.chars().all(|character| !character.is_control())),
        "concise status contains a control character: {concise:?}"
    );
    let mut expected = Vec::new();
    for row in &structured.closure.sprawl {
        expected.push(format!(
            "sprawl {} generation={} verdict={} result={} correctness={}",
            row.initiative_path,
            row.initiative_generation,
            status_token(row.verdict),
            row.result_digest,
            row.correctness_receipt_digest,
        ));
    }
    for row in &structured.closure.resolutions {
        expected.push(format!(
            "planning_resolution {} source={} generation={} state={} targets={}",
            row.link_id,
            row.source_initiative_path,
            row.source_initiative_generation,
            status_token(row.state),
            row.targets.len(),
        ));
    }
    for row in &structured.closure.cleanup {
        expected.push(format!(
            "cycle_cleanup {} generation={} state={} publication={} readback={}",
            row.cycle_path,
            row.cycle_generation,
            status_token(row.state),
            row.publication_digest,
            row.remote_readback_sha,
        ));
    }
    if let Some(row) = &structured.closure.finalization {
        expected.push(format!(
            "project_finalization {} generation={} version={} prior={} result={} git_span={}",
            row.project_path,
            row.project_generation,
            status_token(row.version_decision.classification),
            row.version_decision.prior_version,
            row.version_decision.result_version,
            row.git_span_id,
        ));
    } else {
        expected.push("project_finalization -".into());
    }
    let lines = concise.lines().collect::<Vec<_>>();
    let positions = expected
        .iter()
        .map(|expected| {
            lines
                .iter()
                .position(|line| line == expected)
                .unwrap_or_else(|| panic!("concise status omitted structured row {expected:?}"))
        })
        .collect::<Vec<_>>();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "concise closure rows differ from structured deterministic order: {positions:?}"
    );
}

async fn advance_to_sprawl_action(
    repository: &SubmitRepository,
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) -> AssignmentView {
    let cleanup =
        advance_to_cycle_cleanup(repository, service, workspace_id, project, caller).await;
    service
        .submit_closed(
            cycle_cleanup_request(service, workspace_id, &cleanup, true).await,
            caller,
        )
        .await
        .expect("cycle cleanup submission");

    let initiative = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("initiative correctness");
    assert_eq!(initiative.stage, LifecycleStage::InitiativeReview);
    let initiative = service
        .checkout_action(initiative, caller)
        .await
        .expect("initiative checkout");
    assert_eq!(
        verify_outcome(service, &initiative, None).await["state"],
        "passed"
    );
    service
        .store
        .transition_boundary_review_accepted_closed(
            workspace_id,
            &HierarchyPath::parse(&initiative.path).expect("initiative path"),
            initiative.generation,
            &ContextDigest::parse(&initiative.context_digest).expect("initiative context"),
            usize::MAX,
        )
        .await
        .expect("initiative correctness acceptance");

    let sprawl = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("sprawl review");
    assert_eq!(sprawl.stage, LifecycleStage::SprawlReview);
    let sprawl = service
        .checkout_action(sprawl, caller)
        .await
        .expect("sprawl checkout");
    assert_eq!(
        verify_outcome(service, &sprawl, None).await["state"],
        "not_applicable"
    );
    sprawl
}

async fn advance_to_cycle_cleanup(
    repository: &SubmitRepository,
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) -> AssignmentView {
    let worker = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("implementation");
    let worker = service
        .checkout_action(worker, caller)
        .await
        .expect("checkout");
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(service, &worker, None).await["state"],
        "passed"
    );
    submit_outcome(service, &worker, SubmissionOutcome::Completed)
        .await
        .expect("implementation completion");

    for expected in [
        LifecycleStage::TaskReview,
        LifecycleStage::HolisticCycleReview,
    ] {
        let review = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("review action");
        assert_eq!(review.stage, expected);
        let review = service
            .checkout_action(review, caller)
            .await
            .expect("checkout");
        assert_eq!(
            verify_outcome(service, &review, None).await["state"],
            "passed"
        );
        service
            .store
            .transition_boundary_review_accepted_closed(
                workspace_id,
                &HierarchyPath::parse(&review.path).expect("review path"),
                review.generation,
                &ContextDigest::parse(&review.context_digest).expect("review context"),
                usize::MAX,
            )
            .await
            .expect("review acceptance");
    }

    for expected in [
        LifecycleStage::CyclePublication,
        LifecycleStage::CycleCleanup,
    ] {
        let action = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("cycle closure action");
        assert_eq!(action.stage, expected);
        let action = service
            .checkout_action(action, caller)
            .await
            .expect("checkout");
        if expected == LifecycleStage::CyclePublication {
            let verification = verify_outcome(service, &action, None).await;
            assert!(matches!(
                verification["state"].as_str(),
                Some("passed" | "incomplete")
            ));
            let prepared = service
                .publish(
                    CoordinatorPublishRequest {
                        command: CoordinatorPublishOperation::PublicationPrepare {
                            path: action.path.clone(),
                            target: PublicationTargetInput::Fsck,
                            snapshot_digest: action.planning_snapshot_digest.clone(),
                        },
                    },
                    caller,
                )
                .await
                .expect("publication prepare");
            let CoordinatorPublishResult::Operation(prepared) = prepared else {
                panic!("publication prepare returned a document revision receipt");
            };
            let prepared = prepared
                .publication_preparation
                .expect("publication preparation");
            service
                .publish(
                    CoordinatorPublishRequest {
                        command: CoordinatorPublishOperation::PublicationAttestation {
                            path: action.path.clone(),
                            target: PublicationTargetInput::Fsck,
                            snapshot_digest: action.planning_snapshot_digest.clone(),
                            expected_head: prepared.expected_head,
                            prepared_operation_digest: prepared.prepared_operation_digest,
                            one_use_proof: "cycle-publication-readback".into(),
                        },
                    },
                    caller,
                )
                .await
                .expect("publication attestation");
            submit_completed_through_closed_front_door(service, &action, caller)
                .await
                .expect("cycle publication submission");
        } else {
            assert_eq!(
                verify_outcome(service, &action, None).await["state"],
                "not_applicable"
            );
            return action;
        }
    }
    unreachable!("cycle-cleanup stage is part of the workflow")
}

async fn cycle_cleanup_request(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    assignment: &AssignmentView,
    succeeds: bool,
) -> FinalCoordinatorSubmitRequest {
    let connection = service
        .store
        .database
        .connect()
        .expect("cleanup request connection");
    let mut rows = connection
        .sql_query(
            "SELECT publication_id, publication_digest, remote_readback_sha
             FROM coordination_cycle_publication_receipts
             WHERE workspace_id = ? AND cycle_path = ? AND current = 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(assignment.path.clone()),
            ],
        )
        .await
        .expect("cleanup publication query");
    let row = rows
        .next()
        .await
        .expect("cleanup publication row")
        .expect("cleanup publication exists");
    let publication_id = row.get::<String>(0).expect("publication id");
    let publication_digest = row.get::<String>(1).expect("publication digest");
    let remote_readback_sha = row.get::<String>(2).expect("readback SHA");
    let root = if std::path::Path::new(&assignment.repository.worktree_root)
        .join("Cargo.toml")
        .is_file()
    {
        serde_json::json!({
            "disposition": "cleaned",
            "authority_root": assignment.repository.worktree_root,
            "cargo_invocation": "cargo clean",
            "succeeded": succeeds,
            "outcome_evidence": if succeeds {
                "cargo clean exited successfully"
            } else {
                "cargo clean exited unsuccessfully"
            }
        })
    } else {
        serde_json::json!({
            "disposition": "not_applicable",
            "authority_root": assignment.repository.worktree_root,
            "repository_kind_evidence": "the accepted repository basis has no Cargo.toml"
        })
    };
    serde_json::from_value(serde_json::json!({
        "path": assignment.path,
        "session_id": null,
        "generation": assignment.generation,
        "context_digest": assignment.context_digest,
        "outcome": {
            "disposition": "cycle_cleanup",
            "result": if succeeds { "accepted" } else { "blocked" },
            "attempt_generation": assignment.generation,
            "publication": {
                "publication_id": publication_id,
                "publication_digest": publication_digest,
                "remote_readback_sha": remote_readback_sha
            },
            "process_audit": {
                "all_owned_processes_closed": succeeds,
                "evidence": if succeeds {
                    "all known worker, reviewer, and coordinator processes are closed"
                } else {
                    "one known coordinator-owned process remains live"
                }
            },
            "authority_roots": [root],
            "failure_summary": if succeeds {
                serde_json::Value::Null
            } else {
                serde_json::Value::String("owned process and cargo cleanup remain incomplete".into())
            }
        }
    }))
    .expect("typed cleanup request")
}

async fn submit_completed_through_closed_front_door(
    service: &CoordinationService,
    assignment: &AssignmentView,
    caller: &CallerWorkspace,
) -> Result<SubmissionReceipt, ToolError> {
    service
        .submit_closed(
            FinalCoordinatorSubmitRequest {
                path: assignment.path.clone(),
                session_id: None,
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
                outcome: SubmissionOutcomeInput::Completed(CompletedSubmissionInput {
                    disposition: CompletedDisposition::Completed,
                }),
            },
            caller,
        )
        .await
}
use crate::coordination::{
    issues::NormalizedIssueCreate,
    role::{
        IssuePriorityInput,
        issue_contract::{IssueCreateRequest, IssueCreateRowInput},
    },
};

#[tokio::test]
async fn newer_planning_snapshot_rejects_submit_before_role_or_git_mutation() {
    let (_repository, service, workspace_id, project, assignment) = stale_submit_fixture().await;
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before stale submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;
    publish_duplicate_snapshot(&service.store, &workspace_id, &project).await;
    let result = submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await;
    assert!(result.is_err(), "stale assignment was submitted");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after stale submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(
                &workspace_id,
                &HierarchyPath::parse(&assignment.path).expect("assignment path"),
                assignment.generation,
                &ContextDigest::parse(assignment.context_digest.clone()).expect("context"),
            )
            .await
            .expect("assignment remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn promotion_restarts_only_changed_assignment_and_dependency_closure() {
    let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;

    let first = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("first implementation");
    assert_eq!(first.target_path.to_string(), "P02/I01/S01/C01/T01");
    let first_assignment = service
        .checkout_action(first, &caller)
        .await
        .expect("first checkout");
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &first_assignment, None).await["state"],
        "not_applicable"
    );
    submit_outcome(&service, &first_assignment, SubmissionOutcome::Completed)
        .await
        .expect("first completion");
    let first_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("first task review");
    let first_review_assignment = service
        .checkout_action(first_review, &caller)
        .await
        .expect("first review checkout");
    assert_eq!(
        verify_outcome(&service, &first_review_assignment, None).await["state"],
        "not_applicable"
    );
    submit_outcome(
        &service,
        &first_review_assignment,
        SubmissionOutcome::Completed,
    )
    .await
    .expect("first review completion");
    submit_outcome(
        &service,
        &first_review_assignment,
        SubmissionOutcome::Accepted,
    )
    .await
    .expect("first review acceptance");

    let second = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("second implementation");
    let second_before = second.action_id.clone();
    let accepted_snapshot = second
        .planning_snapshot_id
        .as_ref()
        .expect("accepted planning basis")
        .to_string();
    let second_assignment = service
        .checkout_action(second, &caller)
        .await
        .expect("second checkout");
    let accepted_render = service
        .store
        .render_project_candidate(&workspace_id, &project)
        .await
        .expect("accepted project render");
    assert!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("second reservation")
            .is_some()
    );
    submit_outcome(&service, &second_assignment, SubmissionOutcome::Returned)
        .await
        .expect("return second assignment before replacement publication");
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("returned assignment reservation"),
        None
    );
    let accepted_first_before =
        accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await;
    let snapshot = revise_document_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T02",
        "Revised second task objective.",
    )
    .await;
    assert_eq!(
        service
            .store
            .render_project_candidate(&workspace_id, &project)
            .await
            .expect("candidate does not replace accepted render"),
        accepted_render
    );

    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("interrupted status")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::PlanningReview
    );
    assert_eq!(
        accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await,
        accepted_first_before
    );
    assert!(!action_is_invalidated(&service.store, &second_before).await);
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("returned second reservation"),
        None
    );
    service
        .worker_prompt(
            Parameters(PromptRequest {
                path: second_assignment.path.clone(),
                generation: second_assignment.generation,
                context_digest: second_assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("candidate review freezes the accepted-basis worker prompt");
    let second_during_review = active_action(
        &service.store,
        &workspace_id,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    assert_eq!(second_during_review.0, 1);
    assert_eq!(second_during_review.1, "returned");
    assert_eq!(
        second_during_review.2.as_deref(),
        Some(accepted_snapshot.as_str())
    );

    let planning_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("replacement planning review");
    assert_eq!(planning_review.stage, LifecycleStage::PlanningReview);
    assert_eq!(planning_review.generation, 4);
    let review_worktree = repository.add_worktree();
    service
        .store
        .register_git_worktree(&workspace_id, &project, &review_worktree)
        .await
        .expect("review worktree registration");
    let review_caller = caller_workspace(&review_worktree).await;
    let planning_assignment = service
        .checkout_action(planning_review, &review_caller)
        .await
        .expect("replacement planning checkout");
    assert_eq!(
        verify_outcome(&service, &planning_assignment, None).await["state"],
        "not_applicable"
    );
    submit_outcome(&service, &planning_assignment, SubmissionOutcome::Completed)
        .await
        .expect("replacement planning completion");
    submit_outcome(&service, &planning_assignment, SubmissionOutcome::Accepted)
        .await
        .expect("replacement planning acceptance");
    assert!(action_is_invalidated(&service.store, &second_before).await);
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("released second reservation"),
        None
    );
    assert!(
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: second_assignment.path.clone(),
                    generation: second_assignment.generation,
                    context_digest: second_assignment.context_digest.clone(),
                }),
                CallerMetadata::without_turn_metadata(),
            )
            .await
            .is_err()
    );
    let second_after = active_action(
        &service.store,
        &workspace_id,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    assert_eq!(second_after.0, 2);
    assert_eq!(second_after.1, "pending");
    assert_eq!(second_after.2.as_deref(), Some(snapshot.as_str()));
    assert_ne!(
        service
            .store
            .render_project_candidate(&workspace_id, &project)
            .await
            .expect("promoted project render"),
        accepted_render
    );
    let resumed = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("resumed implementation");
    assert_eq!(resumed.target_path.to_string(), "P02/I01/S01/C01/T02");
    assert_eq!(resumed.generation, 2);

    let before_rebuild = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before rebuild");
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild projections");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after rebuild"),
        before_rebuild
    );
    repository.remove_worktree(&review_worktree);
}

#[tokio::test]
async fn new_candidate_child_waits_for_clean_replacement_promotion() {
    let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let creation = planning_context_for(&service, &repository, &workspace_id, &project).await;

    let snapshot = create_task_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T02",
        "Added Task",
        creation,
    )
    .await;

    assert!(
        !active_action_exists(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await
    );
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("new snapshot review");
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("new snapshot review checkout");
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["state"],
        "not_applicable"
    );
    submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("new snapshot review completion");
    submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("new snapshot review acceptance");
    let added = active_action(
        &service.store,
        &workspace_id,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    assert_eq!(added.0, 1);
    assert_eq!(added.1, "pending");
    assert_eq!(added.2.as_deref(), Some(snapshot.as_str()));
    let resumed = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("first existing task remains next");
    assert_eq!(resumed.target_path.to_string(), "P02/I01/S01/C01/T01");
    let role_before_rebuild = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before post-candidate replay");
    service
        .store
        .rebuild_projections()
        .await
        .expect("post-candidate authoring replay");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after post-candidate replay"),
        role_before_rebuild
    );
    assert!(
        !active_action_exists(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T03",
            "implement",
        )
        .await
    );
}

#[tokio::test]
async fn revised_snapshot_rolls_back_core_and_role_together_after_quiescence() {
    let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation");
    let action_id = worker.action_id.clone();
    let assignment = service
        .checkout_action(worker, &caller)
        .await
        .expect("implementation checkout");
    submit_outcome(&service, &assignment, SubmissionOutcome::Returned)
        .await
        .expect("return implementation before planning publication");
    let session = service
        .store
        .open_planning_session(
            &workspace_id,
            &project,
            caller.repository_directory(),
            caller.observation().worktree_root(),
        )
        .await
        .expect("replacement planning session");
    let revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "A replacement objective that must roll back.",
    )
    .await;
    let prior_snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("prior snapshot")
        .snapshot_id()
        .to_string();
    let prior_role = service
        .store
        .role_projection_bytes()
        .await
        .expect("prior role projection");
    let prior_cursor = service
        .store
        .core_workspace_cursor(&workspace_id)
        .await
        .expect("prior core cursor");
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("prior reservation"),
        None
    );
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER fail_planning_proposal
             BEFORE INSERT ON coordination_role_events
             WHEN NEW.command_kind = 'planning_snapshot_proposed'
             BEGIN
                 SELECT RAISE(ABORT, 'forced planning proposal failure');
             END;",
        )
        .await
        .expect("failure trigger");

    let result = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: session.session_id.clone(),
                    generation: session.generation,
                    context_digest: session.context_digest.clone(),
                    repository_basis_digest: session.repository_basis_digest.clone(),
                    revisions: revisions.clone(),
                },
            },
            &caller,
        )
        .await;
    assert!(
        result.is_err(),
        "forced planning proposal unexpectedly succeeded"
    );
    connection
        .sql_execute_batch("DROP TRIGGER fail_planning_proposal;")
        .await
        .expect("drop failure trigger");
    assert_eq!(
        service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("snapshot after rollback")
            .snapshot_id()
            .to_string(),
        prior_snapshot
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after rollback"),
        prior_role
    );
    assert_eq!(
        service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("core cursor after rollback"),
        prior_cursor
    );
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("reservation after rollback"),
        None
    );
    assert!(!action_is_invalidated(&service.store, &action_id).await);
    assert!(
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .is_err()
    );

    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: session.session_id,
                    generation: session.generation,
                    context_digest: session.context_digest,
                    repository_basis_digest: session.repository_basis_digest,
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("retry after rollback");
}

#[tokio::test]
async fn returned_candidate_preserves_accepted_execution_and_rejects_nested_publication() {
    returned_candidate_preservation_case().await;
}

fn returned_candidate_preservation_case() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>
{
    Box::pin(async move {
        let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, three_independent_task_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let first_worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("accepted-basis implementation");
        let first_assignment = service
            .checkout_action(first_worker, &caller)
            .await
            .expect("first implementation checkout");
        repository.commit_source_change();
        assert_eq!(
            verify_outcome(&service, &first_assignment, None).await["state"],
            "not_applicable"
        );
        submit_outcome(&service, &first_assignment, SubmissionOutcome::Completed)
            .await
            .expect("first implementation completion");
        let first_review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("first task review");
        let first_review_assignment = service
            .checkout_action(first_review, &caller)
            .await
            .expect("first task review checkout");
        assert_eq!(
            verify_outcome(&service, &first_review_assignment, None).await["state"],
            "not_applicable"
        );
        submit_outcome(
            &service,
            &first_review_assignment,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("first task review completion");
        submit_outcome(
            &service,
            &first_review_assignment,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("first task review acceptance");

        let worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("second accepted-basis implementation");
        let worker_action_id = worker.action_id.clone();
        let worker_assignment = service
            .checkout_action(worker, &caller)
            .await
            .expect("second implementation checkout");
        assert!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation")
                .is_some()
        );
        submit_outcome(&service, &worker_assignment, SubmissionOutcome::Returned)
            .await
            .expect("return worker before candidate publication");
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("returned worker reservation"),
            None
        );
        let session = service
            .store
            .open_planning_session(
                &workspace_id,
                &project,
                caller.repository_directory(),
                caller.observation().worktree_root(),
            )
            .await
            .expect("replacement planning session");
        let accepted_before = planning_basis(&service.store, &workspace_id, &project).await;
        let finding_id = record_planning_finding(
            &service.store,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
        )
        .await;
        let protected_evidence_before =
            protected_evidence_bytes(&service.store, &workspace_id).await;
        let revisions = prepare_revised_document_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
            "Candidate objective that will be returned.",
        )
        .await;
        service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        session_id: session.session_id.clone(),
                        generation: session.generation,
                        context_digest: session.context_digest.clone(),
                        repository_basis_digest: session.repository_basis_digest.clone(),
                        revisions,
                    },
                },
                &caller,
            )
            .await
            .expect("candidate proposal");
        let proposed = planning_basis(&service.store, &workspace_id, &project).await;
        assert_eq!(proposed.0, accepted_before.0);
        assert!(proposed.1.is_some());
        assert_eq!(proposed.2.as_deref(), Some("implementation"));
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("preserved worker reservation"),
            None
        );
        let review_before_rebuild = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("candidate review before rebuild");
        assert_eq!(review_before_rebuild.stage, LifecycleStage::PlanningReview);
        let role_before_rebuild = service
            .store
            .role_projection_bytes()
            .await
            .expect("active candidate projection before rebuild");
        service
            .store
            .rebuild_projections()
            .await
            .expect("active candidate replay");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("active candidate projection after rebuild"),
            role_before_rebuild
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            proposed
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after active candidate replay"),
            None
        );
        assert_eq!(
            service
                .store
                .next_action(&workspace_id, &project)
                .await
                .expect("candidate review after rebuild"),
            review_before_rebuild
        );
        let frozen_role = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before frozen worker submissions");
        let verification_count =
            table_count(&service.store, "coordination_verification_runs").await;
        for outcome in [SubmissionOutcome::Returned, SubmissionOutcome::Completed] {
            let failure = submit_outcome(&service, &worker_assignment, outcome)
                .await
                .expect_err("accepted-basis submission must freeze during candidate review")
                .into_failure();
            assert!(
                failure.message.contains("assignment context is stale"),
                "unexpected frozen-submission failure: {}",
                failure.message
            );
        }
        let verification_failure = service
            .coordinator_verify(
                Parameters(VerifyRequest {
                    path: worker_assignment.path.clone(),
                    generation: worker_assignment.generation,
                    context_digest: worker_assignment.context_digest.clone(),
                    check_ids: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("persisted worker verification must freeze during candidate review")
            .into_failure();
        assert!(
            verification_failure
                .message
                .contains("verification authority or repository state changed"),
            "unexpected frozen-verification failure: {}",
            verification_failure.message
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after frozen worker submissions"),
            frozen_role
        );
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            verification_count
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after frozen submissions"),
            None
        );
        assert_eq!(
            protected_evidence_bytes(&service.store, &workspace_id).await,
            protected_evidence_before
        );
        let accepted_before_guards =
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await;
        let third_dependencies_before =
            action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03").await;
        let role_before_guards = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before candidate mutation guards");
        let dependency_error = service
            .store
            .edit_action_dependencies(
                &workspace_id,
                &HierarchyPath::parse("P02/I01/S01/C01/T03").expect("third task path"),
                1,
                vec![HierarchyPath::parse("P02/I01/S01/C01/T01").expect("dependency task path")],
                Vec::new(),
            )
            .await
            .expect_err("candidate review must freeze dependency edits");
        assert!(matches!(
            dependency_error,
            LifecycleError::PlanningCandidateActive(_)
        ));
        let reopen_error = service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ReopenAccepted {
                        path: first_review_assignment.path.clone(),
                        generation: first_review_assignment.generation,
                        context_digest: first_review_assignment.context_digest.clone(),
                        reason: "candidate review must freeze accepted correction".into(),
                    },
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .err()
            .expect("candidate review must freeze accepted reopening")
            .into_failure();
        assert!(
            reopen_error.message.contains("planning candidate"),
            "unexpected candidate correction failure: {}",
            reopen_error.message
        );
        let finding_error = service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ResolveFinding {
                        path: worker_assignment.path.clone(),
                        generation: worker_assignment.generation,
                        context_digest: worker_assignment.context_digest.clone(),
                        finding_id: finding_id.clone(),
                        reason: "candidate review must freeze accepted finding resolution".into(),
                    },
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .err()
            .expect("candidate review must freeze accepted finding resolution")
            .into_failure();
        assert!(
            finding_error
                .message
                .contains("assignment context is stale"),
            "unexpected candidate finding failure: {}",
            finding_error.message
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after candidate mutation guards"),
            role_before_guards
        );
        assert_eq!(
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01",).await,
            accepted_before_guards
        );
        assert_eq!(
            action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03",).await,
            third_dependencies_before
        );

        let nested_revisions = prepare_revised_document_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
            "A second candidate must not replace the active candidate.",
        )
        .await;
        let core_before_nested = service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("core cursor before nested proposal");
        let role_before_nested = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before nested proposal");
        let nested = service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        session_id: session.session_id.clone(),
                        generation: session.generation,
                        context_digest: session.context_digest.clone(),
                        repository_basis_digest: session.repository_basis_digest.clone(),
                        revisions: nested_revisions,
                    },
                },
                &caller,
            )
            .await
            .expect_err("nested planning candidate must be rejected");
        let nested = nested.into_failure();
        assert!(
            nested.message.contains("already has a planning candidate"),
            "unexpected nested-candidate failure: {}",
            nested.message
        );
        assert_eq!(
            service
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .expect("core cursor after nested proposal"),
            core_before_nested
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after nested proposal"),
            role_before_nested
        );

        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("candidate review");
        let review_worktree = repository.add_worktree();
        service
            .store
            .register_git_worktree(&workspace_id, &project, &review_worktree)
            .await
            .expect("candidate review worktree");
        let review_caller = caller_workspace(&review_worktree).await;
        let review_assignment = service
            .checkout_action(review, &review_caller)
            .await
            .expect("candidate review checkout");
        let review_reservation = service
            .store
            .active_git_reservation(&workspace_id, &review_worktree)
            .await
            .expect("review reservation")
            .expect("active review reservation");
        let role_before_return_failure = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before return failure");
        let basis_before_return_failure =
            planning_basis(&service.store, &workspace_id, &project).await;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute_batch(
                "CREATE TRIGGER fail_planning_return
             BEFORE INSERT ON coordination_role_events
             WHEN NEW.command_kind = 'planning_snapshot_administratively_returned'
             BEGIN
                 SELECT RAISE(ABORT, 'forced planning return failure');
             END;",
            )
            .await
            .expect("return failure trigger");
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
            .await
            .expect_err("forced planning return must fail");
        connection
            .sql_execute_batch("DROP TRIGGER fail_planning_return;")
            .await
            .expect("drop return failure trigger");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after return failure"),
            role_before_return_failure
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before_return_failure
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &review_worktree)
                .await
                .expect("review reservation after return failure"),
            Some(review_reservation)
        );
        let review_path = HierarchyPath::parse(&review_assignment.path).expect("review path");
        let review_context =
            ContextDigest::parse(review_assignment.context_digest.clone()).expect("review context");
        assert_eq!(
            service
                .store
                .current_action_for_request(
                    &workspace_id,
                    &review_path,
                    review_assignment.generation,
                    &review_context,
                )
                .await
                .expect("review remains current after return failure")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
            .await
            .expect("candidate review return");
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &review_worktree)
                .await
                .expect("review reservation after return"),
            None
        );

        assert_eq!(
            service
                .store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("resumed lifecycle")
                .scope
                .expect("scoped status")
                .lifecycle_stage,
            LifecycleStageInput::Implementation
        );
        let returned = planning_basis(&service.store, &workspace_id, &project).await;
        assert_eq!(returned.0, accepted_before.0);
        assert_eq!(returned.1, None);
        assert_eq!(returned.2, None);
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        assert_eq!(
            active_action(
                &service.store,
                &workspace_id,
                "P02/I01/S01/C01/T02",
                "implement",
            )
            .await
            .1,
            "returned"
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after return"),
            None
        );
        assert_eq!(
            protected_evidence_bytes(&service.store, &workspace_id).await,
            protected_evidence_before
        );
        assert!(finding_is_current(&service.store, &finding_id).await);
        assert_eq!(
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01",).await,
            accepted_before_guards
        );
        assert_eq!(
            action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03",).await,
            third_dependencies_before
        );
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: worker_assignment.path.clone(),
                    generation: worker_assignment.generation,
                    context_digest: worker_assignment.context_digest.clone(),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("returned accepted-basis worker remains unavailable");
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
            .await
            .expect_err("returned candidate result must be stale");

        let before_rebuild = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before returned replay");
        service
            .store
            .rebuild_projections()
            .await
            .expect("returned candidate replay");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after returned replay"),
            before_rebuild
        );
        let assignments_before_corrupt_rebuild = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments before corrupt return replay");
        let basis_before_corrupt_rebuild =
            planning_basis(&service.store, &workspace_id, &project).await;
        tamper_role_event_payload(
            &service.store,
            "planning_snapshot_administratively_returned",
            |payload| {
                payload["recovery"]["discarded_action_ids"]
                    .as_array_mut()
                    .expect("discarded action array")
                    .push(serde_json::json!(worker_action_id));
            },
        )
        .await;
        let replay_error = service
            .store
            .rebuild_projections()
            .await
            .expect_err("tampered return closure must fail replay");
        assert!(
            replay_error
                .to_string()
                .contains("returned planning candidate discard set is invalid"),
            "unexpected corrupt-return replay error: {replay_error}"
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignments after corrupt return replay"),
            assignments_before_corrupt_rebuild
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before_corrupt_rebuild
        );
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        repository.remove_worktree(&review_worktree);
    })
}

#[tokio::test]
async fn candidate_acceptance_rolls_back_invalidation_and_finding_together() {
    let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation");
    let worker_action_id = worker.action_id.clone();
    let worker_assignment = service
        .checkout_action(worker, &caller)
        .await
        .expect("implementation checkout");
    service
        .store
        .active_git_reservation(&workspace_id, &repository.canonical_path())
        .await
        .expect("worker reservation")
        .expect("active worker reservation");
    submit_outcome(&service, &worker_assignment, SubmissionOutcome::Returned)
        .await
        .expect("return worker before replacement publication");
    let finding_id = record_planning_finding(
        &service.store,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
    )
    .await;
    revise_document_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "Candidate objective for atomic promotion.",
    )
    .await;
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("candidate review");
    let review_worktree = repository.add_worktree();
    service
        .store
        .register_git_worktree(&workspace_id, &project, &review_worktree)
        .await
        .expect("review worktree");
    let review_caller = caller_workspace(&review_worktree).await;
    let review_assignment = service
        .checkout_action(review, &review_caller)
        .await
        .expect("candidate review checkout");
    assert_eq!(
        verify_outcome(&service, &review_assignment, None).await["state"],
        "not_applicable"
    );
    submit_outcome(&service, &review_assignment, SubmissionOutcome::Completed)
        .await
        .expect("candidate review completion");

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before promotion failure");
    let basis_before = planning_basis(&service.store, &workspace_id, &project).await;
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER fail_planning_promotion
             BEFORE INSERT ON coordination_role_events
             WHEN NEW.command_kind = 'planning_snapshot_accepted_with_review'
             BEGIN
                 SELECT RAISE(ABORT, 'forced planning promotion failure');
             END;",
        )
        .await
        .expect("promotion failure trigger");
    submit_outcome(&service, &review_assignment, SubmissionOutcome::Accepted)
        .await
        .expect_err("forced planning promotion must fail");
    connection
        .sql_execute_batch("DROP TRIGGER fail_planning_promotion;")
        .await
        .expect("drop promotion failure trigger");

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after promotion failure"),
        role_before
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before
    );
    assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
    assert!(finding_is_current(&service.store, &finding_id).await);
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("returned worker reservation after failed promotion"),
        None
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(
                &workspace_id,
                &project,
                review_assignment.generation,
                &ContextDigest::parse(review_assignment.context_digest.clone())
                    .expect("review context"),
            )
            .await
            .expect("review remains completed")
            .0
            .state,
        StoredAssignmentState::Completed
    );
    service
        .worker_prompt(
            Parameters(PromptRequest {
                path: worker_assignment.path.clone(),
                generation: worker_assignment.generation,
                context_digest: worker_assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("candidate freeze remains active after failed promotion");

    submit_outcome(&service, &review_assignment, SubmissionOutcome::Accepted)
        .await
        .expect("promotion retry");
    assert!(action_is_invalidated(&service.store, &worker_action_id).await);
    assert!(!finding_is_current(&service.store, &finding_id).await);
    let assignments_before_corrupt_rebuild = service
        .store
        .assignment_projection_bytes()
        .await
        .expect("assignments before corrupt promotion replay");
    let basis_before_corrupt_rebuild =
        planning_basis(&service.store, &workspace_id, &project).await;
    tamper_role_event_payload(
        &service.store,
        "planning_snapshot_accepted_with_review",
        |payload| {
            payload["decision"]["invalidated_action_ids"] = serde_json::Value::Array(Vec::new());
        },
    )
    .await;
    let replay_error = service
        .store
        .rebuild_projections()
        .await
        .expect_err("tampered promotion closure must fail replay");
    assert!(
        replay_error
            .to_string()
            .contains("planning promotion does not match its derived reconciliation"),
        "unexpected corrupt-promotion replay error: {replay_error}"
    );
    assert_eq!(
        service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments after corrupt promotion replay"),
        assignments_before_corrupt_rebuild
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before_corrupt_rebuild
    );
    assert!(action_is_invalidated(&service.store, &worker_action_id).await);
    assert!(!finding_is_current(&service.store, &finding_id).await);
    repository.remove_worktree(&review_worktree);
}

#[tokio::test]
async fn accepted_candidate_invalidates_ancestor_and_dependency_closures() {
    let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
    let (ancestor_repository, ancestor_service, ancestor_workspace, ancestor_project) =
        submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
    let ancestor_caller = caller_workspace(&ancestor_repository.canonical_path()).await;
    accept_planning_actions(
        &ancestor_service,
        &ancestor_workspace,
        &ancestor_project,
        &ancestor_caller,
    )
    .await;
    let issue_runtime = ancestor_service
        .store
        .workspace_for_identity(
            ancestor_caller.provenance_key(),
            ancestor_caller.repository_directory(),
        )
        .await
        .expect("issue workspace lookup")
        .expect("issue workspace");
    ancestor_service
        .store
        .create_issues(
            &issue_runtime,
            &crate::coordination::issue_mutation::IssueReferenceAuthority::from_observation(
                ancestor_caller.observation(),
            ),
            NormalizedIssueCreate::try_from(IssueCreateRequest {
                expected_issue_cursor: 0,
                rows: vec![IssueCreateRowInput {
                    path: "P02/I01/S01/C01/T01".into(),
                    title: "Independent planning issue".into(),
                    body: "Planning invalidation must not rewrite issue state".into(),
                    priority: IssuePriorityInput::Normal,
                    labels: Vec::new(),
                    attributes: BTreeMap::new(),
                    references: Vec::new(),
                }],
            })
            .expect("planning-independent issue command"),
        )
        .await
        .expect("planning-independent issue create");
    let issue_before = ancestor_service
        .store
        .issue_projection_bytes()
        .await
        .expect("issues before planning invalidation");
    let ancestor_first = active_action_identifier(
        &ancestor_service.store,
        &ancestor_workspace,
        "P02/I01/S01/C01/T01",
        "implement",
    )
    .await;
    let ancestor_second = active_action_identifier(
        &ancestor_service.store,
        &ancestor_workspace,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    revise_document_and_publish_snapshot(
        &ancestor_service,
        &ancestor_caller,
        &ancestor_workspace,
        &ancestor_project,
        "P02/I01/S01/C01",
        "Revised cycle objective.",
    )
    .await;
    accept_current_planning_review(
        &ancestor_service,
        &ancestor_workspace,
        &ancestor_project,
        &ancestor_caller,
    )
    .await;
    assert!(action_is_invalidated(&ancestor_service.store, &ancestor_first).await);
    assert!(action_is_invalidated(&ancestor_service.store, &ancestor_second).await);
    assert_eq!(
        ancestor_service
            .store
            .issue_projection_bytes()
            .await
            .expect("issues after planning invalidation"),
        issue_before
    );
    assert_eq!(
        active_action(
            &ancestor_service.store,
            &ancestor_workspace,
            "P02/I01/S01/C01/T01",
            "implement",
        )
        .await
        .0,
        2
    );
    assert_eq!(
        active_action(
            &ancestor_service.store,
            &ancestor_workspace,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await
        .0,
        2
    );

    let (dependency_repository, dependency_service, dependency_workspace, dependency_project) =
        submit_project_fixture_with_entries(&policy, dependency_prompt_entries()).await;
    let dependency_caller = caller_workspace(&dependency_repository.canonical_path()).await;
    accept_planning_actions(
        &dependency_service,
        &dependency_workspace,
        &dependency_project,
        &dependency_caller,
    )
    .await;
    let dependency_source = active_action_identifier(
        &dependency_service.store,
        &dependency_workspace,
        "P02/I01/S01/C01/T01",
        "implement",
    )
    .await;
    let dependency_target = active_action_identifier(
        &dependency_service.store,
        &dependency_workspace,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    revise_document_and_publish_snapshot(
        &dependency_service,
        &dependency_caller,
        &dependency_workspace,
        &dependency_project,
        "P02/I01/S01/C01/T01",
        "Revised dependency objective.",
    )
    .await;
    accept_current_planning_review(
        &dependency_service,
        &dependency_workspace,
        &dependency_project,
        &dependency_caller,
    )
    .await;
    assert!(action_is_invalidated(&dependency_service.store, &dependency_source).await);
    assert!(action_is_invalidated(&dependency_service.store, &dependency_target).await);
}

#[tokio::test]
async fn planning_session_accepts_the_snapshot_published_by_its_own_guard() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let creation = planning_context_for(&service, &repository, &workspace_id, &project).await;
    let authorization = creation.authorization.clone();
    let expected_cursor = creation.expected_workspace_cursor;
    let created = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Shared Codex Runtime",
        expected_cursor,
        Some(authorization.clone()),
    )
    .await
    .expect("initiative creation");
    assert_eq!(created.path, "P02/I02");
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: "P02/I02".into(),
                planning_session: Some(authorization.clone()),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 1,
                    heading: "Objective".into(),
                    body: "One Codex-started runtime owns the database.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("initiative planning edit");
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new("P02/I02".into(), 1),
        )
        .await
        .expect("initiative revision");

    let prior = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("prior snapshot");
    let mut revisions = prior
        .revisions()
        .iter()
        .map(|(_, revision)| revision.clone())
        .collect::<Vec<_>>();
    revisions.push(RevisionPath::parse("P02/I02/V01").expect("initiative revision path"));
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: authorization.session_id,
                    generation: authorization.generation,
                    context_digest: authorization.context_digest,
                    repository_basis_digest: service
                        .store
                        .planning_session_view(&workspace_id, &project)
                        .await
                        .expect("planning session readback")
                        .expect("current planning session")
                        .repository_basis_digest,
                    revisions: revisions.iter().map(ToString::to_string).collect(),
                },
            },
            &caller,
        )
        .await
        .expect("new planning snapshot");

    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("planning review status")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::PlanningReview
    );
}

#[tokio::test]
async fn prompt_includes_only_direct_dependency_sections_and_frozen_revision() {
    let policy = required_git_policy(&["future-review"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, dependency_prompt_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("planning snapshot");
    let document = serde_json::to_value(
        CoordinationCommandBoundary::new(service.store.clone())
            .read_document(
                caller.workspace_key(),
                crate::coordination::role::DocumentReadRequest {
                    path: "P02/I01/S01/C01/T02".into(),
                    offset: None,
                    limit: None,
                    body_limit_bytes: None,
                },
            )
            .await
            .expect("planning readback"),
    )
    .expect("structured planning readback");
    assert_eq!(
        document["planning"]["selected_snapshot"]["snapshot_digest"],
        snapshot.digest().as_str()
    );
    assert_eq!(
        document["planning"]["dependencies"],
        json!([{
            "precedent": "P02/I01/S01/C01/T01",
            "dependent": "P02/I01/S01/C01/T02",
        }])
    );
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = 'implement'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text("P02/I01/S01/C01/T02".into()),
            ],
        )
        .await
        .expect("target action query");
    let action_id = rows
        .next()
        .await
        .expect("target action row")
        .expect("target action")
        .get::<String>(0)
        .expect("target action identity");
    let target = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("target");
    let direct = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("direct dependency");
    let action = ActionRecord {
        action_id,
        workspace_id: workspace_id.clone(),
        project_path: project.clone(),
        target_path: target.clone(),
        generation: 1,
        role: CoordinationRole::Worker,
        action: StoredActionKind::Implement,
        stage: LifecycleStage::Implementation,
        state: StoredAssignmentState::Pending,
        precedence: 4,
        assignment_id: None,
        planning_snapshot_id: Some(snapshot.snapshot_id().clone()),
        planning_snapshot_digest: Some(snapshot.digest().clone()),
        dependencies: vec![direct],
    };
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("target checkout");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    let (_, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &target, assignment.generation, &context)
        .await
        .expect("frozen target");
    let prompt: PromptEnvelope = serde_json::from_str(&frozen.prompt_json).expect("frozen prompt");
    assert_direct_dependency_prompt(&prompt);

    let repeated: PromptEnvelope =
        serde_json::from_str(&frozen.prompt_json).expect("repeated frozen prompt");
    assert_eq!(repeated, prompt);

    assert_unaccepted_snapshots_preserve_frozen_prompt(
        &service,
        &workspace_id,
        &project,
        &assignment,
        &prompt,
        snapshot.snapshot_id().as_str(),
    )
    .await;
    drop(repository);
}

#[tokio::test]
async fn fresh_checkout_accepts_publicly_edited_dependency_basis() {
    let policy = required_git_policy(&["future-review"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let target = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("target");
    let prerequisite = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("prerequisite");
    service
        .store
        .edit_action_dependencies(
            &workspace_id,
            &target,
            1,
            vec![prerequisite.clone()],
            Vec::new(),
        )
        .await
        .expect("public dependency edit");
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("accepted snapshot");
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = 'implement'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(target.to_string()),
            ],
        )
        .await
        .expect("target action query");
    let action_id = rows
        .next()
        .await
        .expect("target action row")
        .expect("target action")
        .get::<String>(0)
        .expect("target action identity");
    let action = ActionRecord {
        action_id,
        workspace_id: workspace_id.clone(),
        project_path: project.clone(),
        target_path: target.clone(),
        generation: 1,
        role: CoordinationRole::Worker,
        action: StoredActionKind::Implement,
        stage: LifecycleStage::Implementation,
        state: StoredAssignmentState::Pending,
        precedence: 4,
        assignment_id: None,
        planning_snapshot_id: Some(snapshot.snapshot_id().clone()),
        planning_snapshot_digest: Some(snapshot.digest().clone()),
        dependencies: vec![prerequisite.clone()],
    };
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("fresh edited-dependency checkout");

    service
        .role_prompt(
            PromptRequest {
                path: target.to_string(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            },
            CoordinationRole::Worker,
            Some(&caller),
        )
        .await
        .expect("fresh checkout prompt keeps its edited dependency authority");
    let context = ContextDigest::parse(assignment.context_digest).expect("assignment context");
    let (current, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &target, 1, &context)
        .await
        .expect("current edited-dependency assignment");
    assert_eq!(current.dependencies, [prerequisite]);
    service
        .store
        .validate_frozen_planning_basis(&current, &frozen)
        .await
        .expect("runtime dependency edit remains a valid frozen basis");
    drop(repository);
}

#[tokio::test]
async fn planning_review_prompt_includes_the_complete_snapshot_subtree() {
    let policy = required_git_policy(&["future-review"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, planning_review_prompt_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;

    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("planning review action");
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let review_assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("planning review checkout");
    let context = ContextDigest::parse(review_assignment.context_digest.clone())
        .expect("planning review context");
    let (_, frozen) = service
        .store
        .current_action_for_request(
            &workspace_id,
            &project,
            review_assignment.generation,
            &context,
        )
        .await
        .expect("frozen planning review");
    let prompt: PromptEnvelope =
        serde_json::from_str(&frozen.prompt_json).expect("planning review prompt");
    assert_eq!(
        prompt
            .relevant_sections
            .iter()
            .map(|section| {
                section
                    .revision_path
                    .rsplit_once("/V")
                    .expect("revision path")
                    .0
            })
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "P02",
            "P02/I01",
            "P02/I01/S01",
            "P02/I01/S01/C01",
            "P02/I01/S01/C01/T01",
        ])
    );
    assert!(prompt.relevant_sections.iter().any(|section| {
        section.kind == SectionKindInput::Narrative && section.body == "PLANNING_NARRATIVE"
    }));

    submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
        .await
        .expect("planning review return");
    assert!(
        !active_action_exists(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T01",
            "implement",
        )
        .await
    );

    revise_document_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "Changed descendant task objective.",
    )
    .await;
    let replacement_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("replacement planning review");
    assert_eq!(replacement_review.stage, LifecycleStage::PlanningReview);
    assert_eq!(
        replacement_review.generation,
        review_assignment.generation + 1
    );
    let replacement_assignment = service
        .checkout_action(replacement_review, &caller)
        .await
        .expect("replacement review checkout");
    let response = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: replacement_assignment.path.clone(),
                generation: replacement_assignment.generation,
                context_digest: replacement_assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("replacement planning review prompt");
    assert!(response.structured_content.is_none());
    let replacement_prompt =
        frozen_prompt_for_assignment(&service, &workspace_id, &replacement_assignment).await;
    assert!(
        replacement_prompt
            .relevant_sections
            .iter()
            .any(|section| { section.body == "Changed descendant task objective." })
    );
}

#[tokio::test]
async fn unaccepted_ancestor_revision_does_not_invalidate_frozen_prompt() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("planning snapshot");

    publish_changed_selection_snapshot(
        &service.store,
        &workspace_id,
        &project,
        snapshot.snapshot_id().as_str(),
        SnapshotReplacement {
            entity_path: "P02/I01/S01/C01",
            prior_revision_path: "P02/I01/S01/C01/V01",
            replacement_revision_path: "P02/I01/S01/C01/V02",
            replacement_objective: "Changed cycle ancestor objective.",
        },
    )
    .await;

    service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("unaccepted ancestor revision must preserve the frozen prompt");
}

#[tokio::test]
async fn task_reviewer_prompt_and_git_read_use_typed_direct_and_recursive_evidence() {
    let policy = required_git_policy(
        &["required-ancestry"],
        &["worker", "reviewer"],
        &["task_focused"],
    );
    let (repository, service, workspace_id, project, worker_assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &worker_assignment, None).await["state"],
        "passed"
    );
    submit_outcome(&service, &worker_assignment, SubmissionOutcome::Completed)
        .await
        .expect("worker completion");

    let reviewer = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("task review action");
    let reviewer_assignment = service
        .checkout_action(
            reviewer,
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("task review checkout");
    let response = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: reviewer_assignment.path.clone(),
                generation: reviewer_assignment.generation,
                context_digest: reviewer_assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("reviewer prompt");
    assert!(response.structured_content.is_none());
    let prompt = frozen_prompt_for_assignment(&service, &workspace_id, &reviewer_assignment).await;
    let prompt = serde_json::to_value(prompt).expect("reviewer prompt JSON");
    assert_eq!(
        prompt["git_evidence"]["spans"][0]["path"],
        reviewer_assignment.path
    );
    assert_eq!(
        prompt["git_evidence"]["commits"]
            .as_array()
            .expect("review commits")
            .len(),
        1
    );
    assert_eq!(
        prompt["git_evidence"]["commits"][0]["changes"],
        json!([{"kind": "A", "path": "src/lib.rs"}])
    );
    assert_eq!(
        prompt["git_evidence"]["commits"][0]["subject"],
        "implement assignment"
    );
    assert_eq!(
        prompt["git_evidence"]["spans"][0]["repository_basis"]["worktree_root"],
        repository
            .canonical_path()
            .to_str()
            .expect("UTF-8 repository")
    );

    for scope in ["P02/I01/S01/C01", "P02/I01/S01", "P02/I01", "P02"] {
        let direct = service
            .git_evidence(
                Parameters(GitEvidenceRequest {
                    path: scope.into(),
                    aggregation: GitEvidenceAggregation::Direct,
                    limit: None,
                    continuation: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("selected direct evidence");
        assert!(direct.structured_content.is_none());
        assert_eq!(
            direct
                .content
                .first()
                .and_then(|content| content.as_text())
                .expect("direct evidence text")
                .text,
            "",
            "{scope}"
        );

        let recursive = service
            .git_evidence(
                Parameters(GitEvidenceRequest {
                    path: scope.into(),
                    aggregation: GitEvidenceAggregation::Recursive,
                    limit: None,
                    continuation: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("selected recursive evidence");
        assert!(recursive.structured_content.is_none());
        let evidence = &recursive
            .content
            .first()
            .and_then(|content| content.as_text())
            .expect("recursive evidence text")
            .text;
        assert!(
            evidence.contains("\"implement assignment\""),
            "{scope}: {evidence}"
        );
        assert!(evidence.contains("A \"src/lib.rs\""), "{scope}: {evidence}");
        assert!(!evidence.contains("Direct"), "{scope}: {evidence}");
        assert!(!evidence.contains("Recursive"), "{scope}: {evidence}");
    }
}

#[tokio::test]
async fn scoped_status_exposes_recovery_state_without_full_hierarchy_reads() {
    let fixture = accepted_recovery_fixture().await;
    let read_status = || async {
        let path = HierarchyPath::parse(&fixture.assignment.path).expect("status path");
        let status = fixture
            .service
            .store
            .lifecycle_status(&fixture.workspace_id, &path)
            .await
            .expect("scoped status");
        serde_json::to_value(status).expect("private status read model")
    };

    let before = read_status().await;
    let compact = fixture
        .service
        .coordinator_status(
            Parameters(status_scope_request(fixture.assignment.path.clone())),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("compact status")
        .content
        .first()
        .and_then(|content| content.as_text())
        .expect("compact status text")
        .text
        .clone();
    let complete_size = serde_json::to_vec(&before).expect("status JSON").len();
    assert!(
        compact.len().saturating_mul(2) < complete_size,
        "compact status is {} bytes and complete JSON is {complete_size} bytes",
        compact.len()
    );
    assert!(before["scope"]["planning"]["accepted"].is_object());
    assert_eq!(
        before["scope"]["findings"][0]["finding_id"],
        fixture.finding_id
    );
    assert_eq!(before["scope"]["findings"][0]["disposition"], "open");
    assert_eq!(
        before["scope"]["git_evidence"]["direct"]["commits"]
            .as_array()
            .expect("direct commits")
            .len(),
        1
    );
    let actions = before["scope"]["actions"]
        .as_array()
        .expect("status actions");
    assert!(actions.iter().all(|action| {
        action["reservation"]["active"] == false
            && action["persisted_gate"]["bundle_digest"].is_string()
    }));

    resolve_fixture_finding(&fixture, &fixture.finding_id)
        .await
        .expect("resolve finding");
    let after = read_status().await;
    assert_eq!(after["scope"]["findings"][0]["disposition"], "resolved");
    assert_eq!(
        after["scope"]["findings"][0]["finding_id"],
        fixture.finding_id
    );
}

#[tokio::test]
async fn status_and_planning_reject_action_overflow_before_building_views() {
    let fixture = accepted_recovery_fixture().await;
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    seed_action_overflow(&connection, &fixture.workspace_id, &fixture.assignment.path).await;

    assert_observability_bound(&fixture, "scope exceeds the 256-action observability bound").await;
}

#[tokio::test]
async fn status_and_planning_reject_dependency_overflow_before_building_views() {
    let fixture = accepted_recovery_fixture().await;
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation,
                 role, action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES (
                 'observability-dependency-action', ?, 'P02', ?, 10000,
                 'reviewer', 'review', 'task_review', 'pending', 4, NULL,
                 NULL, NULL, NULL, 1
             )",
            vec![
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(fixture.assignment.path.clone()),
            ],
        )
        .await
        .expect("seed dependency action");
    seed_dependency_overflow(&connection).await;

    assert_observability_bound(
        &fixture,
        "scope exceeds the 1024-dependency observability bound",
    )
    .await;
}

#[tokio::test]
async fn workspace_and_scoped_status_reject_project_overflow_before_building_views() {
    let fixture = accepted_recovery_fixture().await;
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    seed_project_overflow(&connection, &fixture.workspace_id).await;
    let error = fixture
        .service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect_err("project overflow must fail before workspace status construction");
    let failure = tool_failure_json(error);
    assert_eq!(failure["code"], "response_too_large");
    assert_eq!(failure["retryable"], false);
    assert_eq!(
        failure["message"],
        "workspace exceeds the 99-project observability bound"
    );
    fixture
        .service
        .coordinator_status(
            Parameters(status_scope_request(fixture.assignment.path.clone())),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("scope concern does not enumerate workspace projects");
}

#[tokio::test]
async fn scoped_status_maps_generation_and_publication_recovery_states() {
    let fixture = accepted_recovery_fixture().await;
    let generated_operation = insert_status_operation(
        &fixture,
        "generated_plans",
        "git_committed",
        Some(r#"{"candidate_digest":"internal"}"#),
    )
    .await;
    let publication_operation = insert_status_operation(
        &fixture,
        "publication",
        "prepared",
        Some(r#"{"target":"fsck"}"#),
    )
    .await;

    let status = status_json(&fixture).await;
    assert_eq!(status["items"].as_array().expect("recovery items").len(), 2);
    assert_eq!(status["items"][0]["operation"], "generation");
    assert_eq!(status["items"][1]["operation"], "publication");
    assert!(status["items"][0]["detail"].as_str().is_some_and(|detail| {
        detail.contains("git_committed") && detail.contains("\"target\":null")
    }));
    assert!(status["items"][1]["detail"].as_str().is_some_and(|detail| {
        detail.contains("prepared") && detail.contains("\"target\":\"fsck\"")
    }));

    insert_status_attestation(&fixture, &publication_operation, "available").await;
    let status = status_json(&fixture).await;
    assert!(
        status["items"][1]["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("available"))
    );

    update_status_operation(&fixture, &generated_operation, "recorded", None).await;
    update_status_operation(
        &fixture,
        &publication_operation,
        "recorded",
        Some("consumed"),
    )
    .await;
    let status = status_json(&fixture).await;
    assert_eq!(status["items"], json!([]));
}

#[tokio::test]
async fn finding_recovery_is_path_scoped_for_planning_and_implementation() {
    let fixture = accepted_recovery_fixture().await;
    let planning_in_scope = format!("finding-{}", uuid::Uuid::now_v7());
    let planning_out_of_scope = format!("finding-{}", uuid::Uuid::now_v7());
    let implementation_out_of_scope = format!("finding-{}", uuid::Uuid::now_v7());
    insert_planning_finding(
        &fixture.service.store,
        &fixture.workspace_id,
        &fixture.assignment.path,
        &planning_in_scope,
    )
    .await;
    insert_planning_finding(
        &fixture.service.store,
        &fixture.workspace_id,
        "P02",
        &planning_out_of_scope,
    )
    .await;
    insert_out_of_scope_implementation_finding(
        &fixture.service.store,
        &fixture.workspace_id,
        &fixture.assignment.path,
        &implementation_out_of_scope,
    )
    .await;

    for finding_id in [&planning_out_of_scope, &implementation_out_of_scope] {
        let error = resolve_fixture_finding(&fixture, finding_id)
            .await
            .err()
            .expect("out-of-scope finding must be rejected");
        assert_eq!(
            error.into_failure().message,
            format!("finding '{finding_id}' does not exist or is closed")
        );
        assert_eq!(
            finding_disposition(&fixture.service.store, finding_id).await,
            "open"
        );
    }

    for finding_id in [&planning_in_scope, &fixture.finding_id] {
        resolve_fixture_finding(&fixture, finding_id)
            .await
            .expect("in-scope finding must resolve");
        assert_eq!(
            finding_disposition(&fixture.service.store, finding_id).await,
            "resolved"
        );
    }
}

#[tokio::test]
async fn resolving_reserved_planning_finding_opens_planning_correction_session() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("initial planning review");
    let assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("planning review checkout");
    let finding_id = record_planning_finding(
        &service.store,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
    )
    .await;

    service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ResolveFinding {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    finding_id: finding_id.clone(),
                    reason: "request planning correction".into(),
                },
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("resolve planning finding");

    let status = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("correction status");
    let status = serde_json::to_value(status).expect("private status read model");
    assert_eq!(status["scope"]["lifecycle_stage"], "planning_draft");
    assert_eq!(status["scope"]["findings"][0]["finding_id"], finding_id);
    assert_eq!(status["scope"]["findings"][0]["disposition"], "resolved");
    assert!(
        status["scope"]["actions"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    let planning = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("planning correction session");
    let planning: serde_json::Value =
        serde_json::from_str(&planning.content[0].as_text().expect("planning text").text)
            .expect("planning JSON");
    assert_eq!(planning["session"]["state"], "drafting");
    let committed = service
        .store
        .role_projection_bytes()
        .await
        .expect("committed correction projection");
    service
        .store
        .rebuild_projections()
        .await
        .expect("replay correction projection");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("replayed correction projection"),
        committed
    );
}

async fn status_json(fixture: &AcceptedRecoveryFixture) -> serde_json::Value {
    fixture
        .service
        .coordinator_status(
            Parameters(status_recovery_request(fixture.assignment.path.clone())),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("scoped operation status")
        .structured_content
        .expect("structured operation status")
}

async fn assert_observability_bound(fixture: &AcceptedRecoveryFixture, expected: &str) {
    let path = HierarchyPath::parse(&fixture.assignment.path).expect("assignment path");
    let expected = format!("coordination lifecycle projection is corrupt: {expected}");
    let status_error = fixture
        .service
        .store
        .lifecycle_status(&fixture.workspace_id, &path)
        .await
        .expect_err("status must fail closed at its observability bound");
    assert_eq!(status_error.to_string(), expected);

    let public_error = fixture
        .service
        .coordinator_status(
            Parameters(status_scope_request(fixture.assignment.path.clone())),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect_err("public status must reject an over-bound inventory");
    let public_failure = tool_failure_json(public_error);
    assert_eq!(public_failure["code"], "response_too_large");
    assert_eq!(public_failure["retryable"], false);

    let planning_error = fixture
        .service
        .store
        .planning_readback(&fixture.workspace_id, &path)
        .await
        .expect_err("planning readback must fail closed at its observability bound");
    assert_eq!(planning_error.to_string(), expected);
}

async fn seed_action_overflow(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    path: &str,
) {
    let rows = (1..=257)
        .map(|value| {
            format!(
                "('observability-overflow-action-{value}', ?, 'P02', ?, {}, \
                 'reviewer', 'review', 'task_review', 'pending', 4, NULL, NULL, \
                 NULL, NULL, 1)",
                10_000 + value
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let values = (1..=257)
        .flat_map(|_| {
            [
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ]
        })
        .collect::<Vec<_>>();
    connection
        .sql_execute(
            &format!(
                "INSERT INTO coordination_action_projection (
                     action_id, workspace_id, project_path, target_path, generation,
                     role, action_kind, lifecycle_stage, state, precedence, assignment_id,
                     planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                     last_sequence
                 ) VALUES {rows}"
            ),
            values,
        )
        .await
        .expect("seed action overflow");
}

async fn seed_dependency_overflow(connection: &turso::Connection) {
    for start in (1..=1_025).step_by(400) {
        let end = (start + 399).min(1_025);
        let rows = (start..=end)
            .map(|value| {
                let initiative = ((value - 1) / 99) + 1;
                let sequence = ((value - 1) % 99) + 1;
                format!(
                    "('observability-dependency-action', \
                     'P02/I{initiative:02}/S{sequence:02}')"
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        connection
            .sql_execute(
                &format!(
                    "INSERT INTO coordination_action_dependencies (
                         action_id, dependency_path
                     ) VALUES {rows}"
                ),
                Vec::<Value>::new(),
            )
            .await
            .expect("seed dependency overflow");
    }
}

async fn seed_project_overflow(connection: &turso::Connection, workspace_id: &WorkspaceId) {
    let rows = (1..=99)
        .map(|value| {
            format!(
                "('observability-overflow-project-{value}', ?, 'project', NULL, 'workspace', \
                 'overflow-project-{value}', {}, 'Overflow Project', 0, 1)",
                1_000 + value
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    connection
        .sql_execute(
            &format!(
                "INSERT INTO coordination_entity_projection (
                     entity_id, workspace_id, kind, parent_entity_id, owner_key,
                     canonical_path, numeric_code, title, archived, last_sequence
                 ) VALUES {rows}"
            ),
            (1..=99)
                .map(|_| Value::Text(workspace_id.to_string()))
                .collect::<Vec<_>>(),
        )
        .await
        .expect("seed project overflow");
}

async fn insert_status_operation(
    fixture: &AcceptedRecoveryFixture,
    kind: &str,
    state: &str,
    target_json: Option<&str>,
) -> String {
    let operation_id = format!("operation-{}", uuid::Uuid::now_v7());
    let project = HierarchyPath::parse(&fixture.assignment.path)
        .expect("assignment path")
        .parent()
        .and_then(|path| path.parent())
        .and_then(|path| path.parent())
        .and_then(|path| path.parent())
        .expect("project path");
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_git_operations (
                operation_id, workspace_id, assignment_id, project_path, operation_kind,
                state, prepared_digest, expected_head, resulting_commit, worktree_root,
                git_directory, head_reference, snapshot_digest, project_folder,
                target_json, failure
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'refs/heads/main', ?, NULL, ?, NULL)",
            vec![
                Value::Text(operation_id.clone()),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(fixture.assignment_id.to_string()),
                Value::Text(project.to_string()),
                Value::Text(kind.to_owned()),
                Value::Text(state.to_owned()),
                Value::Text(format!("sha256:{}", "a".repeat(64))),
                Value::Text(fixture.repository.head()),
                Value::Null,
                Value::Text(
                    fixture
                        .repository
                        .canonical_path()
                        .to_string_lossy()
                        .into_owned(),
                ),
                Value::Text(
                    fixture
                        .repository
                        .canonical_path()
                        .join(".git")
                        .to_string_lossy()
                        .into_owned(),
                ),
                Value::Text(fixture.assignment.planning_snapshot_digest.clone()),
                target_json.map_or(Value::Null, |target| Value::Text(target.to_owned())),
            ],
        )
        .await
        .expect("status operation");
    operation_id
}

async fn insert_status_attestation(
    fixture: &AcceptedRecoveryFixture,
    operation_id: &str,
    state: &str,
) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_publication_attestations (
                attestation_digest, operation_id, project_path, publication_kind,
                target_json, snapshot_digest, expected_head, prepared_operation_digest, state
             ) VALUES (?, ?, 'P02', 'fsck', '{\"target\":\"fsck\"}', ?, ?, ?, ?)",
            vec![
                Value::Text(format!("sha256:{}", "b".repeat(64))),
                Value::Text(operation_id.to_owned()),
                Value::Text(fixture.assignment.planning_snapshot_digest.clone()),
                Value::Text(fixture.repository.head()),
                Value::Text(format!("sha256:{}", "a".repeat(64))),
                Value::Text(state.to_owned()),
            ],
        )
        .await
        .expect("status attestation");
}

async fn update_status_operation(
    fixture: &AcceptedRecoveryFixture,
    operation_id: &str,
    state: &str,
    attestation_state: Option<&str>,
) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_git_operations SET state = ? WHERE operation_id = ?",
            vec![
                Value::Text(state.to_owned()),
                Value::Text(operation_id.to_owned()),
            ],
        )
        .await
        .expect("update status operation");
    if let Some(attestation_state) = attestation_state {
        connection
            .sql_execute(
                "UPDATE coordination_publication_attestations
                 SET state = ? WHERE operation_id = ?",
                vec![
                    Value::Text(attestation_state.to_owned()),
                    Value::Text(operation_id.to_owned()),
                ],
            )
            .await
            .expect("update status attestation");
    }
}

pub(super) async fn insert_implementation_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    frozen: &FrozenAssignmentContext,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high',
                       'review finding', 'review detail', 'open', 1, NULL)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(frozen.assignment_id.to_string()),
            ],
        )
        .await
        .expect("implementation finding");
}

async fn insert_planning_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    entity_path: &str,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_id, section.section_id, selection.snapshot_id
             FROM coordination_document_revisions revision
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             JOIN coordination_snapshot_revisions selection
               ON selection.revision_id = revision.revision_id
             WHERE revision.workspace_id = ? AND revision.entity_path = ?
             ORDER BY revision.revision_number DESC, section.ordinal
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(entity_path.to_owned()),
            ],
        )
        .await
        .expect("planning finding revision query");
    let row = rows
        .next()
        .await
        .expect("planning finding revision row")
        .expect("planning finding revision exists");
    connection
        .sql_execute(
            "INSERT INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'planning', ?, ?, ?, NULL, 'high',
                       'planning finding', 'planning detail', 'open', 1, NULL)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(row.get::<String>(2).expect("planning snapshot")),
                Value::Text(row.get::<String>(0).expect("planning revision")),
                Value::Text(row.get::<String>(1).expect("planning section")),
            ],
        )
        .await
        .expect("planning finding");
}

async fn insert_out_of_scope_implementation_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    guarded_path: &str,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT assignment_id FROM coordination_assignments
             WHERE workspace_id = ? AND target_path <> ?
               AND target_path NOT LIKE ? || '/%'
             ORDER BY target_path, generation, assignment_id LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(guarded_path.to_owned()),
                Value::Text(guarded_path.to_owned()),
            ],
        )
        .await
        .expect("out-of-scope assignment query");
    let assignment_id = rows
        .next()
        .await
        .expect("out-of-scope assignment row")
        .expect("out-of-scope assignment exists")
        .get::<String>(0)
        .expect("out-of-scope assignment ID");
    insert_implementation_finding_by_assignment(store, workspace_id, &assignment_id, finding_id)
        .await;
}

async fn insert_implementation_finding_by_assignment(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    assignment_id: &str,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high',
                       'review finding', 'review detail', 'open', 1, NULL)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(assignment_id.to_owned()),
            ],
        )
        .await
        .expect("implementation finding by assignment");
}

async fn resolve_fixture_finding(
    fixture: &AcceptedRecoveryFixture,
    finding_id: &str,
) -> Result<Json<OperationResult>, ToolError> {
    fixture
        .service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ResolveFinding {
                    path: fixture.assignment.path.clone(),
                    generation: fixture.assignment.generation,
                    context_digest: fixture.assignment.context_digest.clone(),
                    finding_id: finding_id.to_owned(),
                    reason: "resolve scoped finding".into(),
                },
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
}

async fn publish_duplicate_snapshot(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
) {
    let snapshot = store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("current snapshot");
    let revisions = snapshot
        .revisions()
        .iter()
        .map(|(_, revision)| revision.clone())
        .collect::<Vec<_>>();
    let cursor = store
        .core_workspace_cursor(workspace_id)
        .await
        .expect("core cursor");
    store
        .execute(&NormalizedCommand::PublishSnapshot(
            NormalizedPublishSnapshot::new(
                CommandId::generate(),
                workspace_id.clone(),
                cursor,
                project.clone(),
                revisions,
            )
            .expect("new snapshot command"),
        ))
        .await
        .expect("new snapshot");
}

async fn revise_document_and_publish_snapshot(
    service: &CoordinationService,
    caller: &CallerWorkspace,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    path: &str,
    objective: &str,
) -> String {
    let session = service
        .store
        .open_planning_session(
            workspace_id,
            project,
            caller.repository_directory(),
            caller.observation().worktree_root(),
        )
        .await
        .expect("planning session");
    let revisions =
        prepare_revised_document_snapshot(service, caller, workspace_id, project, path, objective)
            .await;
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: session.session_id,
                    generation: session.generation,
                    context_digest: session.context_digest,
                    repository_basis_digest: session.repository_basis_digest,
                    revisions,
                },
            },
            caller,
        )
        .await
        .expect("publish reconciled snapshot");
    service
        .store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("replacement planning snapshot")
        .snapshot_id()
        .to_string()
}

async fn create_task_and_publish_snapshot(
    service: &CoordinationService,
    caller: &CallerWorkspace,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    path: &str,
    title: &str,
    creation: CoordinatorCreationContext,
) -> String {
    let planning_guard = creation.authorization.clone();
    create_task_revision(service, caller, path, title, creation).await;
    let prior = service
        .store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("prior planning snapshot");
    let mut revisions = prior
        .revisions()
        .iter()
        .map(|(_, revision)| revision.clone())
        .collect::<Vec<_>>();
    revisions.push(RevisionPath::parse(&format!("{path}/V01")).expect("new task revision"));
    revisions.sort();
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
                        .planning_session_view(workspace_id, project)
                        .await
                        .expect("planning session readback")
                        .expect("current planning session")
                        .repository_basis_digest,
                    revisions: revisions.iter().map(ToString::to_string).collect(),
                },
            },
            caller,
        )
        .await
        .expect("publish snapshot with new task");
    service
        .store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("snapshot with new task")
        .snapshot_id()
        .to_string()
}

async fn create_task_revision(
    service: &CoordinationService,
    caller: &CallerWorkspace,
    path: &str,
    title: &str,
    creation: CoordinatorCreationContext,
) {
    let path = HierarchyPath::parse(path).expect("canonical task path");
    let planning_guard = creation.authorization.clone();
    let created = service
        .coordinator_create(
            Parameters(CoordinatorCreateRequest::Allocate {
                parent: path.parent().map(|parent| parent.to_string()),
                title: title.to_owned(),
                expected_workspace_cursor: creation.expected_workspace_cursor,
                authorization: Some(creation.authorization),
            }),
            CallerMetadata::for_worktree(Path::new(caller.observation().worktree_root().as_str())),
        )
        .await
        .expect("canonical task creation")
        .0;
    let CoordinatorCreateResult::Allocated(created) = created else {
        unreachable!("task allocation returned materialization receipt")
    };
    assert_eq!(created.path, path.to_string());
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: path.to_string(),
                planning_session: Some(planning_guard),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 1,
                    heading: "Objective".into(),
                    body: "Implement the newly planned task.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            CallerMetadata::for_worktree(Path::new(caller.observation().worktree_root().as_str())),
        )
        .await
        .expect("plan task");
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new(path.to_string(), 1),
        )
        .await
        .expect("publish task revision");
}

async fn active_action_identifier(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
    action_kind: &str,
) -> String {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
               AND invalidated_sequence IS NULL
             ORDER BY generation DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
                Value::Text(action_kind.to_owned()),
            ],
        )
        .await
        .expect("active action identifier query");
    rows.next()
        .await
        .expect("active action identifier row")
        .expect("active action identifier exists")
        .get::<String>(0)
        .expect("active action identifier")
}

async fn active_action(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
    action_kind: &str,
) -> (u64, String, Option<String>) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT generation, state, planning_snapshot_id
             FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
               AND invalidated_sequence IS NULL
             ORDER BY generation DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
                Value::Text(action_kind.to_owned()),
            ],
        )
        .await
        .expect("active action query");
    let row = rows
        .next()
        .await
        .expect("active action row")
        .expect("active action exists");
    (
        u64::try_from(row.get::<i64>(0).expect("generation")).expect("nonnegative generation"),
        row.get::<String>(1).expect("state"),
        row.get::<Option<String>>(2).expect("snapshot"),
    )
}

async fn accept_current_planning_review(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) {
    let review = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("planning review");
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let assignment = service
        .checkout_action(review, caller)
        .await
        .expect("planning review checkout");
    assert_eq!(
        verify_outcome(service, &assignment, None).await["state"],
        "not_applicable"
    );
    submit_outcome(service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("planning review completion");
    submit_outcome(service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("planning review acceptance");
}

async fn protected_evidence_bytes(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
) -> Vec<u8> {
    let connection = store.database.connect().expect("connection");
    let mut evidence = Vec::new();
    for (tag, query) in [
        (
            "findings",
            "SELECT json_array(
                finding_id, snapshot_id, revision_id, section_id, assignment_id,
                severity, summary, detail, disposition, recorded_sequence,
                invalidated_sequence
             ) FROM coordination_findings
             WHERE workspace_id = ? ORDER BY finding_id",
        ),
        (
            "git_spans",
            "SELECT json_array(
                git_span_id, git_basis_id, assignment_id, target_path, head_commit
             ) FROM coordination_git_spans
             WHERE workspace_id = ? ORDER BY git_span_id",
        ),
        (
            "git_commits",
            "SELECT json_array(
                span.git_span_id, span_commit.ordinal, span_commit.commit_id,
                span_commit.tree_id, span_commit.parents_json,
                span_commit.changed_paths_json
             ) FROM coordination_git_spans span
             JOIN coordination_git_span_commits span_commit
               ON span_commit.git_span_id = span.git_span_id
             WHERE span.workspace_id = ?
             ORDER BY span.git_span_id, span_commit.ordinal",
        ),
    ] {
        let mut rows = connection
            .sql_query(query, vec![Value::Text(workspace_id.to_string())])
            .await
            .expect("protected evidence query");
        while let Some(row) = rows.next().await.expect("protected evidence row") {
            evidence.push((tag, row.get::<String>(0).expect("protected evidence")));
        }
    }
    serde_json::to_vec(&evidence).expect("protected evidence serialization")
}

async fn action_dependencies(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
) -> Vec<String> {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT dependency_path
             FROM coordination_action_dependencies
             WHERE action_id = (
                SELECT action_id FROM coordination_action_projection
                WHERE workspace_id = ? AND target_path = ?
                  AND invalidated_sequence IS NULL
                ORDER BY generation DESC LIMIT 1
             )
             ORDER BY dependency_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("action dependency query");
    let mut dependencies = Vec::new();
    while let Some(row) = rows.next().await.expect("action dependency row") {
        dependencies.push(row.get::<String>(0).expect("dependency path"));
    }
    dependencies
}

async fn record_planning_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    target: &str,
) -> String {
    let snapshot = store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("planning snapshot for finding");
    let revision = snapshot
        .revisions()
        .iter()
        .find_map(|(path, revision)| (path.to_string() == target).then_some(revision.clone()))
        .expect("target revision for finding");
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id
             FROM coordination_document_revisions revision
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             WHERE revision.workspace_id = ? AND revision.revision_path = ?
               AND section.archived = 0
             ORDER BY section.ordinal, section.section_id LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(revision.to_string()),
            ],
        )
        .await
        .expect("finding section query");
    let section_id = SectionId::parse(
        rows.next()
            .await
            .expect("finding section row")
            .expect("finding section exists")
            .get::<String>(0)
            .expect("finding section"),
    )
    .expect("finding section identity");
    let cursor = store
        .core_workspace_cursor(workspace_id)
        .await
        .expect("finding cursor");
    store
        .execute(&NormalizedCommand::RecordFinding(
            NormalizedRecordFinding::new(
                CommandId::generate(),
                workspace_id.clone(),
                cursor,
                snapshot.snapshot_id().clone(),
                revision,
                section_id.clone(),
                FindingSeverity::Medium,
                Title::normalize("Candidate isolation finding").expect("finding summary"),
                Body::normalize("Must survive an unaccepted planning candidate.")
                    .expect("finding detail"),
            ),
        ))
        .await
        .expect("record planning finding");
    let connection = store.database.connect().expect("finding read connection");
    let mut rows = connection
        .sql_query(
            "SELECT finding_id FROM coordination_findings
             WHERE workspace_id = ? AND section_id = ?
             ORDER BY recorded_sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(section_id.to_string()),
            ],
        )
        .await
        .expect("recorded finding query");
    rows.next()
        .await
        .expect("recorded finding row")
        .expect("recorded finding exists")
        .get::<String>(0)
        .expect("recorded finding identity")
}

async fn finding_is_current(store: &CoordinationStore, finding_id: &str) -> bool {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT invalidated_sequence IS NULL FROM coordination_findings
             WHERE finding_id = ? LIMIT 1",
            vec![Value::Text(finding_id.to_owned())],
        )
        .await
        .expect("finding state query");
    rows.next()
        .await
        .expect("finding state row")
        .expect("finding exists")
        .get::<i64>(0)
        .expect("finding state")
        != 0
}

async fn accepted_action_ids(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
) -> Vec<String> {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND state = 'accepted'
               AND invalidated_sequence IS NULL
             ORDER BY action_kind, action_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("accepted actions query");
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await.expect("accepted action row") {
        ids.push(row.get::<String>(0).expect("accepted action id"));
    }
    ids
}

async fn action_is_invalidated(store: &CoordinationStore, action_id: &str) -> bool {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT invalidated_sequence IS NOT NULL FROM coordination_action_projection
             WHERE action_id = ? LIMIT 1",
            vec![Value::Text(action_id.to_owned())],
        )
        .await
        .expect("invalidated action query");
    rows.next()
        .await
        .expect("invalidated action row")
        .expect("invalidated action exists")
        .get::<i64>(0)
        .expect("invalidation flag")
        != 0
}

struct SnapshotReplacement<'a> {
    entity_path: &'a str,
    prior_revision_path: &'a str,
    replacement_revision_path: &'a str,
    replacement_objective: &'a str,
}

async fn assert_unaccepted_snapshots_preserve_frozen_prompt(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    assignment: &AssignmentView,
    prompt: &PromptEnvelope,
    snapshot_id: &str,
) {
    let sibling_snapshot_id = publish_changed_selection_snapshot(
        &service.store,
        workspace_id,
        project,
        snapshot_id,
        SnapshotReplacement {
            entity_path: "P02/I01/S01/C01/T03",
            prior_revision_path: "P02/I01/S01/C01/T03/V01",
            replacement_revision_path: "P02/I01/S01/C01/T03/V02",
            replacement_objective: "Changed unrelated sibling objective.",
        },
    )
    .await;
    let response = service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(Path::new(&assignment.repository.worktree_root)),
        )
        .await
        .expect("unrelated sibling revision must not invalidate the frozen prompt");
    assert!(response.structured_content.is_none());
    let still_valid = frozen_prompt_for_assignment(service, workspace_id, assignment).await;
    assert_eq!(still_valid, *prompt);

    publish_changed_selection_snapshot(
        &service.store,
        workspace_id,
        project,
        &sibling_snapshot_id,
        SnapshotReplacement {
            entity_path: "P02/I01/S01/C01/T01",
            prior_revision_path: "P02/I01/S01/C01/T01/V01",
            replacement_revision_path: "P02/I01/S01/C01/T01/V02",
            replacement_objective: "Changed direct dependency objective.",
        },
    )
    .await;
    let response = service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(Path::new(&assignment.repository.worktree_root)),
        )
        .await
        .expect("unaccepted dependency revision must preserve the frozen prompt");
    assert!(response.structured_content.is_none());
    let unchanged = frozen_prompt_for_assignment(service, workspace_id, assignment).await;
    assert_eq!(unchanged, *prompt);
}

async fn publish_changed_selection_snapshot(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    prior_snapshot_id: &str,
    replacement: SnapshotReplacement<'_>,
) -> String {
    let revision_id = crate::coordination::domain::DocumentRevisionId::generate().to_string();
    let snapshot_id = crate::coordination::domain::PlanningSnapshotId::generate().to_string();
    let revision_digest = crate::coordination::sha256::digest_hex(
        format!(
            "changed revision:{}:{}",
            replacement.entity_path, replacement.replacement_revision_path
        )
        .as_bytes(),
    );
    let snapshot_digest = crate::coordination::sha256::digest_hex(
        format!(
            "changed snapshot:{prior_snapshot_id}:{}",
            replacement.replacement_revision_path
        )
        .as_bytes(),
    );
    let connection = store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_document_revisions (
                revision_id, workspace_id, document_id, revision_number, revision_path,
                entity_path, title, content_digest, published_sequence
             )
             SELECT ?, workspace_id, document_id, 2, ?, entity_path, title, ?, 10000
             FROM coordination_document_revisions
             WHERE workspace_id = ? AND revision_path = ?",
            vec![
                Value::Text(revision_id.clone()),
                Value::Text(replacement.replacement_revision_path.to_owned()),
                Value::Text(revision_digest),
                Value::Text(workspace_id.to_string()),
                Value::Text(replacement.prior_revision_path.to_owned()),
            ],
        )
        .await
        .expect("changed selected revision");
    connection
        .sql_execute(
            "INSERT INTO coordination_revision_sections (
                revision_id, section_id, parent_section_id, ordinal, heading, body,
                section_kind, archived
             )
             SELECT ?, section_id, parent_section_id, ordinal, heading,
                    CASE WHEN section_kind = 'objective' THEN ?
                         ELSE body END,
                    section_kind, archived
             FROM coordination_revision_sections
             WHERE revision_id = (
                SELECT revision_id FROM coordination_document_revisions
                WHERE workspace_id = ? AND revision_path = ?
             )",
            vec![
                Value::Text(revision_id.clone()),
                Value::Text(replacement.replacement_objective.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(replacement.prior_revision_path.to_owned()),
            ],
        )
        .await
        .expect("changed selected sections");
    connection
        .sql_execute(
            "INSERT INTO coordination_planning_snapshots (
                snapshot_id, workspace_id, scope_path, content_digest, published_sequence
             )
             SELECT ?, ?, ?, ?, COALESCE(MAX(published_sequence), 0) + 1
             FROM coordination_planning_snapshots",
            vec![
                Value::Text(snapshot_id.clone()),
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
                Value::Text(snapshot_digest),
            ],
        )
        .await
        .expect("changed dependency snapshot");
    connection
        .sql_execute(
            "INSERT INTO coordination_snapshot_revisions (snapshot_id, revision_id, entity_path)
             SELECT ?, CASE WHEN entity_path = ? THEN ? ELSE revision_id END, entity_path
             FROM coordination_snapshot_revisions WHERE snapshot_id = ?",
            vec![
                Value::Text(snapshot_id.clone()),
                Value::Text(replacement.entity_path.to_owned()),
                Value::Text(revision_id),
                Value::Text(prior_snapshot_id.to_owned()),
            ],
        )
        .await
        .expect("changed snapshot selections");
    snapshot_id
}

fn independent_task_entries() -> Vec<(String, Vec<u8>)> {
    let mut entries = bootstrap_entries();
    entries.push((
        "tasks/P02-I01-S01-C01-T02-second.md".into(),
        b"# P02/I01/S01/C01/T02 Second\n\n## 01. Objective\n\nComplete the second task.\n".to_vec(),
    ));
    entries
}

fn three_independent_task_entries() -> Vec<(String, Vec<u8>)> {
    let mut entries = independent_task_entries();
    entries.push((
        "tasks/P02-I01-S01-C01-T03-third.md".into(),
        b"# P02/I01/S01/C01/T03 Third\n\n## 01. Objective\n\nComplete the third task.\n".to_vec(),
    ));
    entries
}

fn dependency_prompt_entries() -> Vec<(String, Vec<u8>)> {
    [
        (
            "P02-coordination-plane-directive.md",
            "# P02 Coordination Plane\n\n## 01. Objective\n\nProject objective.\n",
        ),
        (
            "initiatives/P02-I01-path-driven.md",
            "# P02/I01 Path Driven\n\n## 01. Objective\n\nInitiative objective.\n",
        ),
        (
            "sequences/P02-I01-S01-replacement.md",
            "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nSequence objective.\n\n## 02. Dependencies\n\nT03 -> T01 -> T02\n",
        ),
        (
            "cycles/P02-I01-S01-C01-replacement.md",
            "# P02/I01/S01/C01 Replacement\n\n## 01. Objective\n\nCycle objective.\n",
        ),
        (
            "tasks/P02-I01-S01-C01-T01-direct-dependency.md",
            concat!(
                "# P02/I01/S01/C01/T01 Direct Dependency\n\n",
                "## 01. Objective\n\nDirect dependency objective.\n\n",
                "## 02. Constraints\n\nDirect dependency constraint.\n\n",
                "## 03. Acceptance\n\nDirect dependency acceptance.\n\n",
                "## 04. Return Contract\n\nDirect dependency return.\n\n",
                "## 05. Dependencies\n\nT03 -> T01 TRANSITIVE_DEPENDENCY\n",
            ),
        ),
        (
            "tasks/P02-I01-S01-C01-T02-target.md",
            concat!(
                "# P02/I01/S01/C01/T02 Target\n\n",
                "## 01. Objective\n\nTarget objective.\n\n",
                "## 02. Acceptance\n\nTarget acceptance.\n",
            ),
        ),
        (
            "tasks/P02-I01-S01-C01-T03-unrelated.md",
            "# P02/I01/S01/C01/T03 Unrelated\n\n## 01. Objective\n\nUNRELATED_SIBLING\n",
        ),
    ]
    .into_iter()
    .map(|(path, body)| (path.into(), body.as_bytes().to_vec()))
    .collect()
}

fn planning_review_prompt_entries() -> Vec<(String, Vec<u8>)> {
    [
        (
            "P02-coordination-plane-directive.md",
            concat!(
                "# P02 Coordination Plane\n\n",
                "## 01. Purpose\n\nProject purpose.\n\n",
                "## 02. Design\n\nPLANNING_NARRATIVE\n\n",
                "## 03. Acceptance\n\nProject acceptance.\n",
            ),
        ),
        (
            "initiatives/P02-I01-path-driven.md",
            "# P02/I01 Path Driven\n\n## 01. Objective\n\nInitiative objective.\n",
        ),
        (
            "sequences/P02-I01-S01-replacement.md",
            "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nSequence objective.\n",
        ),
        (
            "cycles/P02-I01-S01-C01-replacement.md",
            "# P02/I01/S01/C01 Replacement\n\n## 01. Objective\n\nCycle objective.\n",
        ),
        (
            "tasks/P02-I01-S01-C01-T01-implementation.md",
            "# P02/I01/S01/C01/T01 Implementation\n\n## 01. Objective\n\nTask objective.\n",
        ),
    ]
    .into_iter()
    .map(|(path, body)| (path.into(), body.as_bytes().to_vec()))
    .collect()
}

fn assert_direct_dependency_prompt(prompt: &PromptEnvelope) {
    assert_eq!(
        prompt.dependencies,
        ["P02/I01/S01/C01/T01 @ P02/I01/S01/C01/T01/V01"]
    );
    let direct_sections = prompt
        .relevant_sections
        .iter()
        .filter(|section| section.revision_path.starts_with("P02/I01/S01/C01/T01/V"))
        .collect::<Vec<_>>();
    assert_eq!(
        direct_sections
            .iter()
            .map(|section| section.revision_path.as_str())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["P02/I01/S01/C01/T01/V01"])
    );
    assert_eq!(
        direct_sections
            .iter()
            .map(|section| section.kind)
            .collect::<Vec<_>>(),
        [
            SectionKindInput::Objective,
            SectionKindInput::Constraint,
            SectionKindInput::Acceptance,
            SectionKindInput::ReturnContract,
        ]
    );
    let serialized = serde_json::to_string(prompt).expect("serialized prompt");
    assert!(!serialized.contains("UNRELATED_SIBLING"));
    assert!(!serialized.contains("TRANSITIVE_DEPENDENCY"));
    assert!(!serialized.contains("T03"));
}
