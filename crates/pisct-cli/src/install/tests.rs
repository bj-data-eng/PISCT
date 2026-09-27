use super::receipt::Temporary;
use super::*;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

#[path = "single_binary_tests.rs"]
mod single_binary;

struct Fixture {
    _temp: tempfile::TempDir,
    config: Config,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temporary home");
        let home = temp.path().canonicalize().expect("canonical home");
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).expect("home permissions");
        let source = home.join("source");
        fs::write(&source, b"first executable").expect("source bytes");
        fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).expect("executable source");
        Self {
            _temp: temp,
            config: Config {
                path: Some(home.join(".local/bin").into_os_string()),
                home,
                source,
                state: None,
                lock_timeout: Duration::from_millis(40),
                interruption: None,
            },
        }
    }

    fn target(&self) -> PathBuf {
        self.config.home.join(".local/bin/pisct")
    }
}

#[test]
fn empty_home_installs_executable_and_repeated_identical_install_preserves_inode() {
    let fixture = Fixture::new();
    assert_eq!(
        run(&fixture.config, false).expect("initial install"),
        Change::Installed
    );
    assert_eq!(
        fs::read(fixture.target()).expect("installed bytes"),
        b"first executable"
    );
    let first = fs::metadata(fixture.target()).expect("installed metadata");
    assert_ne!(first.permissions().mode() & 0o111, 0);
    assert_eq!(
        run(&fixture.config, false).expect("repeat install"),
        Change::Unchanged
    );
    assert_eq!(
        fs::metadata(fixture.target())
            .expect("repeat metadata")
            .ino(),
        first.ino()
    );
}

#[test]
fn recognized_update_and_repeated_uninstall_leave_stable_lock() {
    let fixture = Fixture::new();
    run(&fixture.config, false).expect("initial install");
    fs::write(&fixture.config.source, b"second executable").expect("new source");
    assert_eq!(
        run(&fixture.config, false).expect("update"),
        Change::Updated
    );
    assert_eq!(
        fs::read(fixture.target()).expect("updated bytes"),
        b"second executable"
    );
    assert_eq!(
        run(&fixture.config, true).expect("uninstall"),
        Change::Uninstalled
    );
    assert!(!fixture.target().exists());
    assert_eq!(
        run(&fixture.config, true).expect("repeated uninstall"),
        Change::Unchanged
    );
    assert!(
        fixture
            .config
            .home
            .join(".local/state/pisct/install.lock")
            .is_file()
    );
}

fn receipt_path(fixture: &Fixture) -> PathBuf {
    fixture
        .config
        .home
        .join(".local/state/pisct/ownership.json")
}

fn pending_name(fixture: &Fixture) -> String {
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path(fixture)).expect("receipt bytes"))
            .expect("receipt JSON");
    value["pending"]["temporary"]
        .as_str()
        .expect("pending temporary")
        .to_owned()
}

#[test]
fn unreceipted_identical_existing_bytes_are_never_adopted_or_removed() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.target().parent().expect("bin directory")).expect("bin directory");
    fs::copy(&fixture.config.source, fixture.target()).expect("foreign executable");
    let inode = fs::metadata(fixture.target())
        .expect("foreign metadata")
        .ino();
    for uninstall in [false, true] {
        assert!(matches!(
            run(&fixture.config, uninstall),
            Err(Error::ForeignFile(_))
        ));
        assert_eq!(
            fs::metadata(fixture.target())
                .expect("preserved executable")
                .ino(),
            inode
        );
    }
    assert!(!receipt_path(&fixture).exists());
}

#[test]
fn externally_replaced_identical_bytes_preserve_foreign_inode() {
    let fixture = Fixture::new();
    run(&fixture.config, false).expect("install");
    let foreign = fixture.config.home.join("foreign");
    fs::copy(&fixture.config.source, &foreign).expect("identical foreign executable");
    let inode = fs::metadata(&foreign).expect("foreign metadata").ino();
    fs::rename(&foreign, fixture.target()).expect("external replacement");
    for uninstall in [false, true] {
        assert!(matches!(
            run(&fixture.config, uninstall),
            Err(Error::ForeignFile(_))
        ));
        assert_eq!(
            fs::metadata(fixture.target())
                .expect("preserved executable")
                .ino(),
            inode
        );
    }
}

