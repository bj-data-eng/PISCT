//! Independent JSON contracts for compact completion and exact frozen evidence.

#[allow(
    dead_code,
    reason = "the shared raw client also serves larger journeys"
)]
mod raw_support;

use raw_support::{RawHost, assert_protocol_rejection, structured};
use serde_json::{Value, json};

fn create_review(host: &mut RawHost, workspace: &str) -> (Value, Value, Value) {
    let project = json!({"workspace":workspace,"project":"P01"});
    let created = host.success("plan", json!({"op":"create_project_draft","request":{
        "project":project,"guard":"absent","plan":{
            "project":"P01","entities":[{"path":"P01","git_scopes":[],"document":{
                "title":"Frozen review evidence","sections":[{
                    "heading":"Objective","body":"The originally reviewed objective.","children":[]
                }]
            }}],"dependencies":[],"references":[],"lineage":[]
        }
    }}));
    let published = host.success(
        "plan",
        json!({"op":"publish_draft","request":{
            "project":project,"epoch":created["epoch"],"draft":created["draft"],
            "accepted":null,"supersedes":null
        }}),
    );
    let checked = checkout_review(host, &project);
    (project, published, checked)
}

fn status(host: &mut RawHost, project: &Value) -> Value {
    host.inspect("status", "planning", json!({"project":project}))
}

fn checkout_review(host: &mut RawHost, project: &Value) -> Value {
    let current = status(host, project);
    let request = current["entries"]["entries"]
        .as_array()
        .expect("current action entries")
        .iter()
        .find_map(|entry| (entry["next"]["op"] == "checkout_role").then(|| entry["next"].clone()))
        .expect("response offers the exact next review attempt");
    host.success("action", request)
}

fn return_review(host: &mut RawHost, address: &Value, reason: &str) {
    let context = host.inspect("read", "role", address.clone());
    host.success(
        "action",
        json!({"op":"return_role","request":{
            "role":address,"epoch":context["epoch"],"reason":reason
        }}),
    );
}

fn accept_review(host: &mut RawHost, address: &Value) {
    let context = host.inspect("read", "role", address.clone());
    host.success(
        "action",
        json!({"op":"submit_role","request":{
            "role":address,"epoch":context["epoch"],
            "outcome":{"kind":"review","value":{"verdict":"accepted","findings":[]}}
        }}),
    );
}

fn confirm(host: &mut RawHost, project: &Value, candidate: &Value) {
    let preview = host.inspect(
        "preview",
        "confirmation",
        json!({
            "project":project,"candidate":candidate
        }),
    );
    host.success(
        "plan",
        json!({"op":"confirm_candidate","request":{
            "project":project,"candidate":candidate,"epoch":preview["epoch"]
        }}),
    );
}

fn assert_evidence_link(context: &Value, address: &Value) -> Value {
    let link = context["evidence_read"].clone();
    assert_eq!(
        link["op"], "read",
        "terminal completion has an exact evidence read"
    );
    assert_eq!(link["request"]["selector"]["kind"], "role_evidence");
    let target = &link["request"]["selector"]["target"];
    assert_eq!(target["workspace"], address["workspace"]);
    assert_eq!(target["attempt"], address["attempt"]);
    assert_eq!(target["epoch"], context["epoch"]);
    link
}

