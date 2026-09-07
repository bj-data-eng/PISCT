use super::*;

#[test]
fn repository_preview_is_stateless_and_changed_observation_cannot_confirm() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "repos", "workspace", "create"]);
    let root = generation::repository();
    let path = fixture.directory.path().join("preview.json");
    let preview = fixture.success(&[
        "--workspace",
        "repos",
        "repository",
        "preview",
        "source",
        "--root",
        root.path().to_str().unwrap(),
        "--output",
        path.to_str().unwrap(),
    ]);
    assert_eq!(preview["file"], path.to_str().unwrap());
    std::fs::write(root.path().join("tracked.txt"), "changed after preview\n").unwrap();
    let confirm = [
        "--workspace",
        "repos",
        "repository",
        "confirm",
        "--preview",
        path.to_str().unwrap(),
    ];
    assert_eq!(fixture.call(&confirm).status.code(), Some(3));
    assert!(
        !fixture
            .call(&["--workspace", "repos", "read", "repository", "source"])
            .status
            .success()
    );
    std::fs::write(root.path().join("tracked.txt"), "unrelated source\n").unwrap();
    fixture.success(&confirm);
    let attached = fixture.success(&["--workspace", "repos", "read", "repository", "source"]);
    fixture.success(&confirm);
    assert_eq!(
        fixture.success(&["--workspace", "repos", "read", "repository", "source"]),
        attached
    );
}

#[test]
fn ledger_purge_exposes_live_core_owners_and_requires_explicit_return() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "purges", "workspace", "create"]);
    let schema = fixture.file(
        "schema.json",
        &json!([
            {"key":"title","label":"Title","column_type":{"kind":"text"},"required":true}
        ]),
    );
    let ledger = fixture.success(&[
        "--workspace",
        "purges",
        "ledger",
        "create",
        "--revision",
        "0",
        "--title",
        "Temporary table",
        "--schema",
        &schema,
    ]);
    let draft = fixture.success(&[
        "--workspace",
        "purges",
        "plan",
        "create",
        "P01",
        "--title",
        "Active review",
    ]);
    fixture.publish("purges", "P01", &draft);
    let checkout = fixture.checkout("purges", "P01");
    let preview = fixture.success(&["--workspace", "purges", "purge", "preview", "L01"]);
    assert_eq!(
        preview["owners"]["live_owners"].as_array().unwrap().len(),
        1
    );
    let revision = preview["preview"]["guard"]["revision"].to_string();
    let confirm = [
        "--workspace",
        "purges",
        "purge",
        "confirm",
        "L01",
        "--ledger-revision",
        &revision,
    ];
    assert_eq!(fixture.call(&confirm).status.code(), Some(3));
    let role = fixture.command(&checkout["commands"][0]);
    fixture.command(&role["commands"][0]);
    let fresh = fixture.success(&["--workspace", "purges", "purge", "preview", "L01"]);
    assert_eq!(fresh["owners"]["live_owners"], json!([]));
    let purged = fixture.success(&confirm);
    assert_eq!(
        fixture.success(&confirm),
        purged,
        "unchanged lost-ack retry across a new process"
    );
    let created = fixture.success(&[
        "--workspace",
        "purges",
        "ledger",
        "create",
        "--revision",
        &purged["value"]["guard"]["revision"].to_string(),
        "--title",
        "Reused table",
        "--schema",
        &schema,
    ]);
    assert_eq!(created["value"]["ledger"], ledger["value"]["ledger"]);
    assert_eq!(
        fixture.call(&confirm).status.code(),
        Some(3),
        "later mutation makes old purge retry stale"
    );
}

