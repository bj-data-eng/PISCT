//! Acceptance journeys with no domain constructors, DTO serialization or hidden state reads.
//! All allocated identities, revisions, attempts and continuation guards come from responses.

mod raw_support;

use raw_support::{RawHost, assert_protocol_rejection, structured};
use serde_json::{Value, json};

fn discover(host: &mut RawHost) {
    let discovery = host.request("server/discover", json!({}));
    assert_eq!(
        discovery["result"]["supportedVersions"],
        json!(["2026-07-28"])
    );
    let before_catalog = host.metrics();
    let listing = host.request("tools/list", json!({}));
    host.metrics().since(before_catalog).report("catalog only");
    let tools = listing["result"]["tools"]
        .as_array()
        .expect("public catalog");
    assert_eq!(
        tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("name"))
            .collect::<Vec<_>>(),
        ["action", "inspect", "ledger", "plan", "purge", "repository"]
    );
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(
            tool["inputSchema"]["oneOf"]
                .as_array()
                .is_some_and(|variants| variants
                    .iter()
                    .all(|variant| variant["properties"]["op"]["const"].is_string())),
            "public op schema: {tool}"
        );
    }
}

/// Authored initial input, not synthesized by Rust domain fixture constructors.
fn project_fixture() -> Value {
    json!({
        "project":{"workspace":"raw-planning","project":"P07"},
        "guard":"absent",
        "plan":{
            "project":"P07",
            "entities":[
                {"path":"P07","git_scopes":[],"document":{
                    "title":"Response-driven coordinator acceptance",
                    "sections":[{"heading":"Objective","body":"Prove agents can navigate without reading implementation code.","children":[]}]
                }},
                {"path":"P07/I03","git_scopes":[],"document":{
                    "title":"Public protocol journey",
                    "sections":[{"heading":"Scope","body":"Review the named objective and leave repository effects external.","children":[]}]
                }}
            ],
            "dependencies":[],
            "references":[{"name":"objective","target":"P07","clause":"1"}],
            "lineage":[]
        }
    })
}

fn patch(project: &Value, epoch: &Value, draft: &Value, body: &str) -> Value {
    json!({"op":"patch_draft","request":{
        "project":project,"epoch":epoch,"draft":draft,
        "edits":[{"edit":"edit_document","value":{
            "path":project["project"],
            "edits":[{"operation":"replace_content","clause":"1","heading":"Objective","body":body}]
        }}]
    }})
}

fn current_project(host: &mut RawHost, project: &Value) -> Value {
    host.inspect("status", "planning", json!({"project":project}))
}

fn next_checkout(status: &Value) -> Value {
    status["entries"]["entries"]
        .as_array()
        .expect("action page")
        .iter()
        .find_map(|action| {
            (action["next"]["op"] == "checkout_role").then(|| action["next"].clone())
        })
        .expect("a copyable role checkout is offered")
}

fn accepted_review(role: &Value, epoch: &Value) -> Value {
    json!({"op":"submit_role","request":{
        "role":role,"epoch":epoch,
        "outcome":{"kind":"review","value":{"verdict":"accepted","findings":[]}}
    }})
}

fn return_role(host: &mut RawHost, address: &Value) -> Value {
    let context = host.inspect("read", "role", address.clone());
    host.success(
        "action",
        json!({"op":"return_role","request":{
            "role":address,"epoch":context["epoch"],"reason":"interrupted"
        }}),
    )
}

fn publish_current(host: &mut RawHost, project: &Value) -> Value {
    let status = current_project(host, project);
    host.success("plan", json!({"op":"publish_draft","request":{
        "project":status["snapshot"]["project"],"epoch":status["snapshot"]["epoch"],
        "draft":status["snapshot"]["draft"],"accepted":status["snapshot"]["accepted"],"supersedes":null
    }}))
}

fn purge_confirmation(context: &Value) -> Value {
    json!({"op":"confirm","request":{"kind":"planning","target":{
        "project":context["impact"]["project"],"target":context["impact"]["target"],
        "guard":context["impact"]["guard"]
    }}})
}

