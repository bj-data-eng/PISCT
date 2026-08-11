use super::support::*;
use super::*;

use crate::coordination::role::{
    DocumentSearchArchivedInput, DocumentSearchBasisInput, DocumentSearchFieldInput,
    DocumentSearchInput, DocumentSearchQueryInput, SectionKindInput,
};

async fn continuation_fixture() -> (SubmitRepository, CoordinationService, DocumentSearchInput) {
    let (repository, service, _, _) =
        submit_project_fixture(include_bytes!("../../../.surgeist/checks.json")).await;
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
