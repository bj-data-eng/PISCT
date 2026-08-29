use super::{
    bootstrap_tests::{import_entry, strict_packet},
    domain::{CanonicalRepositoryRoot, ContentDigest, CoordinationRole, PlanningSnapshotId},
    lifecycle::{ActionRecord, StoredActionKind, StoredAssignmentState},
    path::HierarchyPath,
    prompt::{PromptError, planning_context_digest},
    read_output::CompactRead,
    role::{
        ActionInput, CheckDispositionInput, LifecycleStageInput, PromptCheck, PromptEnvelope,
        RepositoryBasisView, ReturnContract, RoleInput,
    },
    transaction_boundary::StoreSql as _,
};
use turso::Value;

#[test]
fn prompt_is_concise_and_points_to_exact_guarded_calls() {
    let prompt = PromptEnvelope {
        path: "P09/I01/S01/C05/T07".into(),
        role: RoleInput::Worker,
        action: ActionInput::Implement,
        stage: LifecycleStageInput::Implementation,
        context_digest: format!("sha256:{}", "a".repeat(64)),
        objective: "Close prompt output\nwithout adding a plan.".into(),
        constraints: vec!["Keep evidence \"line-safe\".".into()],
        acceptance: vec!["Return one concise representation.".into()],
        relevant_sections: Vec::new(),
        sequence_candidates: Vec::new(),
        dependencies: Vec::new(),
        cycle_cleanup_publication: None,
        repository_basis: RepositoryBasisView {
            repository_root: "/repo/.git".into(),
            worktree_root: "/repo".into(),
            branch: "refs/heads/main".into(),
            base_commit: "b".repeat(40),
            base_tree: "c".repeat(40),
            status_digest: format!("sha256:{}", "d".repeat(64)),
            authorized_write_paths: vec!["src/coordination/prompt.rs".into()],
        },
        git_evidence: None,
        checks: vec![PromptCheck {
            id: "prompt_tests".into(),
            disposition: CheckDispositionInput::Required,
            provider: "cargo".into(),
        }],
        required_skills: vec!["pisct:worker".into()],
        profile: "worker".into(),
        return_contract: ReturnContract {
            required_fields: vec!["path".into(), "generation".into(), "context_digest".into()],
            rejects_authored_commit_sha: true,
            exact_generation: 7,
            exact_context_digest: format!("sha256:{}", "a".repeat(64)),
        },
    };

    let rendered = prompt.compact();
    assert!(rendered.starts_with(&format!(
        "P09/I01/S01/C05/T07 g7 sha256:{}\n",
        "a".repeat(64)
    )));
    assert!(rendered.contains(
        "worker_verify {\"path\":\"P09/I01/S01/C05/T07\",\"generation\":7,\"context_digest\":"
    ));
    assert!(rendered.contains("coordinator_submit {\"path\":"));
    assert!(!rendered.contains("Return exactly"));
    assert!(!rendered.contains("next call"));
    assert!(!rendered.contains("Close prompt output\nwithout"));
}

#[tokio::test]
async fn assignment_prompt_rejects_revision_section_rebound_outside_mutable_lineage() {
    let store = super::store::CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let workspace_id = store
        .import_test_packet(
            strict_packet(
                "P02",
                vec![import_entry("P02", "Prompt project")],
                vec![("P01", "archived")],
            ),
            CanonicalRepositoryRoot::normalize("/workspace/prompt-lineage")
                .expect("repository root"),
        )
        .await
        .expect("planning import");
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT snapshot_id, content_digest
             FROM coordination_planning_snapshots
             WHERE workspace_id = ? AND scope_path = 'P02' LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("snapshot query");
    let row = rows
        .next()
        .await
        .expect("snapshot row read")
        .expect("snapshot row");
    let snapshot_id = PlanningSnapshotId::parse(row.get::<String>(0).expect("snapshot ID"))
        .expect("snapshot identity");
    let snapshot_digest = ContentDigest::parse(row.get::<String>(1).expect("snapshot digest"))
        .expect("snapshot digest model");
    let project_path = HierarchyPath::parse("P02").expect("project path");
    let action = ActionRecord {
        action_id: "prompt-lineage-action".into(),
        workspace_id: workspace_id.clone(),
        project_path: project_path.clone(),
        target_path: project_path,
        generation: 1,
        role: CoordinationRole::Worker,
        action: StoredActionKind::Implement,
        stage: super::domain::LifecycleStage::Implementation,
        state: StoredAssignmentState::Pending,
        precedence: 1,
        assignment_id: None,
        planning_snapshot_id: Some(snapshot_id.clone()),
        planning_snapshot_digest: Some(snapshot_digest),
        dependencies: Vec::new(),
    };
    planning_context_digest(&store, &workspace_id, &action, snapshot_id.as_str())
        .await
        .expect("valid assignment prompt planning context");

    let changed = connection
        .sql_execute(
            "UPDATE coordination_document_sections
             SET document_id = ?
             WHERE workspace_id = ?",
            vec![
                Value::Text("018f0000-0000-7000-8000-000000009999".into()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await
        .expect("rebound mutable section source");
    assert!(changed > 0);
    drop(connection);

    let error = planning_context_digest(&store, &workspace_id, &action, snapshot_id.as_str())
        .await
        .expect_err("assignment prompt must reject rebound revision section lineage");
    assert!(matches!(error, PromptError::InvalidPlanningLineage));
}