#[test]
fn raw_initial_basis_preparation_requires_external_facts_and_exact_returned_guards() {
    let directory = tempfile::tempdir().unwrap();
    let mut host = RawHost::start(&directory.path().join("setup.db"));
    let fixture = project_fixture();
    let project = fixture["project"].clone();
    host.success(
        "plan",
        json!({"op":"create_project_draft","request":fixture}),
    );
    let published = publish_current(&mut host, &project);
    let status = current_project(&mut host, &project);
    assert!(status["preparation"].is_null());
    let checked = host.success("action", next_checkout(&status));
    let context = host.read_link(checked["read"].clone(), "role");
    host.success(
        "action",
        accepted_review(&checked["role"], &context["epoch"]),
    );
    let preview = host.inspect(
        "preview",
        "confirmation",
        json!({"project":project,"candidate":published["candidate"]}),
    );
    host.success(
        "plan",
        json!({"op":"confirm_candidate","request":{
            "project":preview["project"], "epoch":preview["epoch"], "candidate":preview["candidate"]
        }}),
    );
    let status = current_project(&mut host, &project);
    let preparation = &status["preparation"];
    assert_eq!(preparation["project"], project);
    assert_eq!(preparation["epoch"], status["snapshot"]["epoch"]);
    assert_eq!(
        preparation["required_inputs"],
        json!([
            "check_policy",
            "toolchain",
            "configuration",
            "implementation_source"
        ])
    );
    assert!(
        preparation.get("op").is_none(),
        "incomplete preparation must not masquerade as a ready call"
    );
    assert!(
        preparation.get("check_policy").is_none(),
        "external policy is never invented by the host"
    );
    assert_eq!(
        preparation["source_inspection"],
        json!([]),
        "fixture has no repository scopes"
    );
    // These three values are explicit external fixture authority, not guessed
    // guards or identities reconstructed from implementation details.
    let request = json!({"op":"establish_lifecycle_basis","request":{
        "project":preparation["project"],"epoch":preparation["epoch"],"basis":{
            "check_policy":"fixture-review-policy", "toolchain":"fixture-toolchain",
            "configuration":"fixture-configuration", "implementation_source":preparation["implementation_source"],
            "finalization_source":null
        }
    }});
    assert_protocol_rejection(&host.call(
        "plan",
        json!({"op":"establish_lifecycle_basis","request":{
            "project":preparation["project"],"epoch":preparation["epoch"]
        }}),
    ));
    let established = host.success("plan", request.clone());
    assert_eq!(
        host.success("plan", request),
        established,
        "unchanged lost-ack retry"
    );
    let current = current_project(&mut host, &project);
    assert!(current["preparation"].is_null());
    assert!(
        current["entries"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|action| !action["blockers"]
                .as_array()
                .unwrap()
                .contains(&json!("missing_lifecycle_basis")))
    );
    host.close();
}

