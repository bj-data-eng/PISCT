use super::*;

#[test]
fn returned_commands_retain_explicit_registry_selection() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "selected", "workspace", "create"]);
    let draft = fixture.success(&[
        "--workspace",
        "selected",
        "plan",
        "create",
        "P01",
        "--title",
        "Selected registry",
    ]);
    let published = fixture.publish("selected", "P01", &draft);
    let command = &published["commands"][0];
    let arguments: Vec<_> = command
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|value| value.as_str().unwrap())
        .collect();
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .env(
            "PISCT_REGISTRY",
            fixture.directory.path().join("different-registry.db"),
        )
        .arg("--json")
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "returned command must be independently copy-ready: {output:?}"
    );
    let candidate: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(candidate["kind"], "candidate");
    assert!(
        !fixture
            .directory
            .path()
            .join("different-registry.db")
            .exists()
    );
}

#[test]
fn full_document_input_needs_no_redundant_title_and_conflicts_are_rejected() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "inputs", "workspace", "create"]);
    let document = fixture.file(
        "document.json",
        &json!({"title":"Exact title","sections":[]}),
    );
    fixture.success(&[
        "--workspace",
        "inputs",
        "plan",
        "create",
        "P01",
        "--document",
        &document,
    ]);
    assert_eq!(
        fixture
            .call(&[
                "--workspace",
                "inputs",
                "plan",
                "create",
                "P02",
                "--document",
                &document,
                "--title",
                "Ignored title"
            ])
            .status
            .code(),
        Some(2)
    );
    assert!(
        !fixture
            .call(&["--workspace", "inputs", "status", "P02"])
            .status
            .success()
    );
}

#[cfg(unix)]
#[test]
fn broken_read_output_is_operational_but_broken_mutation_acknowledgement_is_uncertain() {
    use std::{net::Shutdown, os::unix::net::UnixStream, process::Stdio};
    let fixture = Fixture::new();
    let invoke = |arguments: &[&str]| {
        let (reader, writer) = UnixStream::pair().unwrap();
        reader.shutdown(Shutdown::Both).unwrap();
        drop(reader);
        Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args([
                "--registry",
                fixture
                    .directory
                    .path()
                    .join("registry.db")
                    .to_str()
                    .unwrap(),
                "--json",
            ])
            .args(arguments)
            .stdout(Stdio::from(std::os::fd::OwnedFd::from(writer)))
            .output()
            .unwrap()
    };
    assert_eq!(invoke(&["workspace", "list"]).status.code(), Some(1));
    assert_eq!(
        invoke(&["--workspace", "written", "workspace", "create"])
            .status
            .code(),
        Some(5)
    );
    let listed = fixture.success(&["workspace", "list"]);
    assert_eq!(listed["workspaces"][0]["name"], "written");
}