#[test]
fn modified_recognized_executable_is_preserved() {
    let fixture = Fixture::new();
    run(&fixture.config, false).expect("install");
    fs::write(fixture.target(), b"external modification").expect("external modification");
    assert!(matches!(
        run(&fixture.config, true),
        Err(Error::ForeignFile(_))
    ));
    assert_eq!(
        fs::read(fixture.target()).expect("preserved bytes"),
        b"external modification"
    );
}

#[test]
fn symlink_hardlink_and_nonregular_targets_are_preserved() {
    for kind in ["symlink", "hardlink", "directory"] {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.target().parent().expect("bin parent")).expect("bin directory");
        match kind {
            "symlink" => std::os::unix::fs::symlink(&fixture.config.source, fixture.target())
                .expect("target symlink"),
            "hardlink" => {
                fs::hard_link(&fixture.config.source, fixture.target()).expect("target hardlink")
            }
            _ => fs::create_dir(fixture.target()).expect("directory target"),
        }
        assert!(
            run(&fixture.config, false).is_err(),
            "{kind} must be rejected"
        );
        assert!(
            fs::symlink_metadata(fixture.target()).is_ok(),
            "{kind} must remain"
        );
        assert_eq!(
            fs::read(&fixture.config.source).expect("source preserved"),
            b"first executable"
        );
    }
}

#[test]
fn controlled_symlink_parent_and_group_writable_parent_are_rejected() {
    for redirected in [true, false] {
        let fixture = Fixture::new();
        fs::create_dir(fixture.config.home.join(".local")).expect("local parent");
        let bin = fixture.target().parent().expect("bin parent").to_owned();
        if redirected {
            let destination = fixture.config.home.join("other");
            fs::create_dir(&destination).expect("other directory");
            std::os::unix::fs::symlink(destination, &bin).expect("redirected bin");
        } else {
            fs::create_dir(&bin).expect("bin directory");
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o770)).expect("unsafe bin mode");
        }
        assert!(run(&fixture.config, false).is_err());
        assert!(!fixture.target().exists());
    }
}

#[test]
fn canonical_home_anchor_is_allowed_but_relative_home_or_state_is_rejected() {
    let mut fixture = Fixture::new();
    let alias = fixture.config.home.join("home-alias");
    std::os::unix::fs::symlink(&fixture.config.home, &alias).expect("home alias");
    fixture.config.home = alias;
    assert_eq!(
        run(&fixture.config, false).expect("canonical home install"),
        Change::Installed
    );
    fixture.config.state = Some(PathBuf::from("relative-state"));
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::InvalidEnvironment(_))
    ));
    fixture.config.state = None;
    fixture.config.home = PathBuf::from("relative-home");
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::InvalidEnvironment(_))
    ));
}

#[test]
fn interruption_before_rename_recovers_exact_temporary_and_preserves_unknown_files() {
    let mut fixture = Fixture::new();
    fixture.config.interruption = Some(Checkpoint::BeforeRename);
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::Interrupted(Checkpoint::BeforeRename))
    ));
    assert!(!fixture.target().exists());
    let temporary = fixture.target().with_file_name(pending_name(&fixture));
    assert!(temporary.is_file());
    let unknown = fixture.target().with_file_name(".pisct-install-unknown");
    fs::write(&unknown, b"unowned temporary").expect("unknown file");
    fixture.config.interruption = None;
    assert_eq!(
        run(&fixture.config, false).expect("retry"),
        Change::Installed
    );
    assert!(!temporary.exists());
    assert_eq!(
        fs::read(unknown).expect("unknown file preserved"),
        b"unowned temporary"
    );
}