#[test]
fn raw_planning_review_and_cold_role_resume_are_response_driven() {
    let directory = tempfile::tempdir().expect("private state directory");
    let state = std::fs::canonicalize(directory.path())
        .expect("canonical directory")
        .join("state.db");
    let mut host = RawHost::start(&state);
    discover(&mut host);
    let authored = project_fixture();
    let created = host.success(
        "plan",
        json!({"op":"create_project_draft","request":authored}),
    );
    assert!(created["epoch"].is_number());
    assert!(created["draft"].is_number());
    let to_first_creation = host.metrics();
    assert_eq!(
        to_first_creation.calls, 3,
        "discovery, catalog and the first successful create require exactly three calls"
    );
    to_first_creation.report("first create success including discovery");
    // The manually authored project code is the only identity not allocated by a response.
    let initial = current_project(&mut host, &authored["project"]);
    let project = initial["snapshot"]["project"].clone();
    assert_eq!(
        initial["source"]["kind"], "empty",
        "draft-only work never masquerades as accepted planning"
    );
    assert!(
        initial["select"]["document"].is_null(),
        "the accepted document selector does not fall back to a draft"
    );
    assert!(
        initial["select"]["draft"].is_object(),
        "cold draft-only status offers an explicit copyable draft read"
    );
    let document = host.read_link(initial["select"]["draft"].clone(), "document");
    let draft_status = host.read_link(initial["select"]["draft_status"].clone(), "planning");
    assert_eq!(draft_status["source"]["kind"], "draft");
    assert_eq!(draft_status["entries"]["kind"], "children");
    assert_eq!(
        draft_status["entries"]["entries"]
            .as_array()
            .expect("draft children")
            .len(),
        1
    );
    assert_eq!(document["epoch"], initial["snapshot"]["epoch"]);
    assert_eq!(
        document["content"]["value"]["sections"][0]["heading"],
        "Objective"
    );

    let patched_body = "Use exact response guards, a readable review package, and explicit coordinator confirmation.";
    let edit = patch(
        &project,
        &document["epoch"],
        &document["draft"],
        patched_body,
    );
    let patched = host.success("plan", edit.clone());
    assert_ne!(patched["draft"], document["draft"]);

    // Obsolete wrappers fail before domain admission and do not consume an epoch.
    assert_protocol_rejection(&host.call(
        "plan",
        json!({"action":"patch_draft","input":edit["request"]}),
    ));
    assert_protocol_rejection(&host.call(
        "plan",
        json!({"op":"patch_draft","request":{"command":"patch_draft","request":edit["request"]}}),
    ));
    let unchanged = current_project(&mut host, &project);
    assert_eq!(unchanged["snapshot"]["epoch"], patched["epoch"]);

    let published = host.success("plan", json!({"op":"publish_draft","request":{
        "project":project,"epoch":unchanged["snapshot"]["epoch"],"draft":unchanged["snapshot"]["draft"],
        "accepted":unchanged["snapshot"]["accepted"],"supersedes":null
    }}));
    assert!(
        published.get("package").is_none(),
        "publication acknowledges; reviewers explicitly load evidence"
    );
    let package = host.read_link(published["read"].clone(), "candidate");
    assert!(
        package["package"].is_object(),
        "review evidence must not be encoded bytes"
    );
    assert_eq!(package["package"]["references"][0]["body"], patched_body);
    assert_eq!(
        package["package"]["documents"]
            .as_array()
            .expect("named documents")
            .len(),
        2
    );
    let status = current_project(&mut host, &project);
    let offered = next_checkout(&status);
    assert_eq!(offered["request"]["epoch"], status["snapshot"]["epoch"]);
    let checked = host.success("action", offered);
    assert!(
        checked.get("assignment").is_none(),
        "checkout must not echo the complete package"
    );
    let role_address = checked["role"].clone();
    let role = host.read_link(checked["read"].clone(), "role");
    assert_eq!(role["disposition"], "submit_or_return");
    assert_eq!(
        role["assignment"]["evidence"]["value"]["package"],
        package["package"]
    );
    assert_eq!(role["assignment"]["attempt"], role_address["attempt"]);

    // A coordinator can revise the mutable draft while the frozen reviewer remains live.
    let live_status = current_project(&mut host, &project);
    let later = host.success(
        "plan",
        patch(
            &project,
            &role["epoch"],
            &live_status["snapshot"]["draft"],
            "This later draft must not replace the frozen candidate evidence.",
        ),
    );
    let before_recovery = host.metrics();
    let stale = host.call("action", accepted_review(&role_address, &role["epoch"]));
    let failure = structured(&stale, true);
    // The immediately previous epoch is reserved for exact lost-ack retries.
    // That identity was consumed by the draft patch, not this role outcome, so
    // the unchanged core contract reports Conflict rather than older-epoch Stale.
    assert_eq!(failure["kind"], "conflict");
    assert_eq!(failure["domain"], "core");
    assert_eq!(
        failure["recovery"]["kind"], "inspect",
        "stale failure carries a source-owned read instruction"
    );
    let fresh = host.read_link(failure["recovery"]["request"].clone(), "role");
    assert_eq!(fresh["epoch"], later["epoch"]);
    assert_eq!(
        fresh["assignment"], role["assignment"],
        "refresh changes current guard, not frozen authority"
    );
    assert!(
        fresh["submission"].is_null(),
        "the conflicting request never submitted the review"
    );
    let recovery_cost = host.metrics().since(before_recovery);
    assert_eq!(
        recovery_cost.calls, 2,
        "one rejected stale-context write and one directed read recover the guard"
    );
    recovery_cost.report("stale-context recovery including conflicting write");

    let first_metrics = host.close();
    let mut resumed = RawHost::start(&state);
    let before_cold_resume = resumed.metrics();
    // No local DTO, cached checkout schema, derived attempt number or old epoch is needed.
    let cold_status = current_project(&mut resumed, &project);
    let cold_role = resumed.inspect("read", "role", role_address.clone());
    assert_eq!(cold_role["epoch"], cold_status["snapshot"]["epoch"]);
    assert_eq!(cold_role["assignment"], role["assignment"]);
    let cold_resume = resumed.metrics().since(before_cold_resume);
    assert_eq!(
        cold_resume.calls, 2,
        "a project address and workspace-qualified role address suffice after restart"
    );
    cold_resume.report("cold resume only");
    let returned = resumed.success(
        "action",
        accepted_review(&role_address, &cold_role["epoch"]),
    );
    assert_eq!(returned["disposition"]["kind"], "review");
    assert_eq!(returned["disposition"]["value"], "accepted");
    let unconfirmed = current_project(&mut resumed, &project);
    assert!(
        unconfirmed["snapshot"]["accepted"].is_null(),
        "review evidence never promotes planning"
    );
    let preview = resumed.inspect(
        "preview",
        "confirmation",
        json!({"project":project,"candidate":unconfirmed["snapshot"]["candidate"]}),
    );
    assert_eq!(preview["ready"], true);
    assert_eq!(preview["epoch"], returned["epoch"]);
    let confirmed = resumed.success(
        "plan",
        json!({"op":"confirm_candidate","request":{
            "project":preview["project"],"epoch":preview["epoch"],"candidate":preview["candidate"]
        }}),
    );
    let accepted = current_project(&mut resumed, &project);
    assert_eq!(accepted["snapshot"]["epoch"], confirmed["epoch"]);
    assert!(!accepted["snapshot"]["accepted"].is_null());
    let published_document = resumed.inspect("read", "document", json!({
        "project":project,"selection":{"kind":"published","path":package["package"]["documents"][0]["revision"]}
    }));
    assert_eq!(
        published_document["content"]["value"]["sections"][0]["body"],
        patched_body
    );

    let children = resumed.read_link(accepted["select"]["children"].clone(), "planning");
    let published_child_request = children["entries"]["entries"][0]["read"].clone();
    assert_eq!(
        published_child_request["request"]["selector"]["target"]["selection"]["kind"],
        "published"
    );
    assert!(
        published_child_request["request"]["selector"]["target"]["epoch"].is_null(),
        "an immutable document locator must not acquire a mutable project guard"
    );
    let child_before = resumed.read_link(published_child_request.clone(), "document");
    let (draft_epoch, draft_revision) = if accepted["snapshot"]["draft"].is_null() {
        let started = resumed.success(
            "plan",
            json!({"op":"start_draft","request":{
                "project":accepted["snapshot"]["project"],"epoch":accepted["snapshot"]["epoch"],
                "accepted":accepted["snapshot"]["accepted"]
            }}),
        );
        (started["epoch"].clone(), started["draft"].clone())
    } else {
        (
            accepted["snapshot"]["epoch"].clone(),
            accepted["snapshot"]["draft"].clone(),
        )
    };
    let unrelated_edit = resumed.success(
        "plan",
        patch(
            &project,
            &draft_epoch,
            &draft_revision,
            "A later project draft does not invalidate an immutable initiative read.",
        ),
    );
    let child_after = resumed.read_link(published_child_request, "document");
    assert_eq!(child_after["epoch"], unrelated_edit["epoch"]);
    assert_eq!(child_after["revision"], child_before["revision"]);
    assert_eq!(
        child_after["content"], child_before["content"],
        "an exact published child link remains usable across an unrelated draft change"
    );
    let terminal = resumed.inspect("read", "role", role_address);
    assert_eq!(terminal["disposition"], "terminal");
    let metrics = first_metrics + resumed.close();
    eprintln!(
        "raw planning journey: calls={} request_bytes={} response_bytes={}",
        metrics.calls, metrics.request_bytes, metrics.response_bytes
    );
    assert!(
        metrics.calls <= 40,
        "bounded successful journey, no probing loop: {metrics:?}"
    );
}

