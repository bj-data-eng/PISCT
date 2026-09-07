use std::process::Command;

#[test]
fn listing_an_absent_registry_is_empty_and_creates_no_files() {
    let directory = tempfile::tempdir().unwrap();
    let registry = directory.path().join("registry.db");
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["--registry", registry.to_str().unwrap(), "--json", "workspace", "list"])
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
    for family in ["workspace", "status", "read", "plan", "action", "ledger", "repository", "purge", "dashboard"] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(["--registry", registry.to_str().unwrap(), family, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{family}: {output:?}");
        assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}
