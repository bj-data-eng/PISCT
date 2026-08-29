use super::{
    role::{
        CheckDispositionInput, CheckResult, CheckResultClass, OmittedCheck, RepositoryBasisView,
        RequiredGateOutcome, RoleInput, VerificationBundle, VerificationCleanupState,
    },
    verification::{verification_bundle_digest, verification_state},
};

#[test]
fn verification_returns_closed_gate_and_cleanup_states() {
    let cleanup_incomplete = CheckResult {
        id: "cleanup".into(),
        disposition: CheckDispositionInput::Required,
        class: CheckResultClass::Failed,
        cleanup: VerificationCleanupState::Incomplete,
        exit_code: None,
        timed_out: false,
        output_truncated: false,
        stdout: String::new(),
        stderr: "cleanup is unproven".into(),
        stdout_digest: super::sha256::digest_hex(b""),
        stderr_digest: super::sha256::digest_hex(b"cleanup is unproven"),
        command: super::role::ProcessInvocation {
            provider: "cargo".into(),
            executable: "cargo".into(),
            arguments: Vec::new(),
            working_directory: "/repo".into(),
            accepted_blob_id: None,
        },
    };
    let omitted = OmittedCheck {
        id: "later-required".into(),
        disposition: CheckDispositionInput::Required,
    };

    let mut bundle = VerificationBundle {
        workspace_id: "workspace".into(),
        path: "P09/I01/S01/C05/T07".into(),
        generation: 7,
        context_digest: format!("sha256:{}", "a".repeat(64)),
        planning_snapshot_digest: format!("sha256:{}", "b".repeat(64)),
        policy_blob: "blob".into(),
        policy_digest: format!("sha256:{}", "c".repeat(64)),
        workflow_contract_digest: format!("sha256:{}", "0".repeat(64)),
        verification_profile: "task_focused".into(),
        repository_basis: RepositoryBasisView {
            repository_root: "/repo/.git".into(),
            worktree_root: "/repo".into(),
            branch: "refs/heads/main".into(),
            base_commit: "d".repeat(40),
            base_tree: "e".repeat(40),
            status_digest: format!("sha256:{}", "f".repeat(64)),
            authorized_write_paths: vec!["src".into()],
        },
        role: RoleInput::Worker,
        stage: super::role::LifecycleStageInput::Implementation,
        results: vec![cleanup_incomplete],
        omitted_checks: vec![omitted],
        selected_passed: false,
        required_check_count: 2,
        required_gate: RequiredGateOutcome::Incomplete,
        bundle_digest: String::new(),
    };
    bundle.bundle_digest = verification_bundle_digest(&bundle).expect("digest");
    assert_eq!(
        serde_json::to_value(verification_state(&bundle)).expect("state"),
        "unsafe_cleanup"
    );

    bundle.results.clear();
    bundle.omitted_checks.clear();
    bundle.required_check_count = 0;
    bundle.required_gate = RequiredGateOutcome::NotApplicable;
    bundle.bundle_digest = verification_bundle_digest(&bundle).expect("not-applicable digest");
    assert_eq!(
        serde_json::to_value(verification_state(&bundle)).expect("state"),
        "not_applicable"
    );
}