fn parity_definition() -> Value {
    json!({"title":"Widget lifecycle parity inventory","schema":[
        {"key":"case","label":"Observed case","column_type":{"kind":"text"},"required":true},
        {"key":"detail","label":"Evidence summary","column_type":{"kind":"text"},"required":true},
        {"key":"expected","label":"Expected behavior observed","column_type":{"kind":"boolean"},"required":true},
        {"key":"priority","label":"Priority","column_type":{"kind":"integer"},"required":true},
        {"key":"source","label":"External evidence reference","column_type":{"kind":"reference"},"required":true},
        {"key":"status","label":"Remediation status","column_type":{"kind":"choice","options":["open","investigating","closed"]},"required":true}
    ]})
}

fn parity_row(index: usize) -> Value {
    let behaviors = [
        "keyboard navigation",
        "nested layout clipping",
        "focus restoration",
        "selection persistence",
        "parent ownership",
        "pixel rounding",
        "scroll anchoring",
    ];
    let behavior = behaviors[index % behaviors.len()];
    json!([
        {"key":"case","value":{"kind":"text","value":format!("Fixture {index:03}: {behavior} under repeated attachment")}},
        {"key":"detail","value":{"kind":"text","value":format!("Compared reference widget output with local frame {index}; preserve the first divergent observation and mark remediation only after a focused retest.")}},
        {"key":"expected","value":{"kind":"boolean","value":index.is_multiple_of(2)}},
        {"key":"priority","value":{"kind":"integer","value":(index % 5) as i64}},
        {"key":"source","value":{"kind":"reference","value":format!("parity/widget_cases.rs#case-{index:03}")}},
        {"key":"status","value":{"kind":"choice","value":(["open","investigating","closed"][index % 3])}}
    ])
}

