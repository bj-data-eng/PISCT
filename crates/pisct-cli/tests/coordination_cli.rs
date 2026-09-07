use serde_json::{Value, json};
use std::process::Command;

#[path = "coordination/generation.rs"]
mod generation;
#[path = "coordination/input_contract.rs"]
mod input_contract;
#[path = "coordination/lifecycle.rs"]
mod lifecycle;
#[path = "coordination/recovery.rs"]
mod recovery;

struct Fixture {
    directory: tempfile::TempDir,
}

#[test]
fn every_coordination_leaf_explains_usage_and_an_example_without_storage() {
    let fixture = Fixture::new();
    let families: &[(&str, &[&str])] = &[
        (
            "workspace",
            &[
                "list",
                "show",
                "create",
                "register",
                "relocate",
                "unregister",
            ],
        ),
        (
            "read",
            &[
                "document",
                "candidate",
                "role",
                "role-evidence",
                "execution",
                "repository",
                "file",
                "blob",
                "ledger",
                "row",
                "table",
            ],
        ),
        (
            "plan",
            &[
                "create",
                "start-draft",
                "patch",
                "rebase-draft",
                "abandon-draft",
                "add-document",
                "replace-document",
                "insert-section",
                "replace-section",
                "remove-section",
                "move-section",
                "remove-subtree",
                "move-subtree",
                "set-scopes",
                "add-dependency",
                "remove-dependency",
                "add-reference",
                "remove-reference",
                "add-lineage",
                "remove-lineage",
                "publish-draft",
                "preview-candidate",
                "confirm-candidate",
                "abandon-candidate",
                "establish-lifecycle-basis",
                "resolve-finding",
                "archive",
                "unarchive",
                "generate",
            ],
        ),
        ("action", &["checkout", "submit", "return", "attest"]),
        ("ledger", &["create", "status", "apply-batch"]),
        ("repository", &["preview", "confirm"]),
        ("purge", &["preview", "confirm"]),
    ];
    for (family, leaves) in families {
        for leaf in *leaves {
            let output = fixture.call(&[family, leaf, "--help"]);
            assert!(output.status.success(), "{family} {leaf}: {output:?}");
            let help = String::from_utf8(output.stdout).unwrap();
            assert!(
                help.contains("Usage:") && help.contains("Example:"),
                "{family} {leaf}: {help}"
            );
        }
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}

impl Fixture {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
        }
    }
    fn call(&self, arguments: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args([
                "--registry",
                self.directory.path().join("registry.db").to_str().unwrap(),
                "--json",
            ])
            .args(arguments)
            .output()
            .unwrap()
    }
    fn success(&self, arguments: &[&str]) -> Value {
        let output = self.call(arguments);
        assert!(output.status.success(), "{arguments:?}: {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }
    fn file(&self, name: &str, value: &Value) -> String {
        let path = self.directory.path().join(name);
        std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        path.to_str().unwrap().to_owned()
    }
    fn text(&self, name: &str, value: &str) -> String {
        let path = self.directory.path().join(name);
        std::fs::write(&path, value).unwrap();
        path.to_str().unwrap().to_owned()
    }
    fn publish(&self, workspace: &str, project: &str, draft: &Value) -> Value {
        self.success(&[
            "--workspace",
            workspace,
            "plan",
            "publish-draft",
            project,
            "--epoch",
            &draft["value"]["epoch"].to_string(),
            "--draft",
            &draft["value"]["draft"].to_string(),
        ])
    }
    fn checkout(&self, workspace: &str, project: &str) -> Value {
        let status = self.success(&["--workspace", workspace, "status", project]);
        let offer = status["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|command| {
                command
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value == "checkout")
            })
            .expect("owner-provided checkout command");
        self.command(offer)
    }
    fn accept(&self, workspace: &str, project: &str, published: &Value) -> Value {
        let checkout = self.checkout(workspace, project);
        let role = self.command(&checkout["commands"][0]);
        let file = self.file(
            "accepted-review.json",
            &json!({"kind":"review","value":{"verdict":"accepted","findings":[]}}),
        );
        self.success(&[
            "--workspace",
            workspace,
            "action",
            "submit",
            checkout["value"]["attempt"].as_str().unwrap(),
            "--epoch",
            &role["value"]["epoch"].to_string(),
            "--outcome",
            &file,
        ]);
        let preview = self.success(&[
            "--workspace",
            workspace,
            "plan",
            "preview-candidate",
            project,
            "--candidate",
            &published["value"]["candidate"]["revision"].to_string(),
        ]);
        self.command(&preview["commands"][0])
    }
    fn attach(&self, workspace: &str, name: &str, root: &std::path::Path) -> Value {
        let file = self
            .directory
            .path()
            .join(format!("{workspace}-{name}-preview.json"));
        self.success(&[
            "--workspace",
            workspace,
            "repository",
            "preview",
            name,
            "--root",
            root.to_str().unwrap(),
            "--output",
            file.to_str().unwrap(),
        ]);
        self.success(&[
            "--workspace",
            workspace,
            "repository",
            "confirm",
            "--preview",
            file.to_str().unwrap(),
        ]);
        self.success(&["--workspace", workspace, "read", "repository", name])
    }
    fn command(&self, value: &Value) -> Value {
        let args: Vec<_> = value
            .as_array()
            .unwrap()
            .iter()
            .skip(1)
            .map(|item| item.as_str().unwrap())
            .collect();
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .arg("--json")
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

#[test]
fn public_cli_creates_reviews_confirms_and_resumes_from_responses() {
    let fixture = Fixture::new();
    let directory = fixture.success(&["--workspace", "demo", "workspace", "create"]);
    assert_eq!(directory["workspaces"][0]["name"], "demo");
    let draft = fixture.success(&[
        "--workspace",
        "demo",
        "plan",
        "create",
        "P03",
        "--title",
        "Independent planning",
    ]);
    let epoch = draft["value"]["epoch"].as_u64().unwrap().to_string();
    let revision = draft["value"]["draft"].as_u64().unwrap().to_string();
    let published = fixture.success(&[
        "--workspace",
        "demo",
        "plan",
        "publish-draft",
        "P03",
        "--epoch",
        &epoch,
        "--draft",
        &revision,
    ]);
    assert!(
        published["value"].get("package").is_none(),
        "publication must not dump its frozen package"
    );
    let candidate = fixture.command(&published["commands"][0]);
    assert_eq!(candidate["kind"], "candidate");
    let status = fixture.success(&["--workspace", "demo", "status", "P03"]);
    let offer = status["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|command| {
            command
                .as_array()
                .unwrap()
                .iter()
                .any(|value| value == "checkout")
        })
        .expect("public checkout command");
    let checkout = fixture.command(offer);
    assert!(
        checkout["value"].get("assignment").is_none(),
        "checkout acknowledges an address, not the full package"
    );
    let role = fixture.command(&checkout["commands"][0]);
    let epoch = role["value"]["epoch"].as_u64().unwrap().to_string();
    let attempt = checkout["value"]["attempt"].as_str().unwrap();
    let outcome = fixture.file(
        "review.json",
        &json!({"kind":"review","value":{"verdict":"accepted","findings":[]}}),
    );
    fixture.success(&[
        "--workspace",
        "demo",
        "action",
        "submit",
        attempt,
        "--epoch",
        &epoch,
        "--outcome",
        &outcome,
    ]);
    let candidate_revision = published["value"]["candidate"]["revision"]
        .as_u64()
        .unwrap()
        .to_string();
    let preview = fixture.success(&[
        "--workspace",
        "demo",
        "plan",
        "preview-candidate",
        "P03",
        "--candidate",
        &candidate_revision,
    ]);
    fixture.command(&preview["commands"][0]);
    let accepted = fixture.success(&["--workspace", "demo", "read", "document", "P03"]);
    assert_eq!(accepted["kind"], "document");
    let resumed = fixture.success(&["--workspace", "demo", "status"]);
    assert_eq!(resumed["kind"], "directory");
    assert_eq!(resumed["value"]["projects"].as_array().unwrap().len(), 1);
    let stale = fixture.call(&[
        "--workspace",
        "demo",
        "plan",
        "start-draft",
        "P03",
        "--epoch",
        &draft["value"]["epoch"].to_string(),
        "--accepted",
        &candidate_revision,
    ]);
    assert_eq!(stale.status.code(), Some(3));
    let failure: Value = serde_json::from_slice(&stale.stderr).unwrap();
    assert_eq!(failure["kind"], "stale_authority");
}

