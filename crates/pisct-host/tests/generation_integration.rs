//! Generation acceptance uses handwritten JSON and observes repository files.
//! No domain DTO or renderer is used as the expected-output oracle.

#[allow(
    dead_code,
    reason = "shared raw client supports longer acceptance journeys"
)]
mod raw_support;

use raw_support::{RawHost, assert_protocol_rejection, structured};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

#[test]
fn generation_is_a_closed_typed_operation_and_missing_projects_do_not_write() {
    let directory = tempfile::tempdir().expect("private host directory");
    let mut host = RawHost::start(&directory.path().join("state.db"));
    let before = host.inspect("status", "workspaces", json!({}));
    let request = json!({"op":"generate","request":{
        "project":{"workspace":"generation","project":"P01"},
        "epoch":1,"repository":"source","repository_revision":1
    }});
    let failure = host.call("plan", request.clone());
    assert_eq!(structured(&failure, true)["kind"], "not_found");
    let mut malformed = request;
    malformed["request"]["output_path"] = "/not-authorized.md".into();
    assert_protocol_rejection(&host.call("plan", malformed));
    assert_eq!(host.inspect("status", "workspaces", json!({})), before);
    assert!(!directory.path().join("plans").exists());
    host.close();
}

fn git(root: &Path, arguments: &[&str]) {
    let result = Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args([
            "-c",
            "user.name=Generation Fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .args(arguments)
        .output()
        .expect("fixture Git command");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn repository() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "-q"]);
    fs::write(root.path().join("tracked.txt"), "unrelated source\n").unwrap();
    git(root.path(), &["add", "tracked.txt"]);
    git(root.path(), &["commit", "-qm", "fixture source"]);
    root
}

fn attach(host: &mut RawHost, root: &Path, name: &str) -> Value {
    let repository = json!({"workspace":"generation","repository":name});
    let root = fs::canonicalize(root).unwrap();
    let preview = host.inspect(
        "preview",
        "repository",
        json!({"repository":repository,"worktree":root}),
    );
    host.success(
        "repository",
        json!({"op":"confirm","request":{"preview":preview,"worktree":root}}),
    );
    host.inspect("read", "repository", json!({"repository":repository}))
}

fn status(host: &mut RawHost, project: &Value) -> Value {
    host.inspect("status", "planning", json!({"project":project}))
}

fn create(host: &mut RawHost) -> Value {
    let request = json!({"op":"create_project_draft","request":{
        "project":{"workspace":"generation","project":"P07"},"guard":"absent",
        "plan":{"project":"P07","entities":[
            {"path":"P07","git_scopes":[],"document":{"title":"Accepted planning","sections":[
                {"heading":"Objective","body":"The accepted source survives generation.","children":[]}
            ]}},
            {"path":"P07/I03","git_scopes":[],"document":{"title":"Sparse initiative","sections":[
                {"heading":"Scope","body":"Preserve manual gaps.","children":[]}
            ]}}
        ],"dependencies":[],"references":[],"lineage":[]}
    }});
    let project = request["request"]["project"].clone();
    let created = host.success("plan", request);
    let current = status(host, &project);
    assert_eq!(current["snapshot"]["epoch"], created["epoch"]);
    current["snapshot"]["project"].clone()
}

fn publish_and_accept(host: &mut RawHost, project: &Value) -> Value {
    let current = status(host, project);
    let published = host.success("plan", json!({"op":"publish_draft","request":{
        "project":project,"epoch":current["snapshot"]["epoch"],"draft":current["snapshot"]["draft"],
        "accepted":current["snapshot"]["accepted"],"supersedes":null
    }}));
    let offered = status(host, project)["entries"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|entry| (entry["next"]["op"] == "checkout_role").then(|| entry["next"].clone()))
        .unwrap();
    let checked = host.success("action", offered);
    let role = host.read_link(checked["read"].clone(), "role");
    host.success(
        "action",
        json!({"op":"submit_role","request":{
            "role":checked["role"],"epoch":role["epoch"],
            "outcome":{"kind":"review","value":{"verdict":"accepted","findings":[]}}
        }}),
    );
    let preview = host.inspect(
        "preview",
        "confirmation",
        json!({"project":project,"candidate":published["candidate"]}),
    );
    host.success(
        "plan",
        json!({"op":"confirm_candidate","request":{
            "project":preview["project"],"epoch":preview["epoch"],"candidate":preview["candidate"]
        }}),
    )
}

fn generation_request(host: &mut RawHost, project: &Value, repository: &str) -> Value {
    let current = status(host, project);
    let attachment = host.inspect(
        "read",
        "repository",
        json!({"repository":{
            "workspace":project["workspace"],"repository":repository
        }}),
    );
    json!({"op":"generate","request":{
        "project":current["snapshot"]["project"],"epoch":current["snapshot"]["epoch"],
        "repository":attachment["repository"]["repository"],"repository_revision":attachment["current_revision"]
    }})
}