#[test]
fn role_evidence_is_a_closed_workspace_qualified_read_in_schema_and_protocol() {
    let directory = tempfile::tempdir().unwrap();
    let mut host = RawHost::start(&directory.path().join("schema.db"));
    let request = json!({"op":"read","request":{"selector":{
        "kind":"role_evidence","target":{"workspace":"missing","attempt":"P01/V01/R01"}
    }}});
    let response = host.call("inspect", request.clone());
    assert!(
        response.get("error").is_none(),
        "the exact evidence selector must reach domain admission: {response}"
    );
    assert_eq!(structured(&response, true)["kind"], "not_found");
    let _: pisct_host::inspection::Request = serde_json::from_value(request.clone())
        .expect("the public read-only client accepts the same selector");

    let mut missing_workspace = request.clone();
    missing_workspace["request"]["selector"]["target"]
        .as_object_mut()
        .unwrap()
        .remove("workspace");
    assert_protocol_rejection(&host.call("inspect", missing_workspace));
    let mut unknown = request;
    unknown["request"]["selector"]["target"]["unexpected"] = true.into();
    assert_protocol_rejection(&host.call("inspect", unknown));

    let listing = host.request("tools/list", json!({}));
    let inspect = listing["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "inspect")
        .unwrap();
    assert!(
        inspect["inputSchema"]["$defs"]["Read"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .any(|branch| branch["properties"]["kind"]["const"] == "role_evidence")
    );
    host.close();
}

#[test]
fn absent_and_returned_submissions_offer_evidence_only_after_completion() {
    let directory = tempfile::tempdir().unwrap();
    let mut host = RawHost::start(&directory.path().join("returned.db"));
    let (_, _, checked) = create_review(&mut host, "returned-review");
    let address = &checked["role"];
    let live = host.read_link(checked["read"].clone(), "role");
    assert_eq!(live.get("submission"), Some(&Value::Null));
    assert_eq!(
        live.get("evidence_read"),
        Some(&Value::Null),
        "unsubmitted roles expose a nullable completion-evidence link"
    );
    let explicit_live = host.inspect("read", "role_evidence", address.clone());
    assert_eq!(explicit_live["assignment"], live["assignment"]);
    assert_eq!(explicit_live.get("submission"), Some(&Value::Null));

    return_review(&mut host, address, "interrupted");
    let terminal = host.inspect("read", "role", address.clone());
    assert_eq!(
        terminal["submission"],
        json!({"returned":{
            "attempt":address["attempt"],"reason":"interrupted"
        }})
    );
    let evidence = host.read_link(assert_evidence_link(&terminal, address), "role_evidence");
    assert_eq!(evidence["assignment"], live["assignment"]);
    assert_eq!(evidence["submission"], terminal["submission"]);
    let execution = host.inspect(
        "read",
        "execution",
        json!({"reference":{
            "project":terminal["project"],"opened_at":checked["epoch"]
        }}),
    );
    assert_eq!(execution["role"]["submission"], terminal["submission"]);
    assert_evidence_link(&execution["role"], address);
    let _: pisct_host::inspection::Response = serde_json::from_value(json!({
        "op":"read","value":{"kind":"role_evidence","value":evidence}
    }))
    .expect("exact evidence also decodes through the public received client");
    host.close();
}

#[test]
fn exact_evidence_keeps_workspace_identity_and_frozen_review_package_after_restart() {
    let directory = tempfile::tempdir().unwrap();
    let state = directory.path().join("frozen.db");
    let mut host = RawHost::start(&state);
    let (first_project, _, first) = create_review(&mut host, "first-evidence");
    let (_, _, second) = create_review(&mut host, "second-evidence");
    assert_eq!(first["role"]["attempt"], second["role"]["attempt"]);
    let frozen = host.read_link(first["read"].clone(), "role");
    let current = status(&mut host, &first_project);
    host.success(
        "plan",
        json!({"op":"patch_draft","request":{
            "project":first_project,"epoch":current["snapshot"]["epoch"],
            "draft":current["snapshot"]["draft"],"edits":[{"edit":"edit_document","value":{
                "path":"P01","edits":[{"operation":"replace_content","clause":"1",
                    "heading":"Objective","body":"A later draft must not replace frozen evidence."}]
            }}]
        }}),
    );
    accept_review(&mut host, &first["role"]);
    return_review(&mut host, &second["role"], "interrupted");
    let evidence = host.inspect("read", "role_evidence", first["role"].clone());
    assert_eq!(evidence["project"], first_project);
    assert_eq!(evidence["assignment"], frozen["assignment"]);
    assert_eq!(
        evidence["submission"],
        json!({"review":{
            "attempt":first["role"]["attempt"],"verdict":"accepted","findings":[]
        }})
    );
    let other = host.inspect("read", "role_evidence", second["role"].clone());
    assert_eq!(other["project"]["workspace"], "second-evidence");
    assert!(other["submission"]["returned"].is_object());
    host.close();

    let mut restarted = RawHost::start(&state);
    let retained = restarted.inspect("read", "role_evidence", first["role"].clone());
    assert_eq!(
        retained, evidence,
        "restart reads the originating frozen record"
    );
    let current = restarted.inspect("read", "role", first["role"].clone());
    assert_eq!(current["submission"], evidence["submission"]);
    assert_evidence_link(&current, &first["role"]);
    restarted.close();
}

#[test]
fn accepted_planning_links_the_successful_retry_not_the_first_review_attempt() {
    let directory = tempfile::tempdir().unwrap();
    let mut host = RawHost::start(&directory.path().join("accepted.db"));
    let (project, published, first) = create_review(&mut host, "accepted-evidence");
    return_review(&mut host, &first["role"], "interrupted");
    let accepted = checkout_review(&mut host, &project);
    assert_ne!(accepted["role"]["attempt"], first["role"]["attempt"]);
    let frozen = host.read_link(accepted["read"].clone(), "role");
    accept_review(&mut host, &accepted["role"]);
    confirm(&mut host, &project, &published["candidate"]);

    let current = status(&mut host, &project);
    let link = &current["select"]["accepted_review"];
    assert_eq!(
        link["op"], "read",
        "accepted planning exposes its actual review provenance"
    );
    assert_eq!(link["request"]["selector"]["kind"], "role");
    let target = &link["request"]["selector"]["target"];
    assert_eq!(target["workspace"], accepted["role"]["workspace"]);
    assert_eq!(target["attempt"], accepted["role"]["attempt"]);
    assert_eq!(target["epoch"], current["snapshot"]["epoch"]);
    let historical = host.read_link(link.clone(), "role");
    assert_eq!(historical["assignment"], frozen["assignment"]);
    assert_eq!(historical["submission"]["review"]["verdict"], "accepted");
    let evidence = host.read_link(
        assert_evidence_link(&historical, &accepted["role"]),
        "role_evidence",
    );
    assert_eq!(evidence["assignment"], frozen["assignment"]);
    host.close();
}

#[test]
fn consumed_candidate_recovery_reads_fresh_project_status() {
    let directory = tempfile::tempdir().unwrap();
    let mut host = RawHost::start(&directory.path().join("candidate.db"));
    let (project, published, checked) = create_review(&mut host, "candidate-recovery");
    accept_review(&mut host, &checked["role"]);
    confirm(&mut host, &project, &published["candidate"]);
    let response = host.call(
        "inspect",
        json!({"op":"read","request":{"selector":{
            "kind":"candidate","target":{"project":project,"candidate":published["candidate"]}
        }}}),
    );
    let failure = structured(&response, true);
    assert_eq!(failure["kind"], "not_found");
    let recovery = &failure["recovery"]["request"];
    assert_eq!(
        recovery["op"], "status",
        "recovery must not repeat an impossible candidate read"
    );
    assert_eq!(recovery["request"]["selector"]["kind"], "planning");
    assert_eq!(
        recovery["request"]["selector"]["target"]["project"],
        project
    );
    assert!(
        recovery["request"]["selector"]["target"]["epoch"].is_null(),
        "recovery is a fresh project-status read, not a stale epoch replay"
    );
    let recovered = host.read_link(recovery.clone(), "planning");
    assert!(recovered["snapshot"]["candidate"].is_null());
    assert!(recovered["snapshot"]["accepted"].is_number());
    host.close();
}
