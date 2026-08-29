use super::support::*;
use super::*;

use crate::coordination::role::{
    CoordinatorEditRequest, DocumentEditInput, DocumentReadInput, DocumentReadItemInput,
    DocumentReadSelectionInput, DocumentSearchArchivedInput, DocumentSearchBasisInput,
    DocumentSearchFieldInput, DocumentSearchInput, DocumentSearchQueryInput, DocumentSourceInput,
    SectionKindInput,
};

async fn continuation_fixture() -> (SubmitRepository, CoordinationService, DocumentSearchInput) {
    let (repository, service, _, _) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let first_page = service
        .document_search(
            Parameters(DocumentSearchInput {
                basis: DocumentSearchBasisInput::Drafts {
                    scope: "P02".into(),
                },
                scope: "P02/I01".into(),
                query: DocumentSearchQueryInput::Literal {
                    value: "Complete".into(),
                },
                fields: vec![DocumentSearchFieldInput::Body],
                section_kinds: None,
                archived: Some(DocumentSearchArchivedInput::Exclude),
                limit: Some(1),
                continuation: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("first document search page");
    assert!(first_page.structured_content.is_none());
    let text = &first_page.content[0]
        .as_text()
        .expect("concise document search text")
        .text;
    let continuation = text
        .lines()
        .find_map(|line| line.strip_prefix("--next document_search "))
        .expect("copyable document search continuation");
    let request =
        serde_json::from_str::<DocumentSearchInput>(continuation).expect("typed continuation");
    (repository, service, request)
}

async fn assert_closed_invalid_continuation(
    repository: &SubmitRepository,
    service: &CoordinationService,
    request: DocumentSearchInput,
) {
    let error = service
        .document_search(
            Parameters(request),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("modified first-page request must invalidate continuation");
    let result = error
        .into_call_tool_result()
        .expect("domain failure becomes a tool result");
    assert_eq!(result.is_error, Some(true));
    let failure = serde_json::json!({
        "code": "invalid_input",
        "message": "document search continuation is invalid",
        "retryable": false
    });
    assert_eq!(result.structured_content, Some(failure.clone()));
    assert_eq!(result.content.len(), 1);
    assert_eq!(
        result.content[0]
            .as_text()
            .expect("standard structured failure mirror")
            .text,
        failure.to_string(),
        "failure content must contain only the closed error, never search rows"
    );
}

pub(crate) async fn verify_continuation_rejects_modified_query_without_rows() {
    let (repository, service, mut request) = continuation_fixture().await;
    request.query = DocumentSearchQueryInput::Literal {
        value: "P02".into(),
    };
    assert_closed_invalid_continuation(&repository, &service, request).await;
}

pub(crate) async fn verify_continuation_rejects_modified_filters_without_rows() {
    let (repository, service, request) = continuation_fixture().await;
    let mut changed_fields = request.clone();
    changed_fields.fields = vec![
        DocumentSearchFieldInput::Heading,
        DocumentSearchFieldInput::Body,
    ];
    assert_closed_invalid_continuation(&repository, &service, changed_fields).await;

    let mut changed_kinds = request.clone();
    changed_kinds.section_kinds = Some(vec![SectionKindInput::Objective]);
    assert_closed_invalid_continuation(&repository, &service, changed_kinds).await;

    let mut changed_archived = request;
    changed_archived.archived = Some(DocumentSearchArchivedInput::Include);
    assert_closed_invalid_continuation(&repository, &service, changed_archived).await;
}

pub(crate) async fn verify_continuation_rejects_modified_scope_without_rows() {
    let (repository, service, mut request) = continuation_fixture().await;
    request.scope = "P02".into();
    assert_closed_invalid_continuation(&repository, &service, request).await;
}

pub(crate) async fn verify_continuation_rejects_modified_limit_without_rows() {
    let (repository, service, mut request) = continuation_fixture().await;
    request.limit = Some(2);
    assert_closed_invalid_continuation(&repository, &service, request).await;
}

async fn copied_draft_selector(
    repository: &SubmitRepository,
    service: &CoordinationService,
    path: &str,
    query: &str,
) -> DocumentReadItemInput {
    let result = service
        .document_search(
            Parameters(DocumentSearchInput {
                basis: DocumentSearchBasisInput::Drafts { scope: path.into() },
                scope: path.into(),
                query: DocumentSearchQueryInput::Literal {
                    value: query.into(),
                },
                fields: vec![DocumentSearchFieldInput::Body],
                section_kinds: None,
                archived: Some(DocumentSearchArchivedInput::Exclude),
                limit: Some(32),
                continuation: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("copyable document search");
    let line = result.content[0]
        .as_text()
        .expect("concise search text")
        .text
        .lines()
        .find(|line| !line.starts_with("--next "))
        .expect("search row");
    let mut columns = line.splitn(3, ' ');
    let source = columns.next().expect("source token");
    let locator = columns.next().expect("locator token").to_owned();
    let draft = source.strip_prefix("draft:").expect("draft token");
    let (path, guard) = draft.rsplit_once("/G").expect("draft generation");
    let (generation, basis_digest) = guard.split_once('@').expect("draft guard");
    DocumentReadItemInput {
        source: DocumentSourceInput::Draft {
            path: path.into(),
            generation: generation.parse().expect("numeric generation"),
            basis_digest: basis_digest.into(),
        },
        locator,
    }
}

async fn replace_objective_body(
    repository: &SubmitRepository,
    service: &CoordinationService,
    path: &str,
    body: &str,
) {
    let caller = caller_workspace(&repository.canonical_path()).await;
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    let document = boundary
        .read_document(
            caller.workspace_key(),
            crate::coordination::role::DocumentReadRequest {
                path: path.into(),
                offset: None,
                limit: None,
                body_limit_bytes: Some(16 * 1024),
            },
        )
        .await
        .expect("draft fixture read");
    let objective = document.sections.first().expect("objective section");
    boundary
        .edit(
            caller.workspace_key(),
            CoordinatorEditRequest {
                path: path.into(),
                planning_session: None,
                expected_generation: document.generation.expect("draft generation"),
                document_operations: vec![DocumentEditInput::Replace {
                    section_id: objective.section_id.clone(),
                    heading: objective.heading.clone(),
                    body: body.into(),
                    section_kind: objective.kind,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("replace objective body");
}

fn document_read_request(item: DocumentReadItemInput) -> DocumentReadInput {
    DocumentReadInput {
        selection: DocumentReadSelectionInput::Sections { items: vec![item] },
        archived: None,
        limit: Some(1),
        continuation: None,
    }
}

fn document_read_request_with_public_section_id(
    source: &DocumentSourceInput,
    section_id: &str,
    archived: Option<DocumentSearchArchivedInput>,
) -> Result<DocumentReadInput, serde_json::Error> {
    let mut request = serde_json::json!({
        "selection": {
            "kind": "sections",
            "items": [{
                "source": source,
                "section_id": section_id
            }]
        },
        "limit": 1
    });
    if let Some(archived) = archived {
        request["archived"] = serde_json::to_value(archived).expect("archived policy JSON");
    }
    serde_json::from_value(request)
}

fn parse_frame(text: &str) -> (usize, usize, usize, &str, Option<&str>) {
    let header_end = text.find('\n').expect("frame header LF");
    let range = text[..header_end]
        .split_whitespace()
        .nth(3)
        .expect("frame byte range");
    let (range, total) = range.split_once('/').expect("frame total");
    let (start, end) = range.split_once("..").expect("half-open range");
    let start = start.parse::<usize>().expect("numeric start");
    let end = end.parse::<usize>().expect("numeric end");
    let total = total.parse::<usize>().expect("numeric total");
    let body_start = header_end + 1;
    let body_end = body_start + (end - start);
    let body = text.get(body_start..body_end).expect("counted UTF-8 body");
    assert_eq!(text.as_bytes().get(body_end), Some(&b'\n'), "framing LF");
    let remainder = &text[body_end + 1..];
    let next = if remainder.is_empty() {
        None
    } else {
        Some(
            remainder
                .strip_prefix("--next document_read ")
                .and_then(|line| line.strip_suffix('\n'))
                .unwrap_or_else(|| panic!("one document read continuation, got {remainder:?}")),
        )
    };
    (start, end, total, body, next)
}

pub(crate) mod read {
    use super::*;

    pub(crate) async fn verify_mutation_requires_canonical_section_identity() {
        let (repository, service, _, _) =
            submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
        let path = "P02/I01/S01/C01/T01";
        let caller = caller_workspace(&repository.canonical_path()).await;
        let boundary = CoordinationCommandBoundary::new(service.store.clone());
        let before = boundary
            .read_document(
                caller.workspace_key(),
                crate::coordination::role::DocumentReadRequest {
                    path: path.into(),
                    offset: None,
                    limit: None,
                    body_limit_bytes: None,
                },
            )
            .await
            .expect("canonical document state");
        let public_document = serde_json::to_value(&before).expect("public document JSON");
        for section in public_document["sections"]
            .as_array()
            .expect("public document sections")
        {
            SectionId::parse(
                section["section_id"]
                    .as_str()
                    .expect("public UUIDv7 section identity"),
            )
            .expect("canonical public UUIDv7 section identity");
            assert!(section.get("number").is_none());
        }
        let objective = before
            .sections
            .iter()
            .find(|section| section.kind == SectionKindInput::Objective)
            .expect("canonical objective section");
        let canonical_section_id = objective.section_id.clone();
        let heading = objective.heading.clone();
        let generation = before.generation.expect("draft generation");
        let copied = copied_draft_selector(&repository, &service, path, "Complete").await;
        let returned_section_id = copied.locator.clone();
        let numeric_locator = "01".to_owned();
        let event_count = service.store.event_count().await.expect("event count");

        let numeric_read = service
            .document_read(
                Parameters(document_read_request(DocumentReadItemInput {
                    source: copied.source.clone(),
                    locator: numeric_locator.clone(),
                })),
                caller_metadata(&repository.canonical_path()),
            )
            .await;
        let public_uuid_read = match document_read_request_with_public_section_id(
            &copied.source,
            &canonical_section_id,
            None,
        ) {
            Ok(request) => service
                .document_read(
                    Parameters(request),
                    caller_metadata(&repository.canonical_path()),
                )
                .await
                .map(|_| ())
                .map_err(|error| format!("{error:?}")),
            Err(error) => Err(error.to_string()),
        };
        let numeric_edit = boundary
            .edit(
                caller.workspace_key(),
                CoordinatorEditRequest {
                    path: path.into(),
                    planning_session: None,
                    expected_generation: generation,
                    document_operations: vec![DocumentEditInput::Replace {
                        section_id: numeric_locator,
                        heading: heading.clone(),
                        body: "Numeric identities cannot mutate documents.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                },
            )
            .await;
        assert!(
            public_uuid_read.is_ok() && numeric_read.is_err() && numeric_edit.is_err(),
            "UUID-only public selector contract is not active: uuid_read={public_uuid_read:?}, numeric_read_ok={}, numeric_edit_ok={}",
            numeric_read.is_ok(),
            numeric_edit.is_ok()
        );
        assert_eq!(
            returned_section_id, canonical_section_id,
            "public search must return the exact editable section identity"
        );
        let failure = numeric_edit
            .expect_err("numeric section identity must be rejected")
            .into_failure();
        assert_eq!(failure.code, "invalid_input");
        assert!(!failure.retryable);
        assert_eq!(
            boundary
                .read_document(
                    caller.workspace_key(),
                    crate::coordination::role::DocumentReadRequest {
                        path: path.into(),
                        offset: None,
                        limit: None,
                        body_limit_bytes: None,
                    },
                )
                .await
                .expect("document after rejected numeric identity"),
            before,
            "rejected numeric identity changed document state"
        );
        assert_eq!(
            service.store.event_count().await.expect("event count"),
            event_count,
            "rejected numeric identity wrote an event"
        );

        boundary
            .edit(
                caller.workspace_key(),
                CoordinatorEditRequest {
                    path: path.into(),
                    planning_session: None,
                    expected_generation: generation,
                    document_operations: vec![DocumentEditInput::Replace {
                        section_id: returned_section_id,
                        heading,
                        body: "Canonical section identity mutates documents.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                },
            )
            .await
            .expect("canonical section identity succeeds");
        let after = boundary
            .read_document(
                caller.workspace_key(),
                crate::coordination::role::DocumentReadRequest {
                    path: path.into(),
                    offset: None,
                    limit: None,
                    body_limit_bytes: None,
                },
            )
            .await
            .expect("canonical mutation readback");
        assert_eq!(after.generation, Some(generation + 1));
        assert!(after.sections.iter().any(|section| {
            section.section_id == canonical_section_id
                && section.body == "Canonical section identity mutates documents."
        }));
    }

    pub(crate) async fn verify_copied_selector_returns_exact_counted_body_with_delimiter_text() {
        let (repository, service, _, _) =
            submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
        let path = "P02/I01/S01/C01/T01";
        let body = "first line\n@@ P99/V99 0..4/4 \"fake\"\nlast line\n";
        replace_objective_body(&repository, &service, path, body).await;
        let item = copied_draft_selector(&repository, &service, path, "fake").await;
        let result = service
            .document_read(
                Parameters(document_read_request(item)),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("exact counted body frame");
        assert!(result.structured_content.is_none());
        let text = &result.content[0].as_text().expect("concise text").text;
        let (start, end, total, selected, next) = parse_frame(text);
        assert_eq!((start, end, total), (0, body.len(), body.len()));
        assert_eq!(selected, body);
        assert!(next.is_none());
    }

    pub(crate) async fn verify_utf8_chunk_continuations_reconstruct_exact_body() {
        let (repository, service, _, _) =
            submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
        let path = "P02/I01/S01/C01/T01";
        let body = format!("chunk-start {}", "é😀".repeat(220_000));
        replace_objective_body(&repository, &service, path, &body).await;
        let item = copied_draft_selector(&repository, &service, path, "chunk-start").await;
        let mut request = document_read_request(item);
        let mut reconstructed = String::new();
        let mut expected_start = 0_usize;
        loop {
            let result = service
                .document_read(
                    Parameters(request),
                    caller_metadata(&repository.canonical_path()),
                )
                .await
                .expect("UTF-8 body chunk");
            let text = &result.content[0].as_text().expect("concise text").text;
            let (start, end, total, selected, next) = parse_frame(text);
            assert_eq!(start, expected_start);
            assert!(body.is_char_boundary(start));
            assert!(body.is_char_boundary(end));
            assert_eq!(total, body.len());
            reconstructed.push_str(selected);
            expected_start = end;
            let Some(next) = next else { break };
            request = serde_json::from_str(next).expect("typed complete continuation");
        }
        assert_eq!(expected_start, body.len());
        assert_eq!(reconstructed, body);
    }

    pub(crate) async fn verify_outline_pages_are_minimal_and_copyable() {
        let (repository, service, _, _) =
            submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
        let path = "P02/I01/S01/C01/T01";
        let caller = caller_workspace(&repository.canonical_path()).await;
        let boundary = CoordinationCommandBoundary::new(service.store.clone());
        let document = boundary
            .read_document(
                caller.workspace_key(),
                crate::coordination::role::DocumentReadRequest {
                    path: path.into(),
                    offset: None,
                    limit: None,
                    body_limit_bytes: None,
                },
            )
            .await
            .expect("outline fixture document");
        let objective = document.sections.first().expect("outline root section");
        let objective_section_id = objective.section_id.clone();
        boundary
            .edit(
                caller.workspace_key(),
                CoordinatorEditRequest {
                    path: path.into(),
                    planning_session: None,
                    expected_generation: 0,
                    document_operations: vec![DocumentEditInput::Insert {
                        parent_section_id: Some(objective_section_id.clone()),
                        ordinal: 1,
                        heading: "Child evidence".into(),
                        body: "Nested outline child.".into(),
                        section_kind: SectionKindInput::Evidence,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                },
            )
            .await
            .expect("outline child fixture");
        let item = copied_draft_selector(&repository, &service, path, "Complete").await;
        let mut request = DocumentReadInput {
            selection: DocumentReadSelectionInput::Outline {
                source: item.source,
            },
            archived: None,
            limit: Some(1),
            continuation: None,
        };
        let first = service
            .document_read(
                Parameters(request.clone()),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("outline title page");
        let first = &first.content[0].as_text().expect("concise outline").text;
        let mut lines = first.lines();
        let title = lines.next().expect("title outline row");
        assert!(title.contains(" outline root \"Role Operations\""));
        assert!(!title.contains("id="));
        let next = lines
            .next()
            .and_then(|line| line.strip_prefix("--next document_read "))
            .expect("outline continuation");
        request = serde_json::from_str(next).expect("copyable root outline continuation");
        let second = service
            .document_read(
                Parameters(request.clone()),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("outline section page");
        let second = &second.content[0].as_text().expect("concise outline").text;
        let columns = second
            .lines()
            .next()
            .expect("outline row")
            .split_whitespace()
            .collect::<Vec<_>>();
        assert!(columns.len() >= 4);
        SectionId::parse(columns[1]).expect("outline UUIDv7 section identity");
        assert_eq!(columns[1], objective_section_id);
        assert_eq!(columns[2], "root");
        assert!(!second.contains("section_id"));
        assert!(!second.contains("objective]"));
        let next = second
            .lines()
            .nth(1)
            .and_then(|line| line.strip_prefix("--next document_read "))
            .expect("copyable child outline continuation");
        request = serde_json::from_str(next).expect("typed child outline continuation");
        let third = service
            .document_read(
                Parameters(request),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("outline child page");
        let third = &third.content[0].as_text().expect("child outline").text;
        let columns = third
            .lines()
            .next()
            .expect("child outline row")
            .split_whitespace()
            .collect::<Vec<_>>();
        assert!(columns.len() >= 4);
        SectionId::parse(columns[1]).expect("child UUIDv7 section identity");
        assert_eq!(columns[2], objective_section_id);
        assert!(third.contains(" \"Child evidence\"\n"));
    }

    pub(crate) async fn verify_mutable_read_stales_without_disturbing_revision() {
        let (repository, service, _, _) =
            submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
        let path = "P02/I01/S01/C01/T01";
        let draft_item = copied_draft_selector(&repository, &service, path, "Complete").await;
        let draft_request = document_read_request(draft_item.clone());
        let revision_request = document_read_request(DocumentReadItemInput {
            source: DocumentSourceInput::Revision {
                revision_path: format!("{path}/V01"),
            },
            locator: draft_item.locator,
        });
        let immutable_before = service
            .document_read(
                Parameters(revision_request.clone()),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("immutable revision before")
            .content[0]
            .as_text()
            .expect("revision text")
            .text
            .clone();
        replace_objective_body(&repository, &service, path, "Changed body").await;
        let error = service
            .document_read(
                Parameters(draft_request),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("guarded draft source must stale");
        let failure = error
            .into_call_tool_result()
            .expect("domain failure result");
        assert_eq!(
            failure.structured_content.as_ref().expect("failure")["code"],
            "stale_generation"
        );
        let failure_text = &failure.content[0].as_text().expect("failure text").text;
        assert!(!failure_text.contains("@@ "));
        assert!(!failure_text.contains("Complete P02"));
        let immutable_after = service
            .document_read(
                Parameters(revision_request),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("immutable revision after")
            .content[0]
            .as_text()
            .expect("revision text")
            .text
            .clone();
        assert_eq!(immutable_after, immutable_before);
    }

    pub(crate) async fn verify_invalid_and_missing_reads_fail_closed_without_writes() {
        let (repository, service, _, _) =
            submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
        let path = "P02/I01/S01/C01/T01";
        let item = copied_draft_selector(&repository, &service, path, "Complete").await;
        let event_count = service.store.event_count().await.expect("event count");

        let duplicate = DocumentReadInput {
            selection: DocumentReadSelectionInput::Sections {
                items: vec![item.clone(), item.clone()],
            },
            archived: None,
            limit: Some(2),
            continuation: None,
        };
        let invalid = service
            .document_read(
                Parameters(duplicate),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("duplicate selectors are invalid")
            .into_call_tool_result()
            .expect("invalid result");
        assert_eq!(
            invalid.structured_content.as_ref().expect("failure")["code"],
            "invalid_input"
        );
        assert!(
            !invalid.content[0]
                .as_text()
                .expect("failure text")
                .text
                .contains("@@ ")
        );

        let wrong_source =
            copied_draft_selector(&repository, &service, "P02/I01", "Complete P02/I01").await;
        let wrong_source = service
            .document_read(
                Parameters(document_read_request(DocumentReadItemInput {
                    source: wrong_source.source,
                    locator: item.locator.clone(),
                })),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("section identity from another document must fail closed")
            .into_call_tool_result()
            .expect("wrong-source result");
        assert_eq!(
            wrong_source
                .structured_content
                .as_ref()
                .expect("wrong-source failure")["code"],
            "not_found"
        );
        assert!(
            !wrong_source.content[0]
                .as_text()
                .expect("wrong-source failure text")
                .text
                .contains("Complete P02/I01")
        );

        let missing = service
            .document_read(
                Parameters(document_read_request(DocumentReadItemInput {
                    source: item.source,
                    locator: "00000000-0000-7000-8000-000000000099".into(),
                })),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("unknown section identity is not found")
            .into_call_tool_result()
            .expect("not-found result");
        assert_eq!(
            missing.structured_content.as_ref().expect("failure")["code"],
            "not_found"
        );
        assert!(
            !missing.content[0]
                .as_text()
                .expect("failure text")
                .text
                .contains("@@ ")
        );
        assert_eq!(
            service.store.event_count().await.expect("read event count"),
            event_count,
            "failed reads write no event"
        );
    }
}