fn progress_count(progress: &Value, column: &str, kind: &str, value: Value) -> u64 {
    progress
        .as_array()
        .expect("progress rows")
        .iter()
        .find(|entry| {
            entry["column"] == column
                && entry["value"]["kind"] == kind
                && entry["value"]["value"] == value
        })
        .expect("derived count exists")["count"]
        .as_u64()
        .expect("count")
}

#[test]
fn raw_388_row_ledger_batch_paging_updates_and_progress_need_only_response_identities() {
    let directory = tempfile::tempdir().expect("private state directory");
    let state = std::fs::canonicalize(directory.path())
        .expect("canonical directory")
        .join("state.db");
    let mut host = RawHost::start(&state);
    discover(&mut host);
    let directory = host.success("inspect", json!({"op":"status","request":{"selector":{"kind":"workspace","target":{"workspace":"raw-ledger","collection":"ledgers"}}}}));
    assert_eq!(directory["kind"], "ledgers");
    let created = host.success("ledger", json!({"op":"create","request":{"guard":directory["value"]["guard"],"definition":parity_definition()}}));
    let authored_rows = (0..388).map(parity_row).collect::<Vec<_>>();
    let mutations = authored_rows
        .iter()
        .map(|row| json!({"operation":"create","row":row}))
        .collect::<Vec<_>>();
    let before_batch = host.metrics();
    let applied = host.success("ledger", json!({"op":"apply_batch","request":{
        "guard":created["guard"],"ledger":created["ledger"],"definition":null,"mutations":mutations
    }}));
    let batch_response_bytes = host.metrics().response_bytes - before_batch.response_bytes;
    assert_eq!(
        applied["defects"]
            .as_array()
            .expect("allocated identities")
            .len(),
        authored_rows.len()
    );
    assert!(
        applied.get("rows").is_none(),
        "batch acknowledgement does not repeat row payloads"
    );
    let ledger_path = applied["ledger"]["path"].clone();
    let summary = host.inspect("status", "ledger", ledger_path.clone());
    assert_eq!(summary["rows"], 388);
    assert_eq!(summary["guard"], applied["guard"]);
    assert_eq!(
        progress_count(&summary["progress"], "expected", "boolean", json!(true)),
        194
    );
    assert_eq!(
        progress_count(&summary["progress"], "status", "choice", json!("open")),
        130
    );
    assert_eq!(
        progress_count(
            &summary["progress"],
            "status",
            "choice",
            json!("investigating")
        ),
        129
    );
    assert_eq!(
        progress_count(&summary["progress"], "status", "choice", json!("closed")),
        129
    );

    let mut continuation = json!({"op":"read","request":{"selector":{"kind":"ledger_rows","target":{"ledger":ledger_path,"limit":64}},"budget_bytes":65536}});
    let mut first_continuation = Value::Null;
    let mut all_rows = Vec::new();
    let mut pages = 0;
    loop {
        let before = host.metrics().response_bytes;
        let page = host.read_link(continuation, "ledger_rows");
        assert!(
            host.metrics().response_bytes - before <= 65536,
            "the complete encoded response respects its budget"
        );
        pages += 1;
        assert_eq!(page["guard"], applied["guard"]);
        assert_eq!(page["ledger"], applied["ledger"]);
        assert_eq!(page["definition"], parity_definition());
        let rows = page["rows"].as_array().expect("row page");
        assert!(rows.len() <= 64);
        all_rows.extend(rows.iter().cloned());
        if pages == 1 {
            first_continuation = page["next"].clone();
        }
        continuation = page["next"].clone();
        if continuation.is_null() {
            break;
        }
        assert!(pages <= 7, "continuation must progress");
    }
    assert_eq!(pages, 7);
    assert_eq!(all_rows.len(), authored_rows.len());
    for (index, (observed, authored)) in all_rows.iter().zip(&authored_rows).enumerate() {
        assert_eq!(&observed["row"], authored);
        assert_eq!(
            observed["revision"], applied["defects"][index],
            "D order follows source-owned allocation order"
        );
    }

    let mut replacement = all_rows[0]["row"].clone();
    let cells = replacement.as_array_mut().expect("cells");
    cells
        .iter_mut()
        .find(|cell| cell["key"] == "expected")
        .expect("expected cell")["value"]["value"] = false.into();
    cells
        .iter_mut()
        .find(|cell| cell["key"] == "status")
        .expect("status cell")["value"]["value"] = "closed".into();
    let updated = host.success(
        "ledger",
        json!({"op":"apply_batch","request":{
            "guard":summary["guard"],"ledger":summary["ledger"],"definition":null,
            "mutations":[{"operation":"replace","target":all_rows[0]["revision"],"row":replacement}]
        }}),
    );
    assert_ne!(updated["defects"][0], all_rows[0]["revision"]);
    let stale_page = host.call("inspect", first_continuation);
    assert_eq!(structured(&stale_page, true)["kind"], "stale");
    let current = host.inspect("status", "ledger", ledger_path.clone());
    assert_eq!(
        progress_count(&current["progress"], "expected", "boolean", json!(true)),
        193
    );
    assert_eq!(
        progress_count(&current["progress"], "status", "choice", json!("open")),
        129
    );
    assert_eq!(
        progress_count(&current["progress"], "status", "choice", json!("closed")),
        130
    );
    let exact = &updated["defects"][0];
    let row = host.inspect(
        "read",
        "defect",
        json!({"path":exact["path"],"revision":exact["revision"]}),
    );
    assert_eq!(row["row"], replacement);

    let first_metrics = host.close();
    let mut reopened = RawHost::start(&state);
    let restarted = reopened.inspect("status", "ledger", ledger_path);
    assert_eq!(
        restarted, current,
        "restart rederives exact progress from persisted rows"
    );
    let metrics = first_metrics + reopened.close();
    eprintln!(
        "raw 388-row journey: calls={} request_bytes={} response_bytes={} batch_ack_bytes={batch_response_bytes}",
        metrics.calls, metrics.request_bytes, metrics.response_bytes
    );
    assert!(
        metrics.calls <= 24,
        "one batch, bounded pages, no per-row authoring calls: {metrics:?}"
    );
    assert!(
        batch_response_bytes
            < serde_json::to_vec(&authored_rows)
                .expect("raw authored rows")
                .len()
    );
}

