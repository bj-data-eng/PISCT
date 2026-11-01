use serde_json::Value;
use std::{collections::BTreeSet, process::Command};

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
        assert_eq!(output.status.code(), Some(0), "{arguments:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{arguments:?}: {output:?}");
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
        assert!(output.stdout.is_empty(), "{arguments:?}: {output:?}");
        assert!(!output.stderr.is_empty(), "{arguments:?}: {output:?}");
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

fn assert_fields(value: &Value, expected: &[&str]) {
    let actual: BTreeSet<_> = value
        .as_object()
        .expect("contract field is an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(actual, expected.iter().copied().collect());
}

fn available_value(reading: &Value) -> Option<&Value> {
    match reading["status"]
        .as_str()
        .expect("reading status is a string")
    {
        "available" => {
            assert_fields(reading, &["status", "value"]);
            Some(&reading["value"])
        }
        "unavailable" => {
            assert_fields(reading, &["status", "error", "recommendation"]);
            assert_fields(&reading["error"], &["code", "message"]);
            let code = reading["error"]["code"].as_str().unwrap();
            assert!(
                [
                    "unsupported",
                    "not_found",
                    "permission_denied",
                    "invalid_data",
                    "io"
                ]
                .contains(&code),
                "unexpected error code: {code}"
            );
            // Native error wording and availability can change between samples.
            assert!(!reading["error"]["message"].as_str().unwrap().is_empty());
            let recommendation = if code == "unsupported" {
                "reading unsupported; check host status manually"
            } else {
                "check host status manually"
            };
            assert_eq!(reading["recommendation"], recommendation);
            None
        }
        other => panic!("unexpected reading status: {other}"),
    }
}

#[test]
fn live_json_has_the_complete_schema_and_types_without_fixed_measurements() {
    let fixture = Fixture::new();
    let report = fixture.report(&["host", "status", "--json"]);
    assert_fields(
        &report,
        &[
            "schema_version",
            "thermal",
            "memory_pressure",
            "disk_pressure",
        ],
    );
    assert_eq!(report["schema_version"].as_u64(), Some(1));
    for (field, states) in [
        (
            "thermal",
            &["nominal", "fair", "serious", "critical", "unknown"][..],
        ),
        (
            "memory_pressure",
            &["normal", "warning", "critical", "unknown"][..],
        ),
    ] {
        if let Some(value) = available_value(&report[field]) {
            #[cfg(windows)]
            if field == "memory_pressure" {
                assert_fields(
                    value,
                    &[
                        "measurement",
                        "state",
                        "available_bytes",
                        "total_bytes",
                        "recommendation",
                    ],
                );
                assert_eq!(value["measurement"], "physical_memory_availability");
                assert!(
                    ["sufficient", "low", "very_low"].contains(&value["state"].as_str().unwrap())
                );
                assert!(value["available_bytes"].as_u64().is_some());
                assert!(value["total_bytes"].as_u64().is_some());
                assert!(!value["recommendation"].as_str().unwrap().is_empty());
                continue;
            }
            assert_fields(value, &["state", "recommendation"]);
            let state = value["state"].as_str().unwrap();
            assert!(states.contains(&state), "unexpected {field} state: {state}");
            assert!(!value["recommendation"].as_str().unwrap().is_empty());
        }
    }
    if let Some(disk) = available_value(&report["disk_pressure"]) {
        assert_fields(disk, &["available_bytes", "recommendation"]);
        assert!(disk["available_bytes"].as_u64().is_some());
        assert!(!disk["recommendation"].as_str().unwrap().is_empty());
    }
    if !cfg!(any(target_os = "macos", windows)) {
        for field in ["thermal", "memory_pressure", "disk_pressure"] {
            assert_eq!(report[field]["status"], "unavailable");
            assert_eq!(report[field]["error"]["code"], "unsupported");
        }
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}

#[cfg(windows)]
#[test]
fn windows_reports_physical_memory_and_current_volume_but_no_thermal_signal() {
    let fixture = Fixture::new();
    let report = fixture.report(&["host", "status", "--json"]);
    assert_eq!(report["thermal"]["status"], "unavailable");
    assert_eq!(report["thermal"]["error"]["code"], "unsupported");
    let memory = available_value(&report["memory_pressure"]).expect("physical memory reading");
    assert_eq!(memory["measurement"], "physical_memory_availability");
    let total = memory["total_bytes"].as_u64().unwrap();
    let available = memory["available_bytes"].as_u64().unwrap();
    assert!(total > 0 && available <= total);
    let disk = available_value(&report["disk_pressure"]).expect("current-volume reading");
    assert!(disk["available_bytes"].as_u64().unwrap() > 0);
}

#[test]
fn text_reports_three_pressure_labels_and_advice_without_native_identifiers() {
    let fixture = Fixture::new();
    let output = fixture.call(&["host", "status"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.ends_with('\n'));
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text:?}");
    for (line, label) in lines
        .iter()
        .zip(["Thermal: ", "Memory Pressure: ", "Disk Pressure: "])
    {
        assert!(line.starts_with(label), "{line:?}");
        let (_, advice) = line.split_once('(').expect("every reading has advice");
        assert!(!advice.trim_end_matches(')').trim().is_empty());
        assert!(line.ends_with(')'));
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
        assert!(!output.stderr.is_empty(), "{arguments:?}: {output:?}");
    }
    assert_eq!(
        std::fs::read_dir(fixture.directory.path()).unwrap().count(),
        0
    );
}
