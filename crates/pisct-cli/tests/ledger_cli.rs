use serde_json::{Value, json};
use std::process::Command;

struct Fixture {
    directory: tempfile::TempDir,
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
        {"key":"title","value":{"kind":"text","value":format!("Case {index}: Unicode λ\nsecond line and \\\"escaped\\\" text")}}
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
    assert_eq!(applied["value"]["rows"].as_array().unwrap().len(), 388);
    let mut page = fixture.success(&[
        "--workspace",
        "parity",
        "ledger",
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
        let next = &page["value"]["next_command"];
        if next.is_null() {
            break;
        }
        let command = next.as_str().expect("next command");
        let output = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(command.replacen("pisct ", "exec \"$1\" ", 1))
            .arg("ledger-pagination-test")
            .arg(env!("CARGO_BIN_EXE_pisct"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        page = serde_json::from_slice(&output.stdout).unwrap();
    }
    assert_eq!(observed, rows);
    let exact = fixture.success(&["--workspace", "parity", "ledger", "row", "L01/R388/V01"]);
    assert_eq!(exact["value"]["row"], rows[387]);
    let revision = applied["value"]["guard"]["revision"]
        .as_u64()
        .unwrap()
        .to_string();
    let changed = json!({"definition":null,"mutations":[{"op":"replace","address":"L01/R388/V01","row":rows[0]}]});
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
    let latest = fixture.success(&["--workspace", "parity", "ledger", "row", "L01/R388"]);
    assert_eq!(latest["value"]["row"], rows[0]);
    assert_eq!(latest["value"]["revision"]["revision"], 2);
    assert_eq!(
        fixture.success(&["--workspace", "parity", "ledger", "row", "L01/R388/V01"]),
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
fn retained_help_and_removed_commands_never_create_storage() {
    let fixture = Fixture::new();
    for args in [
        vec!["--help"],
        vec!["workspace", "--help"],
        vec!["ledger", "--help"],
        vec!["ledger", "definition", "--help"],
        vec!["ledger", "table", "--help"],
        vec!["ledger", "row", "--help"],
        vec!["ledger", "purge", "--help"],
        vec!["dashboard", "--help"],
    ] {
        assert!(fixture.call(&args).status.success(), "{args:?}");
    }
    for family in ["status", "read", "plan", "action", "repository", "purge"] {
        assert_eq!(fixture.call(&[family, "--help"]).status.code(), Some(2));
    }
    assert_eq!(fixture.call(&["ledger", "status"]).status.code(), Some(2));
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}

#[test]
fn ledger_guards_purge_and_invalid_batches_preserve_atomicity() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "first", "workspace", "create"]);
    fixture.success(&[
        "--workspace",
        "second",
        "workspace",
        "create",
        "--revision",
        "1",
    ]);
    let schema = fixture.file(
        "schema.json",
        &json!([
            {"key":"text","label":"Text","column_type":{"kind":"text"},"required":true}
        ]),
    );
    fixture.success(&[
        "--workspace",
        "first",
        "ledger",
        "create",
        "--revision",
        "0",
        "--title",
        "Notes",
        "--schema",
        &schema,
    ]);
    let row = json!([{"key":"text","value":{"kind":"text","value":"First line\nSecond line"}}]);
    let batch = fixture.file(
        "batch.json",
        &json!({"definition":null,"mutations":[{"op":"create","row":row}]}),
    );
    let args = [
        "--workspace",
        "first",
        "ledger",
        "apply-batch",
        "L01/V01",
        "--revision",
        "1",
        "--batch",
        &batch,
    ];
    fixture.success(&args);
    assert_eq!(fixture.call(&args).status.code(), Some(3));
    let exact = fixture.success(&["--workspace", "first", "ledger", "row", "L01/R01/V01"]);
    assert_eq!(exact["value"]["row"], row);
    let invalid = fixture.file(
        "invalid.json",
        &json!({"definition":null,"mutations":[
            {"op":"create","row":row},
            {"op":"create","row":[{"key":"text","value":{"kind":"text","value":"bad\rtext"}}]}
        ]}),
    );
    let output = fixture.call(&[
        "--workspace",
        "first",
        "ledger",
        "apply-batch",
        "L01/V01",
        "--revision",
        "2",
        "--batch",
        &invalid,
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8(output.stderr).unwrap().contains("U+000D"));
    let table = fixture.success(&["--workspace", "first", "ledger", "table", "L01"]);
    assert_eq!(table["value"]["rows"].as_array().unwrap().len(), 1);
    let other = fixture.success(&["--workspace", "second", "ledger", "status"]);
    assert_eq!(other["value"]["ledgers"].as_array().unwrap().len(), 0);
    fixture.success(&[
        "--workspace",
        "first",
        "ledger",
        "purge",
        "preview",
        "L01/R01",
    ]);
    assert_eq!(
        fixture
            .call(&[
                "--workspace",
                "first",
                "ledger",
                "purge",
                "confirm",
                "L01/R01",
                "--revision",
                "1"
            ])
            .status
            .code(),
        Some(3)
    );
    fixture.success(&[
        "--workspace",
        "first",
        "ledger",
        "purge",
        "confirm",
        "L01/R01",
        "--revision",
        "2",
    ]);
    assert!(
        !fixture
            .call(&["--workspace", "first", "ledger", "row", "L01/R01/V01"])
            .status
            .success()
    );
    let table = fixture.success(&["--workspace", "first", "ledger", "table", "L01"]);
    assert_eq!(table["value"]["rows"].as_array().unwrap().len(), 0);
}

#[test]
fn default_registry_uses_fresh_ledger_namespace_without_creating_it_on_read() {
    let root = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .env_remove("PISCT_REGISTRY")
        .env("XDG_DATA_HOME", root.path())
        .args(["workspace", "list", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .env_remove("PISCT_REGISTRY")
        .env("XDG_DATA_HOME", root.path())
        .args(["--workspace", "fresh", "workspace", "create", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(root.path().join("pisct/ledger/registry.db").is_file());
    assert!(
        root.path()
            .join("pisct/ledger/workspaces/fresh/state.db")
            .is_file()
    );
    assert!(!root.path().join("pisct/registry.db").exists());
}