#[test]
fn incomplete_draft_edits_survive_invocations_but_cannot_publish() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "drafts", "workspace", "create"]);
    let draft = fixture.success(&[
        "--workspace",
        "drafts",
        "plan",
        "create",
        "P01",
        "--title",
        "Draft",
    ]);
    let changed = fixture.success(&[
        "--workspace",
        "drafts",
        "plan",
        "add-document",
        "P01/I07/S03/C02/T09",
        "--epoch",
        &draft["value"]["epoch"].to_string(),
        "--draft",
        &draft["value"]["draft"].to_string(),
        "--title",
        "Missing parents are not yet authored",
    ]);
    let read = fixture.success(&[
        "--workspace",
        "drafts",
        "read",
        "document",
        "P01/I07/S03/C02/T09",
        "--draft",
    ]);
    assert_eq!(read["kind"], "document");
    let rejected = fixture.call(&[
        "--workspace",
        "drafts",
        "plan",
        "publish-draft",
        "P01",
        "--epoch",
        &changed["value"]["epoch"].to_string(),
        "--draft",
        &changed["value"]["draft"].to_string(),
    ]);
    assert_eq!(rejected.status.code(), Some(3));
    let unchanged = fixture.success(&[
        "--workspace",
        "drafts",
        "read",
        "document",
        "P01/I07/S03/C02/T09",
        "--draft",
    ]);
    assert_eq!(unchanged, read);
}

