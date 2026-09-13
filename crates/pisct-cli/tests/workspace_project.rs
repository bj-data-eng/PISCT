use serde_json::{Value, json};
use std::process::{Command, Output};

struct Fixture(tempfile::TempDir);
impl Fixture {
    fn call(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args([
                "--registry",
                self.0.path().join("registry.db").to_str().unwrap(),
            ])
            .args(arguments)
            .output()
            .unwrap()
    }
    fn json(&self, arguments: &[&str]) -> Value {
        let mut args = vec!["--json"];
        args.extend_from_slice(arguments);
        let output = self.call(&args);
        assert!(output.status.success(), "{arguments:?}: {output:?}");
        assert!(output.stderr.is_empty());
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

#[test]
fn project_assignment_reassignment_and_clear_are_guarded_registry_only_commands() {
    let fixture = Fixture(tempfile::tempdir().unwrap());
    let created = fixture.json(&["--workspace", "alpha", "workspace", "create"]);
    let database = created["workspaces"][0]["database"].as_str().unwrap();
    let stored = std::fs::read(database).unwrap();
    let base = ["--workspace", "alpha", "workspace", "set-project"];
    let assigned =
        fixture.json(&[base.as_slice(), &["--project", "tools", "--revision", "1"]].concat());
    assert_eq!(assigned["revision"], 2);
    let shown = fixture.json(&["--workspace", "alpha", "workspace", "show"]);
    assert_eq!(
        shown,
        json!({"name":"alpha", "database":database, "project":"tools"})
    );
    let text = fixture.call(&["--workspace", "alpha", "workspace", "show"]);
    assert!(text.status.success());
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("[project: tools]")
    );
    let same =
        fixture.json(&[base.as_slice(), &["--project", "tools", "--revision", "2"]].concat());
    assert_eq!(same, assigned);
    let stale =
        fixture.call(&[base.as_slice(), &["--project", "tools", "--revision", "1"]].concat());
    assert_eq!(stale.status.code(), Some(3));
    let moved = fixture.json(
        &[
            base.as_slice(),
            &["--project", "libraries", "--revision", "2"],
        ]
        .concat(),
    );
    assert_eq!(moved["revision"], 3);
    assert_eq!(moved["workspaces"][0]["project"], "libraries");
    assert_eq!(std::fs::read(database).unwrap(), stored);
    // An unavailable registered database cannot prevent a registry-only change.
    std::fs::remove_file(database).unwrap();
    let cleared = fixture.json(&[base.as_slice(), &["--clear", "--revision", "3"]].concat());
    assert_eq!(cleared["revision"], 4);
    assert!(cleared["workspaces"][0].get("project").is_none());
    let listed = fixture.json(&["workspace", "list"]);
    assert_eq!(listed, cleared);
    assert!(!std::path::Path::new(database).exists());
}

#[test]
fn project_invocation_requires_one_selection_a_workspace_and_positive_guard() {
    let fixture = Fixture(tempfile::tempdir().unwrap());
    fixture.json(&["--workspace", "alpha", "workspace", "create"]);
    let base = ["--workspace", "alpha", "workspace", "set-project"];
    for args in [
        vec!["--revision", "1"],
        vec!["--project", "group", "--clear", "--revision", "1"],
        vec!["--project", "group"],
        vec!["--clear", "--revision", "0"],
        vec!["--project", "invalid/name", "--revision", "1"],
    ] {
        let result = fixture.call(&[base.as_slice(), &args].concat());
        assert_eq!(result.status.code(), Some(2), "{args:?}: {result:?}");
    }
    assert_eq!(
        fixture
            .call(&["workspace", "set-project", "--clear", "--revision", "1"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(fixture.json(&["workspace", "list"])["revision"], 1);
}