#[test]
fn interrupted_update_after_rename_is_finalized_without_replacing_again() {
    let mut fixture = Fixture::new();
    run(&fixture.config, false).expect("initial install");
    fs::write(&fixture.config.source, b"updated executable").expect("new source");
    fixture.config.interruption = Some(Checkpoint::AfterRename);
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::Interrupted(Checkpoint::AfterRename))
    ));
    assert_eq!(
        fs::read(fixture.target()).expect("already replaced bytes"),
        b"updated executable"
    );
    let inode = fs::metadata(fixture.target())
        .expect("replaced metadata")
        .ino();
    fixture.config.interruption = None;
    assert_eq!(
        run(&fixture.config, false).expect("recovery"),
        Change::Updated
    );
    assert_eq!(
        fs::metadata(fixture.target())
            .expect("recovered metadata")
            .ino(),
        inode
    );
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path(&fixture)).expect("final receipt"))
            .expect("receipt JSON");
    assert!(value["pending"].is_null());
    assert_eq!(
        run(&fixture.config, true).expect("recognized uninstall"),
        Change::Uninstalled
    );
}

#[test]
fn interrupted_uninstall_is_reconciled_by_repeating_the_same_command() {
    let mut fixture = Fixture::new();
    run(&fixture.config, false).expect("initial install");
    fixture.config.interruption = Some(Checkpoint::AfterUnlink);
    assert!(matches!(
        run(&fixture.config, true),
        Err(Error::Interrupted(Checkpoint::AfterUnlink))
    ));
    assert!(!fixture.target().exists());
    assert!(receipt_path(&fixture).exists());
    fixture.config.interruption = None;
    assert_eq!(
        run(&fixture.config, true).expect("repeat uninstall"),
        Change::Unchanged
    );
    assert!(!receipt_path(&fixture).exists());
}

#[test]
fn changed_recorded_temporary_is_never_cleaned_up() {
    let mut fixture = Fixture::new();
    fixture.config.interruption = Some(Checkpoint::BeforeRename);
    assert!(run(&fixture.config, false).is_err());
    let temporary = fixture.target().with_file_name(pending_name(&fixture));
    let foreign = fixture.config.home.join("foreign-stage");
    fs::copy(&temporary, &foreign).expect("foreign identical temporary");
    let inode = fs::metadata(&foreign).expect("foreign metadata").ino();
    fs::rename(foreign, &temporary).expect("external stage replacement");
    fixture.config.interruption = None;
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::ForeignFile(_))
    ));
    assert_eq!(
        fs::metadata(temporary)
            .expect("foreign temporary preserved")
            .ino(),
        inode
    );
    assert!(!fixture.target().exists());
}

#[test]
fn foreign_target_appearing_during_interruption_is_preserved() {
    let mut fixture = Fixture::new();
    fixture.config.interruption = Some(Checkpoint::BeforeRename);
    assert!(run(&fixture.config, false).is_err());
    fs::write(fixture.target(), b"new foreign target").expect("new target");
    fixture.config.interruption = None;
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::ForeignFile(_))
    ));
    assert_eq!(
        fs::read(fixture.target()).expect("foreign target preserved"),
        b"new foreign target"
    );
}

#[test]
fn absent_publication_never_overwrites_a_target_that_appeared() {
    let fixture = Fixture::new();
    let directory = Directory::open(&fixture.config.home, false).expect("fixture directory");
    fs::write(fixture.config.home.join("stage"), b"staged").expect("stage");
    fs::write(fixture.config.home.join("destination"), b"foreign").expect("foreign destination");
    assert!(directory.rename("stage", "destination", true).is_err());
    assert_eq!(
        fs::read(fixture.config.home.join("destination")).expect("foreign bytes"),
        b"foreign"
    );
    assert_eq!(
        fs::read(fixture.config.home.join("stage")).expect("stage bytes"),
        b"staged"
    );
}

