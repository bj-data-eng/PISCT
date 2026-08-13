use super::support::*;
use super::*;
use tokio::io::{AsyncBufReadExt as _, BufReader};

async fn raw_status_calls(
    service: CoordinationService,
    repository: &std::path::Path,
    arguments: &[&str],
) -> Vec<serde_json::Value> {
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (server_read, server_write) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let running = service
            .serve((server_read, server_write))
            .await
            .map_err(|error| error.to_string())?;
        running
            .waiting()
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    });

    let metadata = serde_json::to_string(caller_metadata(repository).meta())
        .expect("status request metadata JSON");
    let (client_read, mut client_write) = tokio::io::split(client);
    let mut client_read = BufReader::new(client_read);
    let mut responses = Vec::new();
    for (index, arguments) in arguments.iter().enumerate() {
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"coordinator_status","arguments":{},"_meta":{}}}}}"#,
            index + 1,
            arguments,
            metadata
        );
        client_write
            .write_all(request.as_bytes())
            .await
            .expect("write raw status request");
        client_write
            .write_all(b"\n")
            .await
            .expect("terminate raw status request");

        let mut line = String::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            client_read.read_line(&mut line),
        )
        .await
        .expect("raw status response deadline")
        .expect("read raw status response");
        assert!(!line.is_empty(), "server closed before status response");
        responses.push(serde_json::from_str(&line).expect("raw status response JSON"));
    }
    drop(client_write);
    drop(client_read);
    server
        .await
        .expect("raw status server join")
        .expect("raw status server");
    responses
}

#[test]
fn coordinator_status_schema_is_one_closed_concern_union() {
    verify_coordinator_status_schema_is_one_closed_concern_union();
}

pub(crate) fn verify_coordinator_status_schema_is_one_closed_concern_union() {
    let help = CoordinationService::describe_tool(ToolName::CoordinatorStatus)
        .expect("coordinator_status descriptor");
    let schema = serde_json::Value::Object(help.tool().input_schema.as_ref().clone());
    let encoded = serde_json::to_string(&schema).expect("status schema JSON");
    for concern in ["workspace", "scope", "review_records", "recovery"] {
        assert!(encoded.contains(concern), "missing concern {concern}");
    }
    assert!(!encoded.contains("review_page"));
    assert!(help.tool().output_schema.is_none());
}

#[test]
fn coordinator_status_rejects_obsolete_and_mixed_requests() {
    verify_coordinator_status_rejects_obsolete_and_mixed_requests();
}

pub(crate) fn verify_coordinator_status_rejects_obsolete_and_mixed_requests() {
    for invalid in [
        serde_json::json!({}),
        serde_json::json!({"path": "P01", "format": "json"}),
        serde_json::json!({"concern": "workspace", "path": "P01"}),
        serde_json::json!({"concern": "scope", "path": "P01", "page": null}),
        serde_json::json!({"concern": "review_records", "path": "P01", "page": null}),
        serde_json::json!({"concern": "recovery", "path": "P01", "page": null}),
    ] {
        assert!(serde_json::from_value::<StatusRequest>(invalid).is_err());
    }
    for duplicate in [
        r#"{"concern":"workspace","concern":"workspace"}"#,
        r#"{"concern":"review_records","path":"P01","page":{"review_cursor":null,"finding_after":null,"evidence_after":null,"limit":1,"limit":1}}"#,
    ] {
        assert!(serde_json::from_str::<StatusRequest>(duplicate).is_err());
    }
    for partial in [
        serde_json::json!({
            "concern": "review_records", "path": "P01",
            "page": {"review_cursor": null, "finding_after": null, "limit": 1}
        }),
        serde_json::json!({
            "concern": "recovery", "path": "P01",
            "page": {"recovery_cursor": null, "limit": 1}
        }),
    ] {
        assert!(serde_json::from_value::<StatusRequest>(partial).is_err());
    }
}

#[tokio::test]
async fn coordinator_status_raw_invalid_inputs_are_structured_and_side_effect_free() {
    verify_raw_status_invalid_inputs_are_structured_and_side_effect_free().await;
}

