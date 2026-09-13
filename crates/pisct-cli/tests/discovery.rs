use std::process::Command;

#[test]
fn every_command_level_explains_its_own_usage() {
    for args in [
        vec!["--help"],
        vec!["run", "--help"],
        vec!["commit", "--help"],
        vec!["commit", "validate", "--help"],
        vec!["self", "--help"],
        vec!["self", "install", "--help"],
        vec!["self", "uninstall", "--help"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn the_one_binary_reports_its_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        format!("pisct {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
}

#[test]
fn unknown_or_surplus_input_is_rejected() {
    for args in [
        vec![],
        vec!["unknown"],
        vec!["--help", "extra"],
        vec!["--version", "extra"],
        vec!["run", "--help", "extra"],
        vec!["commit", "--help", "extra"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
    }
}

#[test]
fn dashboard_help_explains_self_launch_and_terminal_operation() {
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["dashboard", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--foreground"), "{help}");
    assert!(help.contains("same executable"), "{help}");
    assert!(help.contains("independent session"), "{help}");
    assert!(
        help.contains("does not prove the window has rendered"),
        "{help}"
    );
    assert!(!help.contains("companion"), "{help}");
}

#[test]
fn foreground_rejects_json_before_opening_the_dashboard() {
    for args in [
        vec!["dashboard", "--foreground", "--json"],
        vec!["--json", "dashboard", "--foreground"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("cannot be used with"), "{error}");
        assert!(error.contains("--json"), "{error}");
        assert!(error.contains("--foreground"), "{error}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn foreground_validates_registry_without_creating_storage() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["dashboard", "--foreground", "--registry", "relative.db"])
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("absolute"),
        "{output:?}"
    );
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}
