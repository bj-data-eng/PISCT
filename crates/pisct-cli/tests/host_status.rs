use serde_json::Value;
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
            .current_dir(self.directory.path())
            .env(
                "PISCT_REGISTRY",
                "relative-registry-must-not-be-resolved.db",
            )
            .args(arguments)
            .output()
            .unwrap()
    }

    fn report(&self, arguments: &[&str]) -> Value {
        let output = self.call(arguments);
        assert!(output.status.success(), "{arguments:?}: {output:?}");
        serde_json::from_slice(&output.stdout).expect("host status emits JSON")
    }
}

#[test]
fn host_help_and_status_are_available_without_workspace_or_registry() {
    let fixture = Fixture::new();
    for arguments in [
        vec!["host", "--help"],
        vec!["host", "status", "--help"],
        vec!["host", "status"],
    ] {
        let output = fixture.call(&arguments);
        assert!(output.status.success(), "{arguments:?}: {output:?}");
        assert!(!output.stdout.is_empty());
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}

#[test]
fn invalid_host_arguments_exit_two_without_creating_storage() {
    let fixture = Fixture::new();
    for arguments in [
        vec!["host", "unknown"],
        vec!["host", "status", "--disk-path", "/"],
        vec!["host", "status", "--unknown"],
    ] {
        let output = fixture.call(&arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {output:?}");
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}

#[test]
fn explicit_registry_files_are_ignored_and_never_created_or_changed() {
    let fixture = Fixture::new();
    let existing = fixture.directory.path().join("poison.db");
    let original = b"deliberately invalid database: must never be opened";
    std::fs::write(&existing, original).unwrap();
    let missing = fixture.directory.path().join("absent").join("registry.db");
    for path in [&existing, &missing] {
        fixture.report(&[
            "--registry",
            path.to_str().unwrap(),
            "host",
            "status",
            "--json",
        ]);
    }
    fixture.report(&[
        "--registry",
        "relative-explicit-registry.db",
        "host",
        "status",
        "--json",
    ]);
    assert_eq!(std::fs::read(&existing).unwrap(), original);
    assert!(!missing.parent().unwrap().exists());
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        1
    );
}

// These assertions cover the prototype's basic meaning and types, not an exact
// schema or presentation snapshot. Either native provider may be unavailable.
fn available_value(reading: &Value) -> Option<&Value> {
    match reading["status"].as_str().unwrap() {
        "available" => Some(reading.get("value").expect("available reading has a value")),
        "unavailable" => {
            assert!(!reading["error"]["code"].as_str().unwrap().is_empty());
            assert!(!reading["error"]["message"].as_str().unwrap().is_empty());
            None
        }
        other => panic!("unexpected reading status: {other}"),
    }
}

#[test]
fn json_reports_pressure_advice_without_native_identifiers() {
    let fixture = Fixture::new();
    let report = fixture.report(&["host", "status", "--json"]);
    assert!(report["schema_version"].as_u64().is_some());
    assert_no_native_identifiers(&report);
    for field in ["thermal", "memory_pressure"] {
        if let Some(value) = available_value(&report[field]) {
            assert!(!value["state"].as_str().unwrap().is_empty());
            assert!(!value["recommendation"].as_str().unwrap().is_empty());
        }
    }
    let disk = available_value(&report["disk_pressure"]);
    if cfg!(target_os = "macos") {
        let disk = disk.expect("root filesystem is readable");
        assert!(disk["available_bytes"].as_u64().is_some());
        assert!(!disk["recommendation"].as_str().unwrap().is_empty());
    } else {
        assert!(disk.is_none());
        assert_eq!(report["disk_pressure"]["error"]["code"], "unsupported");
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}

fn assert_no_native_identifiers(value: &Value) {
    match value {
        Value::Object(fields) => {
            assert!(!fields.contains_key("raw"));
            assert!(!fields.contains_key("source"));
            for value in fields.values() {
                assert_no_native_identifiers(value);
            }
        }
        Value::Array(values) => {
            for value in values {
                assert_no_native_identifiers(value);
            }
        }
        _ => {}
    }
}

#[test]
fn text_reports_three_pressure_labels_and_advice_without_native_identifiers() {
    let fixture = Fixture::new();
    let output = fixture.call(&["host", "status"]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    for label in ["Thermal:", "Memory Pressure:", "Disk Pressure:"] {
        let line = text.lines().find(|line| line.starts_with(label)).unwrap();
        if !line.contains("unavailable") {
            let (_, advice) = line.split_once('(').expect("available reading has advice");
            assert!(!advice.trim_end_matches(')').trim().is_empty());
            assert!(line.ends_with(')'));
        }
    }
    for identifier in ["raw:", "source:", "NSProcessInfo", "sysctl:", "statvfs"] {
        assert!(!text.contains(identifier), "native identifier in {text:?}");
    }
}

#[test]
fn closed_output_pipe_exits_one_without_creating_storage() {
    let fixture = Fixture::new();
    for arguments in [vec!["host", "status"], vec!["host", "status", "--json"]] {
        let (reader, writer) = std::io::pipe().unwrap();
        // Closing before spawn makes the first output write fail regardless of
        // scheduling or how small the report is.
        drop(reader);
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .current_dir(fixture.directory.path())
            .env(
                "PISCT_REGISTRY",
                "relative-registry-must-not-be-resolved.db",
            )
            .args(&arguments)
            .stdout(writer)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {output:?}");
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}
