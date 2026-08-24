use super::{
    concise_output::ResponseByteBudget,
    domain::WorkspaceProvenanceKey,
    mcp_support::closed_structured_response,
    read_output::{
        CompactRead, concise_response, render_review_status, render_scope_status,
        render_workspace_status,
    },
    review_status::ReviewStatusCapture,
    role::{
        ConcernScopeStatusView, FindingDispositionInput, FindingKindInput, FindingSeverityInput,
        FindingStatusView, LifecycleStageInput, PlanningStatusView, ReviewEvidencePageView,
        ReviewFindingPageView, ReviewFindingView, ReviewRecordStateInput, ReviewRecordsView,
        WorkspaceStatusView, control_contract::ReviewRecordsPageInput,
    },
};

#[test]
fn public_tools_have_one_canonical_result_without_read_format() {
    #[derive(serde::Serialize)]
    struct StructuredResult {
        state: &'static str,
    }

    struct ConciseResult;

    impl CompactRead for ConciseResult {
        fn compact(&self) -> String {
            "one concise result\n".into()
        }
    }

    let concise = concise_response(&ConciseResult).expect("concise result");
    assert_eq!(concise.content.len(), 1);
    assert!(concise.content[0].as_text().is_some());
    assert!(concise.structured_content.is_none());

    let structured = closed_structured_response(&StructuredResult { state: "ready" })
        .expect("structured result");
    assert!(structured.content.is_empty());
    assert_eq!(
        structured.structured_content,
        Some(serde_json::json!({"state": "ready"}))
    );

    let role_source = include_str!("role.rs");
    assert!(
        !role_source.contains("pub enum ReadFormat"),
        "the public role model still exposes caller-selected read formats"
    );
}

#[test]
fn status_workspace_and_scope_rows_are_bounded_and_line_safe() {
    let workspace = WorkspaceStatusView {
        registered: true,
        workspace_key: WorkspaceProvenanceKey::parse(format!("repo-sha256:{}", "a".repeat(64)))
            .expect("workspace key"),
        cursor: Some(7),
        project_paths: vec!["P01".to_owned()],
    };
    let rendered = render_workspace_status(&workspace).expect("workspace status");
    assert_eq!(rendered.as_str().lines().count(), 2);
    assert!(rendered.as_str().contains("allocation_cursor=7 projects=1"));

    let summary = "line one\n\"quoted\" Ω";
    let scope = ConcernScopeStatusView {
        scope: "P01".to_owned(),
        lifecycle_stage: LifecycleStageInput::Implementation,
        reconciliation: None,
        planning: PlanningStatusView {
            accepted: None,
            candidate: None,
            interrupted_stage: None,
            session: None,
        },
        closure: crate::coordination::role::ClosureStatusView::default(),
        actions: Vec::new(),
        dependency_edges: Vec::new(),
        findings: vec![FindingStatusView {
            finding_id: "018f1000-0000-7000-8000-000000000001".to_owned(),
            path: "P01/I01".to_owned(),
            kind: FindingKindInput::Planning,
            severity: FindingSeverityInput::High,
            summary: summary.to_owned(),
            disposition: FindingDispositionInput::Open,
        }],
        finding_count: 1,
        findings_truncated: false,
        current_clean_evidence_count: 0,
        current_changes_requested_evidence_count: 1,
    };
    let rendered = render_scope_status(&scope).expect("scope status");
    assert!(
        rendered
            .as_str()
            .contains(r#""line one\n\"quoted\" \u03A9""#)
    );
    assert_eq!(
        rendered
            .as_str()
            .lines()
            .filter(|line| line.contains("018f1000-0000-7000-8000-000000000001"))
            .count(),
        1
    );
}

#[test]
fn review_status_budget_keeps_only_complete_rows_and_one_continuation() {
    let findings = (0..128_u64)
        .map(|index| ReviewFindingView {
            finding_id: format!("018f1000-0000-7000-8000-{index:012x}"),
            path: "P01/I01/S01/C01/T01".to_owned(),
            kind: FindingKindInput::Implementation,
            assignment_id: None,
            evidence_id: None,
            severity: FindingSeverityInput::High,
            summary: "bounded summary".to_owned(),
            detail: "x".repeat(16_384),
            disposition: FindingDispositionInput::Open,
            recorded_sequence: index + 1,
            state: ReviewRecordStateInput::Current,
            invalidated_sequence: None,
            snapshot_id: None,
            revision_path: None,
            section_id: None,
        })
        .collect::<Vec<_>>();
    let capture = ReviewStatusCapture {
        findings: Vec::new(),
        finding_count: 0,
        findings_truncated: false,
        current_clean_evidence_count: 0,
        current_changes_requested_evidence_count: 0,
        review_records: ReviewRecordsView {
            review_cursor: 7,
            findings: ReviewFindingPageView {
                total: findings.len() as u64,
                items: findings,
                next_after: None,
            },
            evidence: ReviewEvidencePageView {
                items: Vec::new(),
                total: 0,
                next_after: None,
            },
        },
    };
    let rendered = render_review_status("P01", &capture, &ReviewRecordsPageInput::default())
        .expect("budgeted review status");
    assert!(ResponseByteBudget::maximum().fits(rendered.as_str().len()));
    let lines = rendered.as_str().lines().collect::<Vec<_>>();
    let finding_rows = lines
        .iter()
        .filter(|line| line.starts_with("finding "))
        .collect::<Vec<_>>();
    assert!(!finding_rows.is_empty());
    assert!(finding_rows.len() < 128);
    assert!(finding_rows.iter().all(|line| line.ends_with('"')));
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("--next coordinator_status "))
            .count(),
        1
    );
}
