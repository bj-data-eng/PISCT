use std::process::Command;

fn dashboard() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pisct-dashboard"));
    for variable in ["PISCT_STATE", "XDG_DATA_HOME", "HOME", "LOCALAPPDATA"] {
        command.env_remove(variable);
    }
    command
}

#[test]
fn no_argument_startup_reaches_state_resolution() {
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
fn relative_environment_state_is_rejected_without_creating_a_default() {
    let root = tempfile::tempdir().expect("private temporary directory");
    let xdg = root.path().join("xdg");
    std::fs::create_dir(&xdg).expect("XDG base");
    let xdg = xdg.canonicalize().expect("canonical XDG base");
    let output = dashboard()
        .env("PISCT_STATE", "relative.db")
        .env("XDG_DATA_HOME", &xdg)
        .output()
        .expect("run dashboard with relative environment state");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success());
    assert!(stderr.contains("PISCT_STATE must be absolute"), "{stderr}");
    assert!(!xdg.join("pisct").exists());
}
