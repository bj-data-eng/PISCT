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