#[test]
fn strict_malformed_oversized_and_unsafe_receipts_preserve_installed_bytes() {
    for corruption in [
        "malformed",
        "missing",
        "unknown",
        "duplicate",
        "oversized",
        "traversal",
        "permissions",
    ] {
        let mut fixture = Fixture::new();
        fixture.config.interruption = Some(Checkpoint::BeforeRename);
        assert!(run(&fixture.config, false).is_err());
        let path = receipt_path(&fixture);
        let original = fs::read(&path).expect("pending receipt");
        let mut value: serde_json::Value =
            serde_json::from_slice(&original).expect("valid receipt");
        let bytes = match corruption {
            "malformed" => b"not json".to_vec(),
            "missing" => {
                value.as_object_mut().expect("object").remove("current");
                serde_json::to_vec(&value).expect("missing field JSON")
            }
            "unknown" => {
                value["unknown"] = true.into();
                serde_json::to_vec(&value).expect("unknown field JSON")
            }
            "duplicate" => {
                let mut bytes = b"{\"version\":1,".to_vec();
                bytes.extend_from_slice(&original[1..]);
                bytes
            }
            "oversized" => vec![b' '; 4097],
            "traversal" => {
                value["pending"]["temporary"] = "../../source".into();
                serde_json::to_vec(&value).expect("traversal JSON")
            }
            _ => original,
        };
        fs::write(&path, &bytes).expect("corrupt receipt");
        if corruption == "permissions" {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644))
                .expect("insecure receipt");
        }
        fixture.config.interruption = None;
        assert!(
            matches!(run(&fixture.config, false), Err(Error::InvalidReceipt)),
            "{corruption}"
        );
        assert_eq!(fs::read(&path).expect("preserved invalid receipt"), bytes);
        assert!(!fixture.target().exists());
    }
}

#[test]
fn lock_contention_has_a_bounded_error_and_reuses_the_stable_lock() {
    let fixture = Fixture::new();
    run(&fixture.config, false).expect("initial install");
    let directory = Directory::open(&fixture.config.home.join(".local/state/pisct"), false)
        .expect("state directory");
    let held = lock(&directory, Duration::from_millis(40)).expect("held lock");
    let inode = held.metadata().expect("lock metadata").ino();
    let start = Instant::now();
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::LockTimeout)
    ));
    assert!(start.elapsed() < Duration::from_secs(2));
    drop(held);
    assert_eq!(
        run(&fixture.config, false).expect("released lock retry"),
        Change::Unchanged
    );
    assert_eq!(
        fs::metadata(directory.path.join("install.lock"))
            .expect("persistent lock")
            .ino(),
        inode
    );
}

#[test]
fn healthy_unchanged_hook_is_quiet_and_path_diagnostics_do_not_execute_candidates() {
    let mut fixture = Fixture::new();
    run(&fixture.config, false).expect("initial install");
    assert!(
        diagnostics::message(&fixture.config, Change::Unchanged, false, true)
            .expect("healthy hook")
            .is_none()
    );
    fixture.config.path = None;
    let missing = diagnostics::message(&fixture.config, Change::Unchanged, false, true)
        .expect("missing PATH")
        .expect("warning");
    assert!(missing.contains("PATH does not resolve"));
    let shadow = fixture.config.home.join("shadow\nfolder");
    fs::create_dir(&shadow).expect("shadow folder");
    let marker = fixture.config.home.join("should-not-exist");
    fs::write(
        shadow.join("pisct"),
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .expect("shadow executable");
    fs::set_permissions(shadow.join("pisct"), fs::Permissions::from_mode(0o700))
        .expect("shadow permissions");
    fixture.config.path = Some(
        std::env::join_paths([shadow, fixture.target().parent().expect("bin").to_owned()])
            .expect("PATH"),
    );
    let shadowed = diagnostics::message(&fixture.config, Change::Unchanged, false, true)
        .expect("shadowed PATH")
        .expect("warning");
    assert!(shadowed.contains("PATH resolves"));
    assert!(shadowed.contains("shadow\\nfolder"));
    assert!(!shadowed.contains('\n'));
    assert!(!marker.exists());
}

#[test]
fn failure_before_pending_receipt_cleans_the_exact_staged_executable() {
    let mut fixture = Fixture::new();
    fixture.config.interruption = Some(Checkpoint::BeforePending);
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::Interrupted(Checkpoint::BeforePending))
    ));
    assert!(!fixture.target().exists());
    assert!(!receipt_path(&fixture).exists());
    assert_eq!(
        fs::read_dir(fixture.target().parent().expect("bin directory"))
            .expect("bin entries")
            .count(),
        0
    );
    fixture.config.interruption = None;
    assert_eq!(
        run(&fixture.config, false).expect("retry"),
        Change::Installed
    );
}

