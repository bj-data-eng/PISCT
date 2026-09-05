#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    env, fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Command,
};

#[test]
fn packaging_rejects_nonregular_artifacts_before_starting_a_build() {
    for is_symlink in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let checks = root.path().join("checks");
        let scripts = root.path().join("skills/process/scripts");
        let mock_bin = root.path().join("mock-bin");
        for directory in [&checks, &scripts, &mock_bin] {
            fs::create_dir_all(directory).unwrap();
        }
        // Exercise the packaging entry point, not its source spelling.
        let script = checks.join("build-process-skill");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../checks/build-process-skill"),
            &script,
        )
        .unwrap();
        let artifact = scripts.join("pisct-process");
        let sentinel = root.path().join("untouched");
        fs::write(&sentinel, b"preserve this").unwrap();
        if is_symlink {
            symlink(&sentinel, &artifact).unwrap();
        } else {
            fs::create_dir(&artifact).unwrap();
        }
        let invoked = root.path().join("cargo-invoked");
        let cargo = mock_bin.join("cargo");
        fs::write(
            &cargo,
            b"#!/bin/sh\n: > \"$PISCT_TEST_CARGO_MARKER\"\nexit 99\n",
        )
        .unwrap();
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
        let paths = env::join_paths(
            std::iter::once(mock_bin).chain(env::split_paths(&env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let result = Command::new("/bin/sh")
            .arg(script)
            .env("PATH", paths)
            .env("PISCT_TEST_CARGO_MARKER", &invoked)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("non-regular"));
        assert!(!invoked.exists(), "invalid output must block before Cargo");
        assert_eq!(fs::read(&sentinel).unwrap(), b"preserve this");
        assert_eq!(artifact.is_symlink(), is_symlink);
        assert!(artifact.is_dir() || artifact.is_symlink());
    }
}
