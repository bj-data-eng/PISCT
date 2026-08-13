use super::planning_review_support::{
    changes_report, planning_review_fixture, public_status, submit_planning_decision,
};
use super::support::*;
use super::*;
use crate::coordination::role::ReviewPageInput;

struct StatusFixture {
    repository: SubmitRepository,
    service: CoordinationService,
    workspace_id: WorkspaceId,
    project: HierarchyPath,
    scope: HierarchyPath,
}

fn id(value: u64) -> String {
    format!("018f1000-0000-7000-8000-{value:012x}")
}

fn status_request(value: serde_json::Value) -> StatusRequest {
    if value.get("concern").is_some() {
        return serde_json::from_value(value).expect("typed status request");
    }
    let path = value.get("path").and_then(serde_json::Value::as_str);
    let translated = match (path, value.get("review_page")) {
        (None, _) => json!({"concern": "workspace"}),
        (Some(path), Some(page)) if !page.is_null() => json!({
            "concern": "review_records",
            "path": path,
            "page": page
        }),
        (Some(path), _) => json!({"concern": "scope", "path": path}),
    };
    serde_json::from_value(translated).expect("typed status request")
}

async fn fixture() -> StatusFixture {
    let mut entries = bootstrap_entries();
    entries.push((
        "initiatives/P02-I02-sibling.md".into(),
        b"# P02/I02 Sibling\n\n## 01. Objective\n\nStay isolated.\n".to_vec(),
    ));
    let (repository, service, workspace_id, project) = submit_project_fixture_with_entries(
        include_bytes!("../../../.surgeist/checks.json"),
        entries,
    )
    .await;
    StatusFixture {
        repository,
        service,
        workspace_id,
        project,
        scope: HierarchyPath::parse("P02/I01").expect("status scope"),
    }
}

async fn current_review_cursor(fixture: &StatusFixture) -> u64 {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("cursor connection");
    let mut rows = connection
        .sql_query(
            "SELECT last_workspace_sequence
             FROM coordination_role_projection_metadata WHERE workspace_id = ?",
            vec![Value::Text(fixture.workspace_id.to_string())],
        )
        .await
        .expect("cursor query");
    u64::try_from(
        rows.next()
            .await
            .expect("cursor row read")
            .expect("cursor row")
            .get::<i64>(0)
            .expect("cursor value"),
    )
    .expect("nonnegative cursor")
}

async fn imported_binding(fixture: &StatusFixture, path: &str) -> (String, String, String) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("binding connection");
    let mut rows = connection
        .sql_query(
            "SELECT selection.snapshot_id, revision.revision_id, section.section_id
             FROM coordination_snapshot_revisions selection
             JOIN coordination_planning_snapshots snapshot
               ON snapshot.snapshot_id = selection.snapshot_id
              AND snapshot.workspace_id = ?
             JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
              AND revision.workspace_id = snapshot.workspace_id
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             WHERE selection.entity_path = ?
             ORDER BY snapshot.published_sequence DESC, section.ordinal LIMIT 1",
            vec![
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("binding query");
    let row = rows
        .next()
        .await
        .expect("binding row read")
        .expect("binding row");
    (
        row.get::<String>(0).expect("snapshot ID"),
        row.get::<String>(1).expect("revision ID"),
        row.get::<String>(2).expect("section ID"),
    )
}

async fn insert_assignment(
    fixture: &StatusFixture,
    assignment_id: &str,
    target_path: &str,
    snapshot_id: &str,
) {
    fixture
        .service
        .store
        .database
        .connect()
        .expect("assignment connection")
        .sql_execute(
            "INSERT INTO coordination_assignments (
                 assignment_id, workspace_id, target_path, generation, role, action_kind,
                 state, context_digest, planning_snapshot_id, git_basis_id, last_sequence
             ) VALUES (?, ?, ?, 90, 'reviewer', 'review', 'completed', ?, ?, ?, 1)",
            vec![
                Value::Text(assignment_id.to_owned()),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(target_path.to_owned()),
                Value::Text(format!("context-{assignment_id}")),
                Value::Text(snapshot_id.to_owned()),
                Value::Text(format!("basis-{assignment_id}")),
            ],
        )
        .await
        .expect("assignment fixture");
}

