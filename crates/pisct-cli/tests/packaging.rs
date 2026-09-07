#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    env, fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output},
};

// Test doubles implement only the native build/probe contracts. The real Python
// entrypoint and shared helpers execute in an isolated source-shaped tree.
const CARGO: &str = r#"#!/usr/bin/env python3
import json, os, pathlib, shutil, signal, sys
root = pathlib.Path(os.environ['PISCT_TEST_ROOT'])
args = sys.argv[1:]
operation = args.pop(0)
def value(flag): return args[args.index(flag) + 1]
assert '--offline' in args and '--locked' in args
assert value('--manifest-path') == str(root / 'Cargo.toml')
target = pathlib.Path(value('--target-dir'))
assert target.parent.parent == pathlib.Path(os.environ['TMPDIR'])
assert target.parent.name.startswith('pisct-native-build-')
assert target.name == 'target'
with (root / 'cargo-log').open('a') as log:
    log.write(json.dumps({'operation':operation,'target':str(target)}) + '\n')
if operation == 'build':
    assert not target.exists()
    assert value('--target') == 'aarch64-apple-darwin'
    assert value('--profile') == 'native-release'
    assert [args[i+1] for i,x in enumerate(args) if x == '-p'] == ['pisct-cli','pisct-dashboard']
    assert [args[i+1] for i,x in enumerate(args) if x == '--bin'] == ['pisct','pisct-dashboard']
    assert os.environ['CARGO_INCREMENTAL'] == '0'
    for name in ['pisct','pisct-dashboard']:
        artifact = target / 'aarch64-apple-darwin/native-release' / name
        artifact.parent.mkdir(parents=True,exist_ok=True)
        shutil.copyfile(root / 'mock-artifact', artifact)
        artifact.chmod(0o755)
    mode = os.environ['PISCT_TEST_MODE']
    if mode == 'build-failure': sys.exit(17)
    for label, number in [('interrupt',signal.SIGINT),('terminate',signal.SIGTERM),('hangup',signal.SIGHUP)]:
        if mode == label: os.kill(os.getppid(),number)
elif operation == 'clean':
    assert '--target' not in args and '--profile' not in args
    shutil.rmtree(target)
else: raise AssertionError(operation)
"#;

const RUSTC: &str = r#"#!/bin/sh
set -eu
[ "$#" -eq 1 ] && [ "$1" = -vV ]
printf '%s\n' invoked >> "$PISCT_TEST_ROOT/rustc-log"
printf '%s\n' 'rustc test' 'host: aarch64-apple-darwin'
if [ "$PISCT_TEST_MODE" = rustc-failure ]; then exit 19; fi
"#;

const ARTIFACT: &str = r#"#!/bin/sh
set -eu
[ "$#" -eq 1 ]
name=${0##*/}
if [ "$PISCT_TEST_MODE" = probe-failure ]; then exit 23; fi
printf '%s %s\n' "$name" "$1" >> "$PISCT_TEST_ROOT/probe-log"
case "$1" in
    --help) printf 'Usage: %s [OPTIONS]\n' "$name" ;;
    --version)
        if [ "$PISCT_TEST_MODE" = wrong-version ]; then printf 'foreign 0.2.0\n'; exit 0; fi
        if [ "$PISCT_TEST_MODE" = surplus-output ]; then printf '%s 0.2.0\n\n' "$name"; exit 0; fi
        printf '%s 0.2.0\n' "$name" ;;
    *) exit 90 ;;
esac
"#;

struct Fixture {
    root: tempfile::TempDir,
}