#[test]
fn planning_purge_preserves_other_projects_and_reuses_versions_after_restart() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "planning-purge", "workspace", "create"]);
    let retained = fixture.success(&[
        "--workspace",
        "planning-purge",
        "plan",
        "create",
        "P09",
        "--title",
        "Retained",
    ]);
    let draft = fixture.success(&[
        "--workspace",
        "planning-purge",
        "plan",
        "create",
        "P03",
        "--title",
        "Disposable",
    ]);
    let published = fixture.publish("planning-purge", "P03", &draft);
    let checkout = fixture.checkout("planning-purge", "P03");
    let preview = fixture.success(&["--workspace", "planning-purge", "purge", "preview", "P03"]);
    assert_eq!(
        preview["value"]["owners"]["live_owners"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let guarded = |preview: &Value| {
        vec![
            "--workspace".to_owned(),
            "planning-purge".to_owned(),
            "purge".to_owned(),
            "confirm".to_owned(),
            "P03".to_owned(),
            "--epoch".to_owned(),
            preview["value"]["guard"]["purge"]["project_epoch"].to_string(),
            "--workspace-epoch".to_owned(),
            preview["value"]["guard"]["purge"]["workspace_epoch"].to_string(),
        ]
    };
    let blocked = guarded(&preview);
    assert_eq!(
        fixture
            .call(&blocked.iter().map(String::as_str).collect::<Vec<_>>())
            .status
            .code(),
        Some(3)
    );
    let role = fixture.command(&checkout["commands"][0]);
    fixture.command(&role["commands"][0]);
    let fresh = fixture.success(&["--workspace", "planning-purge", "purge", "preview", "P03"]);
    assert_eq!(fresh["value"]["owners"]["live_owners"], json!([]));
    let confirm = guarded(&fresh);
    let confirm = confirm.iter().map(String::as_str).collect::<Vec<_>>();
    let purged = fixture.success(&confirm);
    assert_eq!(
        fixture.success(&confirm),
        purged,
        "exact lost-ack retry uses a fresh process"
    );
    assert!(purged["value"]["project_epoch"].is_null());
    let retained_status = fixture.success(&["--workspace", "planning-purge", "status", "P09"]);
    assert_eq!(
        retained_status["value"]["snapshot"]["epoch"],
        retained["value"]["epoch"]
    );
    let reused = fixture.success(&[
        "--workspace",
        "planning-purge",
        "plan",
        "create",
        "P03",
        "--title",
        "Reused",
    ]);
    let republished = fixture.publish("planning-purge", "P03", &reused);
    assert_eq!(republished["value"]["candidate"]["revision"], 1);
    assert_eq!(
        published["value"]["candidate"],
        republished["value"]["candidate"]
    );
    assert_eq!(
        fixture.call(&confirm).status.code(),
        Some(3),
        "later mutation makes old purge stale"
    );
}

#[test]
fn identical_role_addresses_remain_workspace_qualified_and_returned_roles_are_terminal() {
    let fixture = Fixture::new();
    let mut roles = Vec::new();
    for workspace in ["east", "west"] {
        let directory = fixture.success(&["workspace", "list"]);
        let mut create = vec!["--workspace", workspace, "workspace", "create"];
        let revision = directory["revision"].to_string();
        if !directory["revision"].is_null() {
            create.extend(["--revision", &revision]);
        }
        fixture.success(&create);
        let draft = fixture.success(&[
            "--workspace",
            workspace,
            "plan",
            "create",
            "P01",
            "--title",
            workspace,
        ]);
        fixture.publish(workspace, "P01", &draft);
        let checkout = fixture.checkout(workspace, "P01");
        let context = fixture.command(&checkout["commands"][0]);
        roles.push((checkout, context));
    }
    assert_eq!(
        roles[0].0["value"]["attempt"],
        roles[1].0["value"]["attempt"]
    );
    let west_before = fixture.command(&roles[1].0["commands"][0]);
    fixture.command(&roles[0].1["commands"][0]);
    let east = fixture.command(&roles[0].0["commands"][0]);
    assert_eq!(east["value"]["disposition"], "terminal");
    assert_eq!(east["commands"], json!([]));
    assert_eq!(fixture.command(&roles[1].0["commands"][0]), west_before);
    let outcome = fixture.file(
        "late.json",
        &json!({"kind":"review","value":{"verdict":"accepted","findings":[]}}),
    );
    let attempt = roles[0].0["value"]["attempt"].as_str().unwrap();
    let late = fixture.call(&[
        "--workspace",
        "east",
        "action",
        "submit",
        attempt,
        "--epoch",
        &east["value"]["epoch"].to_string(),
        "--outcome",
        &outcome,
    ]);
    assert_eq!(late.status.code(), Some(3));
    assert_eq!(fixture.command(&roles[1].0["commands"][0]), west_before);
    let next = fixture.checkout("east", "P01");
    assert!(next["value"]["attempt"].as_str().unwrap().ends_with("/R02"));
}