pub(crate) async fn verify_raw_status_invalid_inputs_are_structured_and_side_effect_free() {
    let (repository, service, _, project) =
        submit_project_fixture(include_bytes!("../../../.surgeist/checks.json")).await;
    let events_before = service.store.event_count().await.expect("event count");
    let project = project.to_string();
    let cases = [
        "null".to_owned(),
        r#"{"concern":"scope"}"#.to_owned(),
        r#"{"concern":"workspace","unknown":false}"#.to_owned(),
        "[]".to_owned(),
        r#"{"concern":7}"#.to_owned(),
        r#"{"concern":"scope","path":false}"#.to_owned(),
        r#"{"concern":"workspace","concern":"scope","path":"P02"}"#.to_owned(),
        format!(
            r#"{{"concern":"review_records","path":"{project}","page":{{"review_cursor":null,"finding_after":null,"evidence_after":null,"limit":1,"limit":2}}}}"#
        ),
        format!(
            r#"{{"concern":"recovery","path":"{project}","page":{{"recovery_cursor":9223372036854775808,"after":null,"limit":1}}}}"#
        ),
    ];
    let case_refs = cases.iter().map(String::as_str).collect::<Vec<_>>();
    let responses =
        raw_status_calls(service.clone(), &repository.canonical_path(), &case_refs).await;

    for response in responses {
        let result = &response["result"];
        assert_eq!(result["resultType"], "complete", "{response}");
        assert_eq!(result["isError"], true, "{response}");
        assert_eq!(result["content"], serde_json::json!([]), "{response}");
        assert_eq!(
            result["structuredContent"]["code"], "invalid_input",
            "{response}"
        );
        assert_eq!(
            result["structuredContent"]["retryable"], false,
            "{response}"
        );
        assert!(
            result["structuredContent"]["message"].is_string(),
            "{response}"
        );
        assert!(
            result["structuredContent"].get("items").is_none()
                && result["structuredContent"].get("rows").is_none(),
            "invalid status input returned status rows: {response}"
        );
    }
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        events_before,
        "invalid raw status calls must not write the ledger"
    );
}

pub(crate) async fn verify_coordinator_status_rejects_oversized_request_before_authority() {
    let service = provenance_bound_test_service().await;
    let request = serde_json::from_value::<StatusRequest>(serde_json::json!({
        "concern": "scope",
        "path": "P".repeat(1_048_577)
    }))
    .expect("typed oversized status request");
    let failure = service
        .coordinator_status(
            Parameters(request),
            caller_metadata(std::path::Path::new(".")),
        )
        .await
        .expect_err("oversized request must fail before authority resolution");
    let failure = tool_failure_json(failure);
    assert_eq!(failure["code"], "request_too_large");
    assert_eq!(failure["retryable"], false);
    assert!(failure.get("recovery").is_none());
}

#[tokio::test]
async fn coordinator_status_rejects_recovery_cursor_overflow_without_rows_or_writes() {
    verify_coordinator_status_rejects_recovery_cursor_overflow_without_rows_or_writes().await;
}

pub(crate) async fn verify_coordinator_status_rejects_recovery_cursor_overflow_without_rows_or_writes()
 {
    let (repository, service, _, project) =
        submit_project_fixture(include_bytes!("../../../.surgeist/checks.json")).await;
    let events_before = service.store.event_count().await.expect("event count");
    let overflow = u64::try_from(i64::MAX).expect("public integer bound") + 1;

    for (field, recovery_cursor, after) in
        [("recovery_cursor", overflow, 0), ("after", 0, overflow)]
    {
        let request = serde_json::from_value::<StatusRequest>(serde_json::json!({
            "concern": "recovery",
            "path": project.to_string(),
            "page": {
                "recovery_cursor": recovery_cursor,
                "after": after,
                "limit": 1
            }
        }))
        .expect("typed overflowing recovery request reaches public normalization");
        let failure = service
            .coordinator_status(
                Parameters(request),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("overflowing recovery cursor must be invalid input");
        let failure = tool_failure_json(failure);
        assert_eq!(failure["code"], "invalid_input");
        assert_eq!(failure["retryable"], false);
        assert!(
            failure["message"]
                .as_str()
                .expect("failure message")
                .contains(field),
            "failure must identify the overflowing field: {failure}"
        );
        assert!(
            failure.get("items").is_none(),
            "failure leaked recovery rows"
        );
    }

    assert_eq!(
        service.store.event_count().await.expect("event count"),
        events_before,
        "overflowing recovery reads must not write the ledger"
    );
}