#[test]
fn failure_before_record_publication_preserves_prior_receipt_and_cleans_record_temporary() {
    let fixture = Fixture::new();
    run(&fixture.config, false).expect("initial install");
    let directory = Directory::open(
        receipt_path(&fixture).parent().expect("state directory"),
        false,
    )
    .expect("state directory");
    let before = fs::read(receipt_path(&fixture)).expect("initial receipt bytes");
    let mut stored = StoredReceipt::load(&directory).expect("receipt");
    stored.interrupt_before_publish = true;
    let receipt = stored.receipt.clone();
    assert!(matches!(
        stored.store(&directory, receipt),
        Err(Error::Interrupted(Checkpoint::BeforeRecordPublish))
    ));
    assert_eq!(
        fs::read(receipt_path(&fixture)).expect("preserved receipt"),
        before
    );
    let mut entries: Vec<_> = fs::read_dir(&directory.path)
        .expect("state entries")
        .map(|entry| entry.expect("state entry").file_name())
        .collect();
    entries.sort();
    assert_eq!(entries, ["install.lock", "ownership.json"]);
}

#[test]
fn cleanup_refuses_and_reports_a_replaced_temporary() {
    let fixture = Fixture::new();
    let directory = Directory::open(&fixture.config.home, false).expect("fixture directory");
    let mut temporary = Temporary::new(&directory, receipt::TEMP_PREFIX).expect("temporary guard");
    temporary
        .file
        .write_all(b"owned temporary")
        .expect("owned bytes");
    let foreign = fixture.config.home.join("foreign-temporary");
    fs::write(&foreign, b"foreign temporary").expect("foreign bytes");
    let path = directory.path.join(&temporary.name);
    fs::rename(foreign, &path).expect("external replacement");
    let error = temporary.failure(Error::InvalidEnvironment("injected operation failure"));
    assert!(matches!(error, Error::Cleanup { .. }));
    assert!(error.to_string().contains("temporary cleanup also failed"));
    assert_eq!(
        fs::read(path).expect("preserved foreign temporary"),
        b"foreign temporary"
    );
}

#[test]
fn ownership_digest_uses_the_standard_sha256_value() {
    let fixture = Fixture::new();
    fs::write(&fixture.config.source, b"abc").expect("known source bytes");
    run(&fixture.config, false).expect("install");
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path(&fixture)).expect("receipt"))
            .expect("receipt JSON");
    assert_eq!(
        value["current"]["sha256"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn failed_recovery_sync_preserves_ownership_until_an_unchanged_retry() {
    for pending in [false, true] {
        let mut fixture = Fixture::new();
        if pending {
            fixture.config.interruption = Some(Checkpoint::BeforeRename);
            assert!(run(&fixture.config, false).is_err());
            let temporary = fixture.target().with_file_name(pending_name(&fixture));
            fs::remove_file(temporary).expect("prior uncertain temporary removal");
        } else {
            run(&fixture.config, false).expect("initial install");
            fs::remove_file(fixture.target()).expect("prior uncertain executable removal");
        }
        let before = fs::read(receipt_path(&fixture)).expect("ownership before recovery");
        fixture.config.interruption = Some(Checkpoint::RecoverySync);
        assert!(
            matches!(
                run(&fixture.config, true),
                Err(Error::Io {
                    action: "sync installation directory",
                    ..
                })
            ),
            "pending={pending}"
        );
        assert_eq!(
            fs::read(receipt_path(&fixture)).expect("ownership retained after sync failure"),
            before
        );
        fixture.config.interruption = None;
        assert_eq!(
            run(&fixture.config, true).expect("unchanged retry"),
            Change::Unchanged
        );
        assert!(!receipt_path(&fixture).exists());
        assert!(!fixture.target().exists());
    }
}

#[test]
fn group_or_other_writable_home_is_rejected_before_creating_installation_state() {
    for mode in [0o770, 0o1777] {
        let fixture = Fixture::new();
        fs::set_permissions(&fixture.config.home, fs::Permissions::from_mode(mode))
            .expect("writable home");
        assert!(matches!(
            run(&fixture.config, false),
            Err(Error::UnsafePath(_))
        ));
        assert!(!fixture.config.home.join(".local").exists());
        fs::set_permissions(&fixture.config.home, fs::Permissions::from_mode(0o700))
            .expect("restore fixture home");
    }
}

// Model a persisted receipt written before the filesystem was renumbered.
fn renumber_receipt_devices(fixture: &Fixture) {
    fn renumber(value: &mut serde_json::Value) {
        if let Some(object) = value.as_object_mut() {
            if let Some(device) = object.get_mut("device") {
                *device = (device.as_u64().unwrap() ^ 1).into();
            }
            for child in object.values_mut() {
                renumber(child);
            }
        }
    }
    let path = receipt_path(fixture);
    let mut value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    renumber(&mut value);
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
}

#[test]
fn device_renumbering_preserves_install_update_and_uninstall_ownership() {
    let fixture = Fixture::new();
    run(&fixture.config, false).unwrap();
    let inode = fs::metadata(fixture.target()).unwrap().ino();
    renumber_receipt_devices(&fixture);
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
    assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), inode);
    renumber_receipt_devices(&fixture);
    fs::write(&fixture.config.source, b"updated executable").unwrap();
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
    assert_eq!(fs::read(fixture.target()).unwrap(), b"updated executable");
    renumber_receipt_devices(&fixture);
    assert_eq!(run(&fixture.config, true).unwrap(), Change::Uninstalled);
    assert!(!fixture.target().exists());
}