fn copy_support(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "py")
        {
            fs::copy(entry.path(), destination.join(entry.file_name())).unwrap();
        }
    }
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            root: tempfile::tempdir_in(env::temp_dir().canonicalize().unwrap()).unwrap(),
        };
        let root = fixture.root.path();
        for directory in [
            root.join("checks"),
            root.join("bin"),
            root.join("mock-bin"),
            root.join("tmp/unrelated"),
            root.join("shared-target"),
        ] {
            fs::create_dir_all(directory).unwrap();
        }
        let checks = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../checks");
        fs::copy(checks.join("build-cli"), root.join("checks/build-cli")).unwrap();
        for name in ["release_lib", "lib"] {
            copy_support(&checks.join(name), &root.join("checks").join(name));
        }
        fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
        for name in ["pisct-cli", "pisct-dashboard"] {
            let directory = root.join("crates").join(name);
            fs::create_dir_all(&directory).unwrap();
            fs::write(
                directory.join("Cargo.toml"),
                format!("[package]\nname = '{name}'\nversion = '0.2.0'\n"),
            )
            .unwrap();
        }
        fs::write(root.join("mock-artifact"), ARTIFACT).unwrap();
        for (name, source) in [("cargo", CARGO), ("rustc", RUSTC)] {
            let path = root.join("mock-bin").join(name);
            fs::write(&path, source).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        for path in ["tmp/unrelated/sentinel", "shared-target/sentinel"] {
            fs::write(root.join(path), b"preserve this").unwrap();
        }
        fixture
    }
    fn bin(&self) -> PathBuf {
        self.root.path().join("bin")
    }
    fn command(&self, mode: &str) -> Command {
        let root = self.root.path();
        let paths = env::join_paths(
            std::iter::once(root.join("mock-bin"))
                .chain(env::split_paths(&env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let mut command = Command::new("python3");
        command
            .arg(root.join("checks/build-cli"))
            .env("PATH", paths)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("TMPDIR", root.join("tmp"))
            .env("CARGO_TARGET_DIR", root.join("shared-target"))
            .env("PISCT_TEST_ROOT", root)
            .env("PISCT_TEST_MODE", mode);
        command
    }
    fn assert_cleanup(&self) {
        let root = self.root.path();
        let remaining: Vec<_> = fs::read_dir(root.join("tmp"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(remaining, ["unrelated"]);
        for path in ["tmp/unrelated/sentinel", "shared-target/sentinel"] {
            assert_eq!(fs::read(root.join(path)).unwrap(), b"preserve this");
        }
        for entry in fs::read_dir(self.bin()).unwrap() {
            assert!(
                ["pisct", "pisct-dashboard"]
                    .iter()
                    .any(|name| entry.as_ref().unwrap().file_name() == *name)
            );
        }
    }
    fn assert_build_and_clean(&self) {
        let log = fs::read_to_string(self.root.path().join("cargo-log")).unwrap();
        let calls: Vec<serde_json::Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(calls.len(), 2, "{log}");
        assert_eq!(calls[0]["operation"], "build");
        assert_eq!(calls[1]["operation"], "clean");
        assert_eq!(calls[0]["target"], calls[1]["target"]);
        assert!(!Path::new(calls[0]["target"].as_str().unwrap()).exists());
    }
}

fn assert_status(output: &Output, code: i32) {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
}

#[test]
fn packaging_builds_and_probes_both_native_artifacts_before_publication() {
    for replacing in [false, true] {
        let fixture = Fixture::new();
        if replacing {
            for name in ["pisct", "pisct-dashboard"] {
                fs::write(fixture.bin().join(name), b"old artifact").unwrap();
            }
        } else {
            fs::remove_dir(fixture.bin()).unwrap();
        }
        assert_status(&fixture.command("success").output().unwrap(), 0);
        for name in ["pisct", "pisct-dashboard"] {
            assert_eq!(
                fs::read_to_string(fixture.bin().join(name)).unwrap(),
                ARTIFACT
            );
            assert_eq!(
                fs::metadata(fixture.bin().join(name))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o755
            );
        }
        assert_eq!(
            fs::read_to_string(fixture.root.path().join("probe-log")).unwrap(),
            "pisct --help\npisct --version\npisct-dashboard --help\npisct-dashboard --version\n"
        );
        fixture.assert_build_and_clean();
        fixture.assert_cleanup();
    }
}

#[test]
fn packaging_preserves_unsafe_destinations_and_unrelated_contents() {
    for invalid in [
        "artifact-directory",
        "artifact-symlink",
        "dangling-symlink",
        "bin-file",
        "bin-symlink",
    ] {
        let fixture = Fixture::new();
        let artifact = fixture.bin().join("pisct-dashboard");
        let sentinel = fixture.root.path().join("shared-target/sentinel");
        match invalid {
            "artifact-directory" => fs::create_dir(&artifact).unwrap(),
            "artifact-symlink" => symlink(&sentinel, &artifact).unwrap(),
            "dangling-symlink" => symlink(fixture.root.path().join("absent"), &artifact).unwrap(),
            "bin-file" => {
                fs::remove_dir(fixture.bin()).unwrap();
                fs::write(fixture.bin(), b"preserve this").unwrap();
            }
            "bin-symlink" => {
                fs::remove_dir(fixture.bin()).unwrap();
                symlink(fixture.root.path().join("shared-target"), fixture.bin()).unwrap();
            }
            _ => unreachable!(),
        }
        assert_status(&fixture.command("success").output().unwrap(), 1);
        assert_eq!(fs::read(sentinel).unwrap(), b"preserve this");
        match invalid {
            "artifact-directory" => assert!(artifact.is_dir()),
            "artifact-symlink" | "dangling-symlink" => assert!(artifact.is_symlink()),
            "bin-file" => assert_eq!(fs::read(fixture.bin()).unwrap(), b"preserve this"),
            "bin-symlink" => assert!(fixture.bin().is_symlink()),
            _ => unreachable!(),
        }
    }
}

#[test]
fn packaging_preserves_the_pair_and_cleans_owned_build_storage_on_failure_or_signal() {
    for (mode, code) in [
        ("build-failure", 1),
        ("probe-failure", 1),
        ("wrong-version", 1),
        ("surplus-output", 1),
        ("interrupt", 130),
        ("terminate", 143),
        ("hangup", 129),
    ] {
        let fixture = Fixture::new();
        for name in ["pisct", "pisct-dashboard"] {
            fs::write(fixture.bin().join(name), b"old artifact").unwrap();
        }
        assert_status(&fixture.command(mode).output().unwrap(), code);
        for name in ["pisct", "pisct-dashboard"] {
            assert_eq!(fs::read(fixture.bin().join(name)).unwrap(), b"old artifact");
        }
        fixture.assert_build_and_clean();
        fixture.assert_cleanup();
    }
}

#[test]
fn packaging_does_not_build_when_platform_probe_fails() {
    let fixture = Fixture::new();
    assert_status(&fixture.command("rustc-failure").output().unwrap(), 1);
    assert!(!fixture.root.path().join("cargo-log").exists());
    fixture.assert_cleanup();
}

#[test]
fn packaging_rejects_arguments_before_building() {
    let fixture = Fixture::new();
    assert_status(
        &fixture
            .command("success")
            .arg("unexpected")
            .output()
            .unwrap(),
        2,
    );
    assert!(!fixture.root.path().join("cargo-log").exists());
    assert!(!fixture.root.path().join("rustc-log").exists());
    fixture.assert_cleanup();
}