#[test]
fn accepted_export_refreshes_the_explicit_repository_without_advancing_authority() {
    let directory = tempfile::tempdir().unwrap();
    let state = directory.path().join("state.db");
    let root = repository();
    let other = repository();
    let mut host = RawHost::start(&state);
    let initial_attachment = attach(&mut host, root.path(), "source");
    attach(&mut host, other.path(), "other");
    let project = create(&mut host);
    let preaccepted = generation_request(&mut host, &project, "source");
    let failure = host.call("plan", preaccepted);
    assert!(matches!(
        structured(&failure, true)["kind"].as_str(),
        Some("not_found" | "invalid_transition")
    ));
    assert!(!root.path().join("plans").exists());
    publish_and_accept(&mut host, &project);
    let request = generation_request(&mut host, &project, "source");
    let before = status(&mut host, &project);
    assert_eq!(before["select"]["generation"]["project"], project);
    assert_eq!(
        before["select"]["generation"]["epoch"],
        before["snapshot"]["epoch"]
    );
    let first = host.success("plan", request.clone());
    assert_eq!(first["outcome"], "written");
    assert_eq!(first["destination"], "plans/generation/P07.md");
    assert_eq!(first["documents"], 2);
    assert_eq!(first["epoch"], before["snapshot"]["epoch"]);
    assert_eq!(first["accepted"], before["snapshot"]["accepted"]);
    let path = root.path().join("plans/generation/P07.md");
    let bytes = fs::read(&path).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(text.contains("# Accepted planning\n"));
    assert!(text.contains("*`P07/V01`*"));
    assert!(text.contains("## 1 Objective\n"));
    assert!(text.contains("The accepted source survives generation."));
    assert!(text.contains("*`P07/I03/V01`*"));
    assert_eq!(first["bytes"], bytes.len());
    assert_eq!(
        fs::read_to_string(root.path().join("tracked.txt")).unwrap(),
        "unrelated source\n"
    );
    assert!(!other.path().join("plans").exists());
    assert_eq!(status(&mut host, &project), before);
    assert_eq!(
        host.inspect(
            "read",
            "repository",
            json!({"repository":initial_attachment["repository"]})
        ),
        initial_attachment
    );

    assert_eq!(
        host.success("plan", request.clone())["outcome"],
        "unchanged"
    );
    fs::write(&path, "local edits are deliberately generator-owned\n").unwrap();
    assert_eq!(host.success("plan", request.clone())["outcome"], "written");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    // A caller who lost the acknowledgement can repeat the same guarded request.
    assert_eq!(
        host.success("plan", request.clone())["outcome"],
        "unchanged"
    );
    let mut stale_attachment = request.clone();
    stale_attachment["request"]["repository_revision"] =
        (request["request"]["repository_revision"].as_u64().unwrap() + 1).into();
    assert_eq!(
        structured(&host.call("plan", stale_attachment), true)["kind"],
        "stale"
    );
    let mut missing = request.clone();
    missing["request"]["repository"] = "unattached".into();
    assert_eq!(
        structured(&host.call("plan", missing), true)["kind"],
        "not_found"
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    host.close();

    let mut restarted = RawHost::start(&state);
    assert_eq!(
        restarted.success("plan", request.clone())["outcome"],
        "unchanged"
    );
    let second_request = generation_request(&mut restarted, &project, "other");
    assert_eq!(
        restarted.success("plan", second_request)["outcome"],
        "written"
    );
    assert_eq!(
        fs::read(other.path().join("plans/generation/P07.md")).unwrap(),
        bytes
    );
    let current = status(&mut restarted, &project);
    restarted.success("plan", json!({"op":"set_project_archived","request":{
        "project":project,"epoch":current["snapshot"]["epoch"],"accepted":current["snapshot"]["accepted"],"archived":true
    }}));
    let stale = restarted.call("plan", request);
    assert_eq!(structured(&stale, true)["kind"], "stale");
    assert_eq!(structured(&stale, true)["recovery"]["kind"], "inspect_all");
    assert_eq!(
        structured(&stale, true)["recovery"]["request"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    restarted.close();
}

#[cfg(unix)]
#[test]
fn generated_file_redirection_and_hard_links_are_rejected_without_mutating_targets() {
    let state = tempfile::tempdir().unwrap();
    let root = repository();
    let outside = tempfile::tempdir().unwrap();
    let canary = outside.path().join("not-owned.md");
    fs::write(&canary, "unrelated canary\n").unwrap();
    let mut host = RawHost::start(&state.path().join("state.db"));
    attach(&mut host, root.path(), "source");
    let project = create(&mut host);
    publish_and_accept(&mut host, &project);
    let request = generation_request(&mut host, &project, "source");
    let before = status(&mut host, &project);
    let directory = root.path().join("plans/generation");
    fs::create_dir_all(&directory).unwrap();
    let destination = directory.join("P07.md");
    std::os::unix::fs::symlink(&canary, &destination).unwrap();
    let rejected = host.call("plan", request.clone());
    assert_eq!(structured(&rejected, true)["kind"], "invalid_input");
    assert!(fs::symlink_metadata(&destination).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&canary).unwrap(), "unrelated canary\n");
    fs::remove_file(&destination).unwrap();
    fs::hard_link(&canary, &destination).unwrap();
    let rejected = host.call("plan", request);
    assert_eq!(structured(&rejected, true)["kind"], "invalid_input");
    assert_eq!(fs::read_to_string(&canary).unwrap(), "unrelated canary\n");
    assert_eq!(status(&mut host, &project), before);
    assert_eq!(
        fs::read_dir(&directory).unwrap().count(),
        1,
        "no leftover temporary files"
    );
    host.close();
}
