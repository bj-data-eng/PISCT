use std::process::Command;

fn dashboard() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pisct-dashboard"));
    for variable in ["PISCT_REGISTRY", "XDG_DATA_HOME", "HOME", "LOCALAPPDATA"] {
        command.env_remove(variable);
    }
    command
}

#[test]
fn no_argument_startup_reaches_registry_resolution() {
    let output = dashboard()
        .env("XDG_DATA_HOME", "relative-xdg")
        .output()
        .expect("run dashboard without arguments");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success());
    assert!(!stderr.contains("usage:"), "{stderr}");
    assert!(
        stderr.contains("XDG_DATA_HOME must be absolute"),
        "{stderr}"
    );
}

#[test]
fn relative_environment_registry_is_rejected_without_creating_a_default() {
    let root = tempfile::tempdir().expect("private temporary directory");
    let xdg = root.path().join("xdg");
    std::fs::create_dir(&xdg).expect("XDG base");
    let xdg = xdg.canonicalize().expect("canonical XDG base");
    let output = dashboard()
        .env("PISCT_REGISTRY", "relative.db")
        .env("XDG_DATA_HOME", &xdg)
        .output()
        .expect("run dashboard with relative environment registry");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success());
    assert!(stderr.contains("must be an absolute"), "{stderr}");
    assert!(!xdg.join("pisct").exists());
}

#[test]
fn retired_state_flag_is_rejected_and_help_describes_registry_selection() {
    let help = dashboard().arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("--registry"));
    assert!(!text.contains("PISCT_STATE"));
    let retired = dashboard()
        .args(["--state", "/tmp/unused"])
        .output()
        .unwrap();
    assert_eq!(retired.status.code(), Some(2));
}

#[test]
fn display_version_and_launcher_protocol_are_distinct_contracts() {
    let version = dashboard().arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(version.stdout, b"pisct-dashboard 0.3.0\n");

    let protocol = dashboard().arg("--launcher-protocol").output().unwrap();
    assert!(protocol.status.success());
    assert_eq!(protocol.stdout, b"PISCT-DASHBOARD-PROTOCOL 1\n");
    assert_ne!(protocol.stdout, version.stdout);
}