#[test]
fn raw_workspace_qualified_roles_and_purge_recovery_remain_unambiguous() {
    let directory = tempfile::tempdir().expect("private state directory");
    let state = std::fs::canonicalize(directory.path())
        .expect("canonical directory")
        .join("state.db");
    let mut host = RawHost::start(&state);
    discover(&mut host);
    let mut first_fixture = project_fixture();
    first_fixture["project"]["workspace"] = "raw-owner-a".into();
    let mut second_fixture = project_fixture();
    second_fixture["project"]["workspace"] = "raw-owner-b".into();
    host.success(
        "plan",
        json!({"op":"create_project_draft","request":first_fixture}),
    );
    host.success(
        "plan",
        json!({"op":"create_project_draft","request":second_fixture}),
    );
    let first_publication = publish_current(&mut host, &first_fixture["project"]);
    let second_publication = publish_current(&mut host, &second_fixture["project"]);
    let first_project = first_publication["project"].clone();
    let second_project = second_publication["project"].clone();
    let first_status = current_project(&mut host, &first_project);
    let second_status = current_project(&mut host, &second_project);
    let first = host.success("action", next_checkout(&first_status));
    let second = host.success("action", next_checkout(&second_status));
    assert_eq!(
        first["role"]["attempt"], second["role"]["attempt"],
        "the same local R path is legitimate in independent workspaces"
    );
    assert_ne!(first["role"]["workspace"], second["role"]["workspace"]);
    let first_context = host.read_link(first["read"].clone(), "role");
    let second_context = host.read_link(second["read"].clone(), "role");
    assert_eq!(first_context["project"], first_project);
    assert_eq!(second_context["project"], second_project);

    let preview_target =
        json!({"project":first_project,"target":first_project["project"],"limit":1});
    let live_preview = host.inspect("preview", "planning_purge", preview_target.clone());
    let owners = live_preview["owners"]["live_owners"]
        .as_array()
        .expect("workspace-local owners");
    assert_eq!(
        owners.len(),
        1,
        "another workspace's identical attempt is not a local owner"
    );
    let execution = host.inspect(
        "read",
        "execution",
        json!({"reference":owners[0]["execution"]}),
    );
    assert_eq!(
        execution["role"]["assignment"]["attempt"],
        first["role"]["attempt"]
    );
    assert_eq!(execution["role"]["project"], first_project);
    assert_eq!(
        live_preview["guard"]["purge"],
        live_preview["impact"]["guard"]
    );
    let stale_continuation = live_preview["next"].clone();
    assert!(
        stale_continuation.is_object(),
        "the one-entry preview supplies its own complete continuation request"
    );
    let blocked = host.call("purge", purge_confirmation(&live_preview));
    let failure = structured(&blocked, true);
    assert_eq!(failure["kind"], "conflict");
    assert_eq!(failure["recovery"]["kind"], "inspect");
    let explained = host.read_link(failure["recovery"]["request"].clone(), "planning_purge");
    assert_eq!(explained["owners"], live_preview["owners"]);

    return_role(&mut host, &first["role"]);
    let next_status = current_project(&mut host, &first_project);
    let retry = host.success("action", next_checkout(&next_status));
    assert_ne!(retry["role"]["attempt"], first["role"]["attempt"]);
    assert!(
        retry["role"]["attempt"]
            .as_str()
            .expect("canonical role path")
            .ends_with("/R02"),
        "we assert, but never construct, the source-owned next attempt"
    );
    let stale_page = host.call("inspect", stale_continuation);
    assert_eq!(structured(&stale_page, true)["kind"], "stale");
    return_role(&mut host, &retry["role"]);
    let quiescent = host.inspect("preview", "planning_purge", preview_target);
    assert!(
        quiescent["owners"]["live_owners"]
            .as_array()
            .expect("owners")
            .is_empty()
    );
    let confirmation = purge_confirmation(&quiescent);
    let purged = host.success("purge", confirmation.clone());
    assert_eq!(purged["kind"], "planning");
    assert!(
        purged["value"]["project_epoch"].is_null(),
        "whole-project purge releases its code"
    );
    let first_metrics = host.close();

    let mut restarted = RawHost::start(&state);
    assert_eq!(
        restarted.success("purge", confirmation.clone()),
        purged,
        "an unchanged lost-ack retry recovers the exact result after restart"
    );
    let unaffected = restarted.inspect("read", "role", second["role"].clone());
    assert_eq!(unaffected["assignment"], second_context["assignment"]);
    assert_eq!(unaffected["disposition"], "submit_or_return");
    return_role(&mut restarted, &second["role"]);
    // Reuse is an authored choice; its identity comes from the committed purge acknowledgement.
    first_fixture["project"] = purged["value"]["project"].clone();
    restarted.success(
        "plan",
        json!({"op":"create_project_draft","request":first_fixture}),
    );
    let reused = publish_current(&mut restarted, &purged["value"]["project"]);
    assert_eq!(
        reused["candidate"], first_publication["candidate"],
        "semantic purge reopens the path at V01"
    );
    let stale = restarted.call("purge", confirmation);
    assert_eq!(
        structured(&stale, true)["kind"],
        "stale",
        "later authority cannot be removed by replaying an old purge"
    );
    let metrics = first_metrics + restarted.close();
    eprintln!(
        "raw role/purge journey: calls={} request_bytes={} response_bytes={}",
        metrics.calls, metrics.request_bytes, metrics.response_bytes
    );
    assert!(
        metrics.calls <= 45,
        "the journey has no state-probing loop: {metrics:?}"
    );
}