async fn insert_implementation_finding(
    fixture: &StatusFixture,
    finding_id: &str,
    assignment_id: &str,
    sequence: u64,
    invalidated_sequence: Option<u64>,
) {
    fixture
        .service
        .store
        .database
        .connect()
        .expect("finding connection")
        .sql_execute(
            "INSERT INTO coordination_findings (
                 finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                 section_id, assignment_id, severity, summary, detail, disposition,
                 recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high', ?, ?,
                       'open', ?, ?)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(assignment_id.to_owned()),
                Value::Text(format!("summary {finding_id}")),
                Value::Text(format!("authored detail {finding_id}")),
                Value::Integer(i64::try_from(sequence).expect("finding sequence")),
                invalidated_sequence.map_or(Value::Null, |value| {
                    Value::Integer(i64::try_from(value).expect("invalidated sequence"))
                }),
            ],
        )
        .await
        .expect("implementation finding fixture");
}

async fn insert_planning_finding(
    fixture: &StatusFixture,
    finding_id: &str,
    binding: (&str, &str, &str),
    assignment_id: Option<&str>,
    sequence: u64,
    invalidated_sequence: Option<u64>,
) {
    let (snapshot_id, revision_id, section_id) = binding;
    fixture
        .service
        .store
        .database
        .connect()
        .expect("planning finding connection")
        .sql_execute(
            "INSERT INTO coordination_findings (
                 finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                 section_id, assignment_id, severity, summary, detail, disposition,
                 recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'planning', ?, ?, ?, ?, 'medium', ?, ?, 'open', ?, ?)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(snapshot_id.to_owned()),
                Value::Text(revision_id.to_owned()),
                Value::Text(section_id.to_owned()),
                assignment_id.map_or(Value::Null, |value| Value::Text(value.to_owned())),
                Value::Text(format!("summary {finding_id}")),
                Value::Text(format!("authored detail {finding_id}")),
                Value::Integer(i64::try_from(sequence).expect("finding sequence")),
                invalidated_sequence.map_or(Value::Null, |value| {
                    Value::Integer(i64::try_from(value).expect("invalidated sequence"))
                }),
            ],
        )
        .await
        .expect("planning finding fixture");
}

async fn insert_evidence(
    fixture: &StatusFixture,
    evidence_id: &str,
    snapshot_id: &str,
    disposition: &str,
    sequence: u64,
    invalidated_sequence: Option<u64>,
) {
    fixture
        .service
        .store
        .database
        .connect()
        .expect("evidence connection")
        .sql_execute(
            "INSERT INTO coordination_planning_review_evidence (
                 evidence_id, workspace_id, snapshot_id, disposition,
                 recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(evidence_id.to_owned()),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(snapshot_id.to_owned()),
                Value::Text(disposition.to_owned()),
                Value::Integer(i64::try_from(sequence).expect("evidence sequence")),
                invalidated_sequence.map_or(Value::Null, |value| {
                    Value::Integer(i64::try_from(value).expect("invalidated sequence"))
                }),
            ],
        )
        .await
        .expect("evidence fixture");
}

async fn link(fixture: &StatusFixture, evidence_id: &str, finding_id: &str, ordinal: u64) {
    fixture
        .service
        .store
        .database
        .connect()
        .expect("link connection")
        .sql_execute(
            "INSERT INTO coordination_planning_review_report_findings (
                 workspace_id, evidence_id, finding_id, ordinal
             ) VALUES (?, ?, ?, ?)",
            vec![
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(evidence_id.to_owned()),
                Value::Text(finding_id.to_owned()),
                Value::Integer(i64::try_from(ordinal).expect("link ordinal")),
            ],
        )
        .await
        .expect("report link fixture");
}

