#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    env, fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[derive(Clone, Copy)]
struct Package {
    entrypoint: &'static str,
    name: &'static str,
    skill: &'static str,
}

const PACKAGES: [Package; 2] = [
    Package {
        entrypoint: "build-process-skill",
        name: "pisct-process",
        skill: "process",
    },
    Package {
        entrypoint: "build-commit-skill",
        name: "pisct-commit",
        skill: "git-commits",
    },
];

// Cargo and rustc are test doubles; every assertion observes the packaging
// entrypoints' behavior, including the build contract and cleanup scope.
const CARGO: &str = r#"#!/bin/sh
set -eu
operation=$1
shift
offline=0
locked=0
manifest=
target_dir=
native=
profile=
package=
while [ "$#" -ne 0 ]; do
    case "$1" in
        --offline) offline=1; shift ;;
        --locked) locked=1; shift ;;
        --manifest-path) manifest=$2; shift 2 ;;
        --target-dir) target_dir=$2; shift 2 ;;
        --target) native=$2; shift 2 ;;
        --profile) profile=$2; shift 2 ;;
        -p) package=$2; shift 2 ;;
        *) exit 90 ;;
    esac
done
[ "$offline:$locked" = 1:1 ]
[ "$manifest" = "$PISCT_TEST_ROOT/Cargo.toml" ]
case "$target_dir" in
    "$TMPDIR/$PISCT_TEST_PACKAGE-build."*/target) ;;
    *) exit 91 ;;
esac
printf '%s\n%s\n' "$operation" "$target_dir" >> "$PISCT_TEST_ROOT/cargo-log"
case "$operation" in
    build)
        [ ! -e "$target_dir" ]
        [ "$native" = pisct-test-native ]
        [ "$profile" = process-skill ]
        [ "$package" = "$PISCT_TEST_PACKAGE" ]
        [ "$CARGO_INCREMENTAL" = 0 ]
        mkdir -p "$target_dir/$native/$profile"
        cp "$PISCT_TEST_ROOT/mock-artifact" "$target_dir/$native/$profile/$package"
        case "$PISCT_TEST_MODE" in
            build-failure) exit 17 ;;
            interrupt) kill -INT "$PPID" ;;
            terminate) kill -TERM "$PPID" ;;
            hangup) kill -HUP "$PPID" ;;
        esac
        ;;
    clean)
        [ -z "$native$profile$package" ]
        artifact_dir="$target_dir/pisct-test-native/process-skill"
        rm -- "$artifact_dir/$PISCT_TEST_PACKAGE"
        rmdir -- "$artifact_dir" "$target_dir/pisct-test-native" "$target_dir"
        ;;
    *) exit 92 ;;
esac
"#;

const RUSTC: &str = r#"#!/bin/sh
set -eu
[ "$#" -eq 1 ] && [ "$1" = -vV ]
printf '%s\n' invoked >> "$PISCT_TEST_ROOT/rustc-log"
printf '%s\n' 'rustc test' 'host: pisct-test-native'
if [ "$PISCT_TEST_MODE" = rustc-failure ]; then exit 19; fi
"#;

const ARTIFACT: &str = r#"#!/bin/sh
set -eu
[ "$#" -eq 1 ] && [ "$1" = --version ]
if [ "$PISCT_TEST_MODE" = probe-failure ]; then exit 23; fi
printf '%s\n' "$0" >> "$PISCT_TEST_ROOT/probe-log"
printf '%s 0.1.0\n' "$PISCT_TEST_PACKAGE"
"#;

struct Fixture {
    root: tempfile::TempDir,
    package: Package,
}