#[test]
fn raw_escaped_payloads_use_exact_reads_without_budgeting_mutation_acknowledgements() {
    const PAGE_BUDGET: usize = 8192;
    let directory = tempfile::tempdir().expect("private state directory");
    let state = std::fs::canonicalize(directory.path())
        .expect("canonical directory")
        .join("state.db");
    let mut host = RawHost::start(&state);
    discover(&mut host);
    let directory = host.success(
        "inspect",
        json!({"op":"status","request":{"selector":{
            "kind":"workspace","target":{"workspace":"raw-payload-budget","collection":"ledgers"}
        }}}),
    );
    let created = host.success("ledger", json!({"op":"create","request":{
        "guard":directory["value"]["guard"],
        "definition":{"title":"Escaped payload boundaries","schema":[{
            "key":"detail","label":"Exact evidence text","column_type":{"kind":"text"},"required":true
        }]}
    }}));
    let ledger_path = created["ledger"]["path"].clone();
    let impossible_page = host.call(
        "inspect",
        json!({"op":"status","request":{
            "selector":{"kind":"ledger","target":ledger_path},"budget_bytes":1
        }}),
    );
    assert_eq!(
        structured(&impossible_page, true)["kind"],
        "resource_limit",
        "metadata cannot silently overrun an impossible navigation budget"
    );

    let escaped =
        r#"Repeated "quoted" evidence at C:\fixture\layout; preserve café and 🦀 exactly. "#
            .repeat(512);
    assert!(
        serde_json::to_vec(&escaped)
            .expect("escaped JSON string")
            .len()
            > escaped.len()
    );
    let mutations = (0..1024).map(|index| {
        let text = if index == 0 { escaped.clone() } else { format!("Short unchanged evidence for case {index:04}.") };
        json!({"operation":"create","row":[{"key":"detail","value":{"kind":"text","value":text}}]})
    }).collect::<Vec<_>>();
    let before_batch = host.metrics().response_bytes;
    let applied = host.success("ledger", json!({"op":"apply_batch","request":{
        "guard":created["guard"],"ledger":created["ledger"],"definition":null,"mutations":mutations
    }}));
    let acknowledgement_bytes = host.metrics().response_bytes - before_batch;
    assert_eq!(
        applied["defects"]
            .as_array()
            .expect("all acknowledged row identities")
            .len(),
        1024
    );
    assert!(
        acknowledgement_bytes > 65536,
        "a valid maximum-batch acknowledgement is not trimmed or rejected by the default navigation cap"
    );
    assert!(
        applied.get("rows").is_none(),
        "large mutation output still does not echo any row body"
    );

    let before_page = host.metrics().response_bytes;
    let page = host.read_link(
        json!({"op":"read","request":{
            "selector":{"kind":"ledger_rows","target":{"ledger":ledger_path,"limit":1}},
            "budget_bytes":PAGE_BUDGET
        }}),
        "ledger_rows",
    );
    let page_bytes = host.metrics().response_bytes - before_page;
    assert!(
        page_bytes <= PAGE_BUDGET,
        "escaped text is accounted by encoded bytes, not character count"
    );
    let rows = page["rows"].as_array().expect("bounded row references");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].as_object().expect("oversized row marker").len(), 1);
    let mut exact_request = rows[0]["deferred"].clone();
    assert_eq!(exact_request["op"], "read");
    assert_eq!(exact_request["request"]["selector"]["kind"], "defect");
    // Change only the presentation budget, never the source-owned exact locator.
    exact_request["request"]["budget_bytes"] = 1.into();
    let before_exact = host.metrics().response_bytes;
    let exact = host.read_link(exact_request, "defect");
    let exact_bytes = host.metrics().response_bytes - before_exact;
    assert!(
        exact_bytes > PAGE_BUDGET,
        "an explicit exact read is deliberately outside navigation caps"
    );
    assert_eq!(exact["revision"], applied["defects"][0]);
    assert_eq!(
        exact["row"][0]["value"]["value"], escaped,
        "no escaping, clipping, or lossy normalization is permitted"
    );

    let before_next = host.metrics().response_bytes;
    let next = host.read_link(page["next"].clone(), "ledger_rows");
    assert!(host.metrics().response_bytes - before_next <= PAGE_BUDGET);
    assert_eq!(
        next["rows"][0]["revision"], applied["defects"][1],
        "a deferred row consumes exactly its own page position"
    );
    assert_eq!(next["guard"], applied["guard"]);
    let status = host.inspect("status", "ledger", ledger_path);
    assert_eq!(status["rows"], 1024);
    let metrics = host.close();
    eprintln!(
        "raw payload-boundary journey: calls={} request_bytes={} response_bytes={} acknowledgement_bytes={acknowledgement_bytes} page_bytes={page_bytes} exact_bytes={exact_bytes}",
        metrics.calls, metrics.request_bytes, metrics.response_bytes
    );
    assert!(
        metrics.calls <= 12,
        "one maximum batch and explicit bounded/exact reads: {metrics:?}"
    );
}