async fn seed_attributable_rows(fixture: &StatusFixture) {
    let cursor = current_review_cursor(fixture).await;
    let (snapshot, child_revision, child_section) = imported_binding(fixture, "P02/I01").await;
    let (_, sibling_revision, sibling_section) = imported_binding(fixture, "P02/I02").await;
    let child_assignment = id(10);
    let sibling_assignment = id(11);
    let project_assignment = id(12);
    insert_assignment(fixture, &child_assignment, "P02/I01/S01/C01/T01", &snapshot).await;
    insert_assignment(fixture, &sibling_assignment, "P02/I02", &snapshot).await;
    insert_assignment(fixture, &project_assignment, "P03/I01", &snapshot).await;

    insert_planning_finding(
        fixture,
        &id(100),
        (&snapshot, &child_revision, &child_section),
        Some(&child_assignment),
        1,
        None,
    )
    .await;
    insert_implementation_finding(fixture, &id(101), &child_assignment, 1, None).await;
    insert_planning_finding(
        fixture,
        &id(102),
        (&snapshot, &child_revision, &child_section),
        None,
        1,
        Some(cursor),
    )
    .await;
    insert_planning_finding(
        fixture,
        &id(103),
        (&snapshot, &child_revision, &child_section),
        None,
        1,
        None,
    )
    .await;
    insert_planning_finding(
        fixture,
        &id(200),
        (&snapshot, &sibling_revision, &sibling_section),
        Some(&sibling_assignment),
        1,
        None,
    )
    .await;
    insert_implementation_finding(fixture, &id(201), &project_assignment, 1, None).await;

    insert_evidence(fixture, &id(300), &snapshot, "changes_requested", 1, None).await;
    insert_evidence(fixture, &id(301), &snapshot, "clean", 1, None).await;
    insert_evidence(fixture, &id(302), &snapshot, "changes_requested", 1, None).await;
    insert_evidence(fixture, &id(303), &snapshot, "clean", 1, Some(cursor)).await;
    link(fixture, &id(300), &id(100), 1).await;
    link(fixture, &id(300), &id(102), 2).await;
    link(fixture, &id(302), &id(200), 1).await;

    let other_workspace = id(900);
    fixture
        .service
        .store
        .database
        .connect()
        .expect("isolated workspace connection")
        .sql_execute(
            "INSERT INTO coordination_findings (
                 finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                 section_id, assignment_id, severity, summary, detail, disposition,
                 recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'critical',
                       'other workspace', 'must stay isolated', 'open', 1, NULL)",
            vec![
                Value::Text(id(901)),
                Value::Text(other_workspace),
                Value::Text(id(902)),
            ],
        )
        .await
        .expect("isolated workspace finding");
}

async fn status_json(
    fixture: &StatusFixture,
    request: StatusRequest,
) -> Result<serde_json::Value, ToolError> {
    let (path, page) = match request {
        crate::coordination::role::control_contract::CoordinatorStatusRequest::Scope(value) => {
            (value.path, ReviewPageInput::default())
        }
        crate::coordination::role::control_contract::CoordinatorStatusRequest::ReviewRecords(
            value,
        ) => {
            let page = value.page.unwrap_or_default();
            (
                value.path,
                ReviewPageInput {
                    finding_after: page.finding_after,
                    evidence_after: page.evidence_after,
                    limit: page.limit,
                    review_cursor: page.review_cursor,
                },
            )
        }
        _ => panic!("legacy status JSON helper only supports scoped concerns"),
    };
    let path = HierarchyPath::parse(&path).expect("status path");
    fixture
        .service
        .store
        .lifecycle_status_with_review_page(&fixture.workspace_id, &path, page)
        .await
        .map_err(|error| status_error(error, &path))
        .and_then(|status| serde_json::to_value(status).map_err(tool_error))
}