impl Fixture {
    fn new(package: Package) -> Self {
        let fixture = Self {
            root: tempfile::tempdir_in(env::temp_dir().canonicalize().unwrap()).unwrap(),
            package,
        };
        let root = fixture.root.path();
        for directory in [
            root.join("checks"),
            fixture.scripts(),
            root.join("mock-bin"),
            root.join("tmp/unrelated"),
            root.join("shared-target"),
        ] {
            fs::create_dir_all(directory).unwrap();
        }
        for filename in [package.entrypoint, "package-native-skill"] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../checks")
                    .join(filename),
                root.join("checks").join(filename),
            )
            .unwrap();
        }
        fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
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

    fn scripts(&self) -> PathBuf {
        self.root
            .path()
            .join("skills")
            .join(self.package.skill)
            .join("scripts")
    }

    fn artifact(&self) -> PathBuf {
        self.scripts().join(self.package.name)
    }

    fn command(&self, mode: &str) -> Command {
        let root = self.root.path();
        let paths = env::join_paths(
            std::iter::once(root.join("mock-bin"))
                .chain(env::split_paths(&env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let mut command = Command::new("/bin/sh");
        command
            .arg(root.join("checks").join(self.package.entrypoint))
            .env("PATH", paths)
            .env("TMPDIR", root.join("tmp"))
            .env("CARGO_TARGET_DIR", root.join("shared-target"))
            .env("PISCT_TEST_ROOT", root)
            .env("PISCT_TEST_PACKAGE", self.package.name)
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
        for entry in fs::read_dir(self.scripts()).unwrap() {
            assert_eq!(entry.unwrap().file_name(), self.package.name);
        }
    }

    fn assert_build_and_clean(&self) {
        let log = fs::read_to_string(self.root.path().join("cargo-log")).unwrap();
        let lines: Vec<_> = log.lines().collect();
        assert_eq!(lines.len(), 4, "{log}");
        assert_eq!(lines[0], "build");
        assert_eq!(lines[2], "clean");
        assert_eq!(
            lines[1], lines[3],
            "cleanup must use the exact owned target"
        );
        assert!(!Path::new(lines[1]).exists());
        assert_eq!(
            fs::read_to_string(self.root.path().join("rustc-log")).unwrap(),
            "invoked\n"
        );
    }
}

fn assert_status(result: &Output, code: i32) {
    assert_eq!(result.status.code(), Some(code), "{result:?}");
}

#[test]
fn packaging_builds_both_native_mappings_and_atomically_replaces_regular_files() {
    for package in PACKAGES {
        for replace_existing in [false, true] {
            let fixture = Fixture::new(package);
            if replace_existing {
                fs::write(fixture.artifact(), b"old artifact").unwrap();
            } else {
                fs::remove_dir(fixture.scripts()).unwrap();
            }
            let result = fixture.command("success").output().unwrap();
            assert_status(&result, 0);
            assert_eq!(fs::read_to_string(fixture.artifact()).unwrap(), ARTIFACT);
            let metadata = fs::symlink_metadata(fixture.artifact()).unwrap();
            assert!(metadata.is_file());
            assert_eq!(metadata.permissions().mode() & 0o777, 0o755);
            let probes = fs::read_to_string(fixture.root.path().join("probe-log")).unwrap();
            let probes: Vec<_> = probes.lines().map(Path::new).collect();
            assert_eq!(probes.len(), 2);
            assert_eq!(probes[0].parent(), Some(fixture.scripts().as_path()));
            assert_ne!(probes[0], fixture.artifact());
            assert_eq!(probes[1], fixture.artifact());
            fixture.assert_build_and_clean();
            fixture.assert_cleanup();
        }
    }
}

#[test]
fn packaging_rejects_nonregular_destinations_before_starting_a_build() {
    for package in PACKAGES {
        for invalid in [
            "artifact-directory",
            "artifact-symlink",
            "dangling-symlink",
            "scripts-file",
            "scripts-symlink",
            "skill-symlink",
        ] {
            let fixture = Fixture::new(package);
            let sentinel = fixture.root.path().join("shared-target/sentinel");
            match invalid {
                "artifact-directory" => fs::create_dir(fixture.artifact()).unwrap(),
                "artifact-symlink" => symlink(&sentinel, fixture.artifact()).unwrap(),
                "dangling-symlink" => {
                    symlink(fixture.root.path().join("absent"), fixture.artifact()).unwrap()
                }
                "scripts-file" => {
                    fs::remove_dir(fixture.scripts()).unwrap();
                    fs::write(fixture.scripts(), b"preserve this directory-path file").unwrap();
                }
                "scripts-symlink" => {
                    fs::remove_dir(fixture.scripts()).unwrap();
                    symlink(fixture.root.path().join("shared-target"), fixture.scripts()).unwrap();
                }
                "skill-symlink" => {
                    fs::remove_dir(fixture.scripts()).unwrap();
                    let skill = fixture.scripts().parent().unwrap().to_path_buf();
                    fs::remove_dir(&skill).unwrap();
                    symlink(fixture.root.path().join("shared-target"), skill).unwrap();
                }
                _ => unreachable!(),
            }
            let result = fixture.command("success").output().unwrap();
            assert_status(&result, 1);
            assert!(!fixture.root.path().join("cargo-log").exists());
            assert!(!fixture.root.path().join("rustc-log").exists());
            assert_eq!(fs::read(sentinel).unwrap(), b"preserve this");
            match invalid {
                "artifact-directory" => assert!(fixture.artifact().is_dir()),
                "artifact-symlink" | "dangling-symlink" => assert!(fixture.artifact().is_symlink()),
                "scripts-file" => assert_eq!(
                    fs::read(fixture.scripts()).unwrap(),
                    b"preserve this directory-path file"
                ),
                "scripts-symlink" => assert!(fixture.scripts().is_symlink()),
                "skill-symlink" => assert!(fixture.scripts().parent().unwrap().is_symlink()),
                _ => unreachable!(),
            }
        }
    }
}

#[test]
fn packaging_cleans_build_and_staging_on_failure_or_signal() {
    for package in PACKAGES {
        for (mode, code) in [
            ("build-failure", 17),
            ("probe-failure", 23),
            ("interrupt", 130),
            ("terminate", 143),
            ("hangup", 129),
        ] {
            let fixture = Fixture::new(package);
            fs::write(fixture.artifact(), b"old artifact").unwrap();
            let result = fixture.command(mode).output().unwrap();
            assert_status(&result, code);
            assert_eq!(fs::read(fixture.artifact()).unwrap(), b"old artifact");
            fixture.assert_build_and_clean();
            fixture.assert_cleanup();
        }
    }
}

#[test]
fn packaging_cleans_empty_build_directory_when_native_target_probe_fails() {
    for package in PACKAGES {
        let fixture = Fixture::new(package);
        fs::write(fixture.artifact(), b"old artifact").unwrap();
        let result = fixture.command("rustc-failure").output().unwrap();
        assert_status(&result, 19);
        assert_eq!(fs::read(fixture.artifact()).unwrap(), b"old artifact");
        assert!(!fixture.root.path().join("cargo-log").exists());
        assert_eq!(
            fs::read_to_string(fixture.root.path().join("rustc-log")).unwrap(),
            "invoked\n"
        );
        fixture.assert_cleanup();
    }
}

#[test]
fn packaging_entrypoints_reject_arguments_before_building() {
    for package in PACKAGES {
        let fixture = Fixture::new(package);
        let result = fixture
            .command("success")
            .arg("unexpected")
            .output()
            .unwrap();
        assert_status(&result, 2);
        assert!(!fixture.root.path().join("cargo-log").exists());
        assert!(!fixture.root.path().join("rustc-log").exists());
        fixture.assert_cleanup();
    }
}