#[test]
fn malformed_or_unqualified_commands_do_not_initialize_a_registry() {
    let fixture = Fixture::new();
    for args in [
        vec!["status"],
        vec!["plan", "create", "P01", "--title", "Missing workspace"],
        vec![
            "--workspace",
            "demo",
            "action",
            "attest",
            "P01",
            "--epoch",
            "1",
            "--action",
            "unknown",
            "--target",
            "P01/V01",
            "--contract-revision",
            "1",
            "--answer",
            "maybe",
        ],
    ] {
        assert_eq!(fixture.call(&args).status.code(), Some(2));
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}

#[test]
fn ledger_388_row_journey_preserves_all_types_revisions_and_paging() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "parity", "workspace", "create"]);
    let schema = json!([
        {"key":"count","label":"Count","column_type":{"kind":"integer"},"required":true},
        {"key":"done","label":"Done","column_type":{"kind":"boolean"},"required":true},
        {"key":"reference","label":"Reference","column_type":{"kind":"reference"},"required":true},
        {"key":"status","label":"Status","column_type":{"kind":"choice","options":["open","closed"]},"required":true},
        {"key":"title","label":"Title","column_type":{"kind":"text"},"required":true}
    ]);
    let schema_path = fixture.file("columns.json", &schema);
    let created = fixture.success(&[
        "--workspace",
        "parity",
        "ledger",
        "create",
        "--revision",
        "0",
        "--title",
        "Parity cases",
        "--schema",
        &schema_path,
    ]);
    let guard = created["value"]["guard"]["revision"]
        .as_u64()
        .unwrap()
        .to_string();
    let rows: Vec<_> = (0..388).map(|index| json!([
        {"key":"count","value":{"kind":"integer","value":index}},
        {"key":"done","value":{"kind":"boolean","value":index%2==0}},
        {"key":"reference","value":{"kind":"reference","value":format!("case-{index}")}},
        {"key":"status","value":{"kind":"choice","value":if index%2==0 {"closed"} else {"open"}}},
        {"key":"title","value":{"kind":"text","value":format!("Case {index}: Unicode λ and \\\"escaped\\\" text")}}
    ])).collect();
    let mutations: Vec<_> = rows
        .iter()
        .map(|row| json!({"op":"create","row":row}))
        .collect();
    let batch = fixture.file(
        "388-rows.json",
        &json!({"definition":null,"mutations":mutations}),
    );
    let applied = fixture.success(&[
        "--workspace",
        "parity",
        "ledger",
        "apply-batch",
        "L01/V01",
        "--revision",
        &guard,
        "--batch",
        &batch,
    ]);
    assert_eq!(applied["value"]["defects"].as_array().unwrap().len(), 388);
    let mut page = fixture.success(&[
        "--workspace",
        "parity",
        "read",
        "table",
        "L01",
        "--limit",
        "128",
    ]);
    let mut observed = Vec::new();
    loop {
        assert_eq!(page["value"]["definition"]["schema"], schema);
        for entry in page["value"]["rows"].as_array().unwrap() {
            observed.push(entry["row"].clone());
        }
        let next = &page["value"]["next"];
        if next.is_null() {
            break;
        }
        let cursor = fixture.file("cursor.json", next);
        page = fixture.success(&[
            "--workspace",
            "parity",
            "read",
            "table",
            "L01",
            "--limit",
            "128",
            "--continuation",
            &cursor,
        ]);
    }
    assert_eq!(observed, rows);
    let exact = fixture.success(&["--workspace", "parity", "read", "row", "L01/D388/V01"]);
    assert_eq!(exact["value"]["row"], rows[387]);
    let revision = applied["value"]["guard"]["revision"]
        .as_u64()
        .unwrap()
        .to_string();
    let changed = json!({"definition":null,"mutations":[{"op":"replace","address":"L01/D388/V01","row":rows[0]}]});
    let changed_path = fixture.file("update.json", &changed);
    fixture.success(&[
        "--workspace",
        "parity",
        "ledger",
        "apply-batch",
        "L01/V01",
        "--revision",
        &revision,
        "--batch",
        &changed_path,
    ]);
    let latest = fixture.success(&["--workspace", "parity", "read", "row", "L01/D388"]);
    assert_eq!(latest["value"]["row"], rows[0]);
    assert_eq!(latest["value"]["revision"]["revision"], 2);
    assert_eq!(
        fixture.success(&["--workspace", "parity", "read", "row", "L01/D388/V01"]),
        exact
    );
}

#[test]
fn listing_an_absent_registry_is_empty_and_creates_no_files() {
    let directory = tempfile::tempdir().unwrap();
    let registry = directory.path().join("registry.db");
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args([
            "--registry",
            registry.to_str().unwrap(),
            "--json",
            "workspace",
            "list",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["workspaces"], serde_json::json!([]));
    assert_eq!(value["revision"], serde_json::Value::Null);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn coordination_families_explain_themselves_without_opening_storage() {
    let directory = tempfile::tempdir().unwrap();
    let registry = directory.path().join("registry.db");
    for family in [
        "workspace",
        "status",
        "read",
        "plan",
        "action",
        "ledger",
        "repository",
        "purge",
        "dashboard",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(["--registry", registry.to_str().unwrap(), family, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{family}: {output:?}");
        assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}