#[tokio::test]
async fn public_planning_review_submission_reaches_c02_status_readback() {
    let fixture = planning_review_fixture().await;
    let report = changes_report(&fixture.targets[..1]);
    let result = submit_planning_decision(&fixture, SubmissionOutcome::Returned, report.clone())
        .await
        .expect("public planning-review submission");
    let receipt = result.review_report.expect("public review receipt");
    let status = public_status(&fixture, &fixture.project.to_string()).await;
    let finding = &status["scope"]["review_records"]["findings"]["items"][0];
    assert_eq!(finding["finding_id"], receipt.finding_ids[0]);
    assert_eq!(finding["evidence_id"], receipt.evidence_id);
    assert_eq!(finding["revision_path"], report.findings[0].revision_path);
    assert_eq!(finding["section_id"], report.findings[0].section_id);
    assert_eq!(finding["summary"], report.findings[0].summary);
    assert_eq!(finding["detail"], report.findings[0].detail);
}

#[tokio::test]
async fn coordinator_status_pages_review_records_from_current_cursor() {
    let fixture = fixture().await;
    seed_attributable_rows(&fixture).await;
    let first = status_json(
        &fixture,
        status_request(json!({
            "path": fixture.scope.to_string(),
            "format": "json",
            "review_page": {
                "finding_after": null,
                "evidence_after": null,
                "limit": 1,
                "review_cursor": null
            }
        })),
    )
    .await
    .expect("first status page");
    let records = &first["scope"]["review_records"];
    let cursor = records["review_cursor"].as_u64().expect("review cursor");
    assert_eq!(records["findings"]["total"], 4);
    assert_eq!(records["evidence"]["total"], 1);
    assert_eq!(records["findings"]["items"][0]["finding_id"], id(100));
    assert_eq!(records["findings"]["items"][0]["evidence_id"], id(300));
    assert_eq!(
        records["findings"]["items"][0]["detail"],
        format!("authored detail {}", id(100))
    );
    assert_eq!(records["evidence"]["items"][0]["evidence_id"], id(300));
    assert_eq!(
        records["evidence"]["items"][0]["matching_finding_ids"],
        json!([id(100), id(102)])
    );

    let second = status_json(
        &fixture,
        status_request(json!({
            "path": fixture.scope.to_string(),
            "format": "json",
            "review_page": {
                "finding_after": records["findings"]["next_after"],
                "evidence_after": records["evidence"]["next_after"],
                "limit": 2,
                "review_cursor": cursor
            }
        })),
    )
    .await
    .expect("continued status page");
    assert_eq!(second["scope"]["review_records"]["review_cursor"], cursor);
    assert_eq!(
        second["scope"]["review_records"]["findings"]["items"][0]["finding_id"],
        id(101)
    );
    assert_eq!(
        second["scope"]["review_records"]["findings"]["items"][1]["state"],
        "invalidated"
    );
    assert_eq!(
        second["scope"]["review_records"]["evidence"]["items"][0]["evidence_id"],
        id(300)
    );

    let third = status_json(
        &fixture,
        status_request(json!({
            "path": fixture.scope.to_string(),
            "format": "json",
            "review_page": {
                "finding_after": second["scope"]["review_records"]["findings"]["next_after"],
                "evidence_after": null,
                "limit": 2,
                "review_cursor": cursor
            }
        })),
    )
    .await
    .expect("final status page");
    let legacy = &third["scope"]["review_records"]["findings"]["items"][0];
    assert_eq!(legacy["finding_id"], id(103));
    assert!(legacy["assignment_id"].is_null());
    assert!(legacy["evidence_id"].is_null());
    assert!(third["scope"]["review_records"]["findings"]["next_after"].is_null());
    assert!(third["scope"]["review_records"]["evidence"]["next_after"].is_null());

    let restart = status_json(
        &fixture,
        status_request(json!({
            "path": fixture.scope.to_string(),
            "format": "json",
            "review_page": {
                "finding_after": null,
                "evidence_after": null,
                "limit": 1,
                "review_cursor": cursor
            }
        })),
    )
    .await
    .expect("current-cursor restart");
    assert_eq!(
        restart["scope"]["review_records"]["findings"]["items"][0]["finding_id"],
        id(100)
    );
    let serialized = serde_json::to_string(&first).expect("status JSON");
    for isolated in [id(200), id(201), id(901)] {
        assert!(
            !serialized.contains(&isolated),
            "leaked isolated row {isolated}"
        );
    }
}

