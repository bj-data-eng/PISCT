use super::{
    read_output::CompactRead,
    role::{
        ActionInput, CheckDispositionInput, LifecycleStageInput, PromptCheck, PromptEnvelope,
        RepositoryBasisView, ReturnContract, RoleInput,
    },
};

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