#[test]
fn device_renumbering_recovers_before_and_after_executable_publication() {
    for checkpoint in [Checkpoint::BeforeRename, Checkpoint::AfterRename] {
        let mut fixture = Fixture::new();
        run(&fixture.config, false).unwrap();
        fs::write(&fixture.config.source, b"updated executable").unwrap();
        fixture.config.interruption = Some(checkpoint);
        assert!(matches!(
            run(&fixture.config, false),
            Err(Error::Interrupted(_))
        ));
        let temporary = fixture.target().with_file_name(pending_name(&fixture));
        renumber_receipt_devices(&fixture);
        fixture.config.interruption = None;
        assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
        assert_eq!(fs::read(fixture.target()).unwrap(), b"updated executable");
        assert!(!temporary.exists());
        assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
    }
}

#[test]
fn device_renumbering_does_not_adopt_replaced_or_modified_executables() {
    for replacement in [false, true] {
        let fixture = Fixture::new();
        run(&fixture.config, false).unwrap();
        renumber_receipt_devices(&fixture);
        if replacement {
            fs::rename(fixture.target(), fixture.target().with_extension("saved")).unwrap();
            fs::copy(&fixture.config.source, fixture.target()).unwrap();
        } else {
            fs::write(fixture.target(), b"other executable").unwrap();
        }
        let bytes = fs::read(fixture.target()).unwrap();
        for uninstall in [false, true] {
            assert!(matches!(
                run(&fixture.config, uninstall),
                Err(Error::ForeignFile(_))
            ));
            assert_eq!(fs::read(fixture.target()).unwrap(), bytes);
        }
    }
}

#[test]
fn device_renumbering_does_not_adopt_a_replaced_pending_executable() {
    let mut fixture = Fixture::new();
    fixture.config.interruption = Some(Checkpoint::BeforeRename);
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::Interrupted(_))
    ));
    let temporary = fixture.target().with_file_name(pending_name(&fixture));
    fs::rename(&temporary, temporary.with_extension("saved")).unwrap();
    fs::copy(&fixture.config.source, &temporary).unwrap();
    renumber_receipt_devices(&fixture);
    fixture.config.interruption = None;
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::ForeignFile(_))
    ));
    assert_eq!(fs::read(temporary).unwrap(), b"first executable");
    assert!(!fixture.target().exists());
}

#[test]
fn in_operation_identity_checks_still_reject_a_different_device() {
    let fixture = Fixture::new();
    run(&fixture.config, false).unwrap();
    renumber_receipt_devices(&fixture);
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path(&fixture)).unwrap()).unwrap();
    let identity: Identity = serde_json::from_value(value["current"].clone()).unwrap();
    let bin = Directory::open(fixture.target().parent().unwrap(), false).unwrap();
    assert!(matches!(
        require_identity(&bin, CLI, Some(&identity)),
        Err(Error::ForeignFile(_))
    ));
    assert!(matches!(
        remove_exact(&bin, CLI, &identity),
        Err(Error::ForeignFile(_))
    ));
    assert_eq!(fs::read(fixture.target()).unwrap(), b"first executable");
}