#[tokio::test]
async fn unlinked_clean_evidence_is_visible_only_at_its_exact_scope() {
    let fixture = fixture().await;
    let (snapshot, _, _) = imported_binding(&fixture, "P02/I01").await;
    let evidence_id = id(310);
    insert_evidence(&fixture, &evidence_id, &snapshot, "clean", 1, None).await;

    let exact = status_json(
        &fixture,
        status_request(json!({"path": fixture.project.to_string(), "format": "json"})),
    )
    .await
    .expect("exact-scope status");
    assert_eq!(exact["scope"]["review_records"]["evidence"]["total"], 1);
    assert_eq!(
        exact["scope"]["review_records"]["evidence"]["items"][0]["evidence_id"],
        evidence_id
    );
    assert_eq!(
        exact["scope"]["review_records"]["evidence"]["items"][0]["matching_finding_ids"],
        json!([])
    );
    assert_eq!(exact["scope"]["current_clean_evidence_count"], 1);

    let child = status_json(
        &fixture,
        status_request(json!({"path": fixture.scope.to_string(), "format": "json"})),
    )
    .await
    .expect("child-scope status");
    assert_eq!(child["scope"]["review_records"]["evidence"]["total"], 0);
    assert_eq!(child["scope"]["current_clean_evidence_count"], 0);
    assert_eq!(
        child["scope"]["current_changes_requested_evidence_count"],
        0
    );

    let compact = fixture
        .service
        .coordinator_status(
            Parameters(status_request(json!({
                "path": fixture.scope.to_string(),
                "format": "summary"
            }))),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("child compact status")
        .content[0]
        .as_text()
        .expect("child compact status text")
        .text
        .clone();
    assert!(compact.contains("clean_evidence=0 changes_requested_evidence=0"));
}

#[tokio::test]
async fn review_and_recovery_continuations_stale_without_rows() {
    verify_review_and_recovery_continuations_stale_without_rows().await;
}

pub(crate) async fn verify_review_and_recovery_continuations_stale_without_rows() {
    let fixture = fixture().await;
    seed_attributable_rows(&fixture).await;
    let first = status_json(
        &fixture,
        status_request(json!({
            "path": fixture.scope.to_string(),
            "format": "json",
            "review_page": {
                "finding_after": null,
                "evidence_after": null,
                "limit": 1,
                "review_cursor": null
            }
        })),
    )
    .await
    .expect("first status page");
    let records = &first["scope"]["review_records"];
    let cursor = records["review_cursor"].as_u64().expect("review cursor");
    fixture
        .service
        .coordinator_next(
            Parameters(PathRequest {
                path: fixture.project.to_string(),
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("observable role mutation");
    let stale = status_json(
        &fixture,
        status_request(json!({
            "path": fixture.scope.to_string(),
            "format": "json",
            "review_page": {
                "finding_after": records["findings"]["next_after"],
                "evidence_after": null,
                "limit": 1,
                "review_cursor": cursor
            }
        })),
    )
    .await
    .expect_err("stale page must fail")
    .into_failure();
    assert_eq!((stale.code, stale.retryable), ("stale_review_cursor", true));
    let public_stale = fixture
        .service
        .coordinator_status(
            Parameters(status_request(json!({
                "concern": "review_records",
                "path": fixture.scope.to_string(),
                "page": {
                    "finding_after": records["findings"]["next_after"],
                    "evidence_after": null,
                    "limit": 1,
                    "review_cursor": cursor
                }
            }))),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect_err("public stale review continuation");
    let public_stale = tool_failure_json(public_stale);
    assert_eq!(public_stale["code"], "stale_review_cursor");
    assert_eq!(
        public_stale["recovery"],
        json!({"concern": "review_records", "path": fixture.scope.to_string()})
    );
    assert!(public_stale.get("items").is_none());

    insert_recovery_operations(&fixture).await;
    let recovery_first = fixture
        .service
        .coordinator_status(
            Parameters(status_request(json!({
                "concern": "recovery",
                "path": fixture.scope.to_string(),
                "page": {"recovery_cursor": null, "after": null, "limit": 1}
            }))),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("first recovery page")
        .structured_content
        .expect("structured recovery page");
    let recovery_next = recovery_first["next"].clone();
    assert_eq!(recovery_first["items"].as_array().expect("items").len(), 1);
    fixture
        .service
        .store
        .database
        .connect()
        .expect("recovery mutation connection")
        .sql_execute(
            "UPDATE coordination_git_operations SET state = 'recorded'
             WHERE operation_id = 'status-recovery-generation'",
            (),
        )
        .await
        .expect("recovery mutation");
    let recovery_stale = fixture
        .service
        .coordinator_status(
            Parameters(status_request(recovery_next)),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect_err("stale recovery continuation");
    let recovery_stale = tool_failure_json(recovery_stale);
    assert_eq!(recovery_stale["code"], "stale_recovery_cursor");
    assert_eq!(
        recovery_stale["recovery"],
        json!({"concern": "recovery", "path": fixture.scope.to_string()})
    );
    assert!(recovery_stale.get("items").is_none());

    let current = current_review_cursor(&fixture).await;
    let events_before = fixture
        .service
        .store
        .event_count()
        .await
        .expect("event count");
    let invalid_requests = [
        json!({
            "path": fixture.scope.to_string(), "format": "json",
            "review_page": {"finding_after": id(100).to_ascii_uppercase(), "evidence_after": null, "limit": 1, "review_cursor": current}
        }),
        json!({
            "path": fixture.scope.to_string(), "format": "json",
            "review_page": {"finding_after": id(100), "evidence_after": null, "limit": 1, "review_cursor": null}
        }),
        json!({
            "path": fixture.scope.to_string(), "format": "json",
            "review_page": {"finding_after": id(200), "evidence_after": null, "limit": 1, "review_cursor": current}
        }),
    ];
    for request in invalid_requests {
        let failure = status_json(&fixture, status_request(request))
            .await
            .expect_err("invalid review page must fail")
            .into_failure();
        assert_eq!((failure.code, failure.retryable), ("invalid_input", false));
    }
    assert_eq!(
        fixture
            .service
            .store
            .event_count()
            .await
            .expect("event count"),
        events_before,
        "invalid status reads mutated the ledger"
    );
    for malformed in [
        json!({
            "concern": "review_records", "path": fixture.scope.to_string(),
            "page": {"finding_after": null, "evidence_after": null, "limit": 0, "review_cursor": null}
        }),
        json!({
            "path": fixture.scope.to_string(), "format": "json",
            "review_page": {"evidence_after": null, "limit": 1, "review_cursor": null}
        }),
        json!({
            "path": fixture.scope.to_string(), "format": "json",
            "review_page": {"finding_after": null, "evidence_after": null, "limit": 1, "review_cursor": null, "extra": false}
        }),
    ] {
        assert!(serde_json::from_value::<StatusRequest>(malformed).is_err());
    }
}

async fn insert_recovery_operations(fixture: &StatusFixture) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("recovery fixture connection");
    for (operation_id, kind, target) in [
        ("status-recovery-generation", "generated_plans", Value::Null),
        (
            "status-recovery-publication",
            "publication",
            Value::Text(r#"{"target":"fsck"}"#.to_owned()),
        ),
    ] {
        connection
            .sql_execute(
                "INSERT INTO coordination_git_operations (
                    operation_id, workspace_id, assignment_id, project_path, operation_kind,
                    state, prepared_digest, expected_head, resulting_commit, worktree_root,
                    git_directory, head_reference, snapshot_digest, project_folder,
                    target_json, failure
                 ) VALUES (?, ?, 'status-recovery-assignment', 'P02', ?, 'prepared',
                           ?, ?, NULL, '/repo', '/repo/.git', 'refs/heads/main', ?, NULL, ?, NULL)",
                vec![
                    Value::Text(operation_id.to_owned()),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(kind.to_owned()),
                    Value::Text(format!("sha256:{}", "a".repeat(64))),
                    Value::Text("a".repeat(40)),
                    Value::Text(format!("sha256:{}", "b".repeat(64))),
                    target,
                ],
            )
            .await
            .expect("recovery operation fixture");
    }
}

#[tokio::test]
async fn coordinator_status_summarizes_129_findings_without_corruption() {
    let fixture = fixture().await;
    let (snapshot, _, _) = imported_binding(&fixture, "P02/I01").await;
    let assignment = id(20);
    insert_assignment(&fixture, &assignment, "P02/I01/S01/C01/T01", &snapshot).await;
    for offset in 0..129 {
        insert_implementation_finding(&fixture, &id(1_000 + offset), &assignment, 1, None).await;
    }
    let status = status_json(
        &fixture,
        status_request(json!({"path": fixture.scope.to_string(), "format": "json"})),
    )
    .await
    .expect("bounded status");
    let scope = &status["scope"];
    assert_eq!(
        scope["findings"].as_array().expect("finding summary").len(),
        128
    );
    assert_eq!(scope["finding_count"], 129);
    assert_eq!(scope["findings_truncated"], true);
    assert_eq!(scope["findings"][0]["finding_id"], id(1_000));
    assert_eq!(scope["findings"][127]["finding_id"], id(1_127));
}

#[tokio::test]
async fn status_concise_rows_are_line_safe_and_json_equivalent() {
    verify_status_concise_rows_are_line_safe_and_json_equivalent().await;
}

pub(crate) async fn verify_status_concise_rows_are_line_safe_and_json_equivalent() {
    let fixture = fixture().await;
    seed_attributable_rows(&fixture).await;
    let authored = "line one\n\"quoted\" Ω";
    fixture
        .service
        .store
        .database
        .connect()
        .expect("line-safe fixture connection")
        .sql_execute(
            "UPDATE coordination_findings SET summary = ? WHERE finding_id = ?",
            vec![Value::Text(authored.to_owned()), Value::Text(id(100))],
        )
        .await
        .expect("line-safe finding summary");
    let json_status = status_json(
        &fixture,
        status_request(json!({"path": fixture.scope.to_string(), "format": "json"})),
    )
    .await
    .expect("JSON status");
    let compact = fixture
        .service
        .coordinator_status(
            Parameters(status_request(json!({
                "path": fixture.scope.to_string(),
                "format": "summary"
            }))),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("compact status")
        .content[0]
        .as_text()
        .expect("compact status text")
        .text
        .clone();
    let scope = &json_status["scope"];
    assert_eq!(scope["finding_count"], 3);
    assert_eq!(scope["findings_truncated"], false);
    assert_eq!(scope["current_clean_evidence_count"], 0);
    assert_eq!(scope["current_changes_requested_evidence_count"], 1);
    assert_eq!(scope["findings"][0]["summary"], authored);
    assert!(compact.contains("findings=3/3 findings_truncated=false"));
    assert!(compact.contains("clean_evidence=0 changes_requested_evidence=1"));
    assert!(compact.contains(r#""line one\n\"quoted\" \u03A9""#));
    assert_eq!(
        compact
            .lines()
            .filter(|line| line.contains(id(100).as_str()))
            .count(),
        1
    );
    assert!(!compact.contains("authored detail"));
}
