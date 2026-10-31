use super::*;
use tempfile::TempDir;

fn fixture_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    #[cfg(windows)]
    let _ = (path, mode);
}

fn fixture() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fixture_mode(dir.path(), 0o755);
    let mut files = BTreeMap::new();
    for path in REQUIRED {
        files.insert(*path, b"payload\n".to_vec());
    }
    files.insert(
        ".codex-plugin/plugin.json",
        br#"{"name":"pisct","version":"1.2.3","skills":"./skills/"}"#.to_vec(),
    );
    files.insert("skills/example/SKILL.md", b"# Example\n".to_vec());
    files.insert("licenses/example/LICENSE", b"license\n".to_vec());
    let mut rows = Vec::new();
    for (path, bytes) in files {
        let output = dir.path().join(path);
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, &bytes).unwrap();
        let mode = if path.starts_with("bin/") {
            0o755
        } else {
            0o644
        };
        fixture_mode(&output, mode);
        rows.push(Payload {
            path: path.into(),
            size: bytes.len() as u64,
            sha256: digest(bytes.as_slice()).unwrap(),
            mode,
        });
    }
    let metadata = Metadata {
        schema_version: 1,
        source_commit: "a".repeat(40),
        target: TARGET.into(),
        bundle: Bundle {
            name: "pisct".into(),
            version: "1.2.3".into(),
        },
        components: serde_json::json!({
            "pisct-cli": "1.0.0",
            "pisct-commit": "1.0.0",
            "pisct-dashboard": "1.0.0",
            "pisct-db": "1.0.0",
            "pisct-host": "1.0.0",
            "pisct-ledger": "1.0.0",
            "pisct-process": "1.0.0",
        }),
        files: rows,
    };
    fs::write(
        dir.path().join(METADATA),
        serde_json::to_vec(&metadata).unwrap(),
    )
    .unwrap();
    fixture_mode(&dir.path().join(METADATA), 0o644);
    dir
}
fn archive(root: &Path, output: &Path, extra: Option<(&str, tar::EntryType)>) {
    let file = File::create(output).unwrap();
    let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
    let mut builder = tar::Builder::new(encoder);
    builder.mode(tar::HeaderMode::Deterministic);
    let stem = format!("pisct-1.2.3-{TARGET}");
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        let relative = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let name = if relative.is_empty() {
            stem.clone()
        } else {
            format!("{stem}/{relative}")
        };
        let mut header = tar::Header::new_gnu();
        let directory = path.is_dir();
        header.set_entry_type(if directory {
            tar::EntryType::Directory
        } else {
            tar::EntryType::Regular
        });
        header.set_mode(if directory || relative.starts_with("bin/") {
            0o755
        } else {
            0o644
        });
        header.set_size(if directory {
            0
        } else {
            fs::metadata(&path).unwrap().len()
        });
        header.set_cksum();
        if directory {
            builder
                .append_data(&mut header, name, std::io::empty())
                .unwrap();
            for entry in fs::read_dir(path).unwrap() {
                pending.push(entry.unwrap().path());
            }
        } else {
            builder
                .append_data(&mut header, name, File::open(path).unwrap())
                .unwrap();
        }
    }
    if let Some((path, kind)) = extra {
        let mut header = tar::Header::new_gnu();
        header.set_size(0);
        header.set_mode(0o644);
        header.set_entry_type(kind);
        if kind.is_symlink() || kind.is_hard_link() {
            header.set_link_name("README.md").unwrap();
        }
        header.set_cksum();
        builder
            .append_data(&mut header, path, std::io::empty())
            .unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap();
    let hash = digest(File::open(output).unwrap()).unwrap();
    fs::write(
        output.with_file_name(format!(
            "{}.sha256",
            output.file_name().unwrap().to_str().unwrap()
        )),
        format!(
            "{hash}  {}\n",
            output.file_name().unwrap().to_str().unwrap()
        ),
    )
    .unwrap();
}
#[test]
fn valid_tree_and_archive_preserve_complete_package() {
    let tree = fixture();
    let target = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let expected = validate_tree(tree.path()).unwrap();
    let file = target.path().join(format!("pisct-1.2.3-{TARGET}.tar.gz"));
    archive(tree.path(), &file, None);
    assert_eq!(validate_archive(&file, None).unwrap(), expected);
    assert_eq!(extract(&file, staging.path(), "1.2.3").unwrap(), expected);
    assert_eq!(
        fs::read(staging.path().join("README.md")).unwrap(),
        b"payload\n"
    );
    assert!(mode_matches(
        &fs::metadata(staging.path().join(BINARY_PATH)).unwrap(),
        0o755
    ));
}
#[test]
fn archive_and_directory_reject_semantically_invalid_manifest() {
    let tree = fixture();
    let bytes = br#"{"name":"other","version":"1.2.3","skills":"./skills/"}"#;
    fs::write(tree.path().join(".codex-plugin/plugin.json"), bytes).unwrap();
    let metadata_path = tree.path().join(METADATA);
    let mut record: Metadata = serde_json::from_slice(&fs::read(&metadata_path).unwrap()).unwrap();
    let row = record
        .files
        .iter_mut()
        .find(|row| row.path == ".codex-plugin/plugin.json")
        .unwrap();
    row.size = bytes.len() as u64;
    row.sha256 = digest(bytes.as_slice()).unwrap();
    fs::write(metadata_path, serde_json::to_vec(&record).unwrap()).unwrap();
    let target = tempfile::tempdir().unwrap();
    let file = target.path().join(format!("pisct-1.2.3-{TARGET}.tar.gz"));
    archive(tree.path(), &file, None);
    let tree_error = validate_tree(tree.path()).unwrap_err();
    let archive_error = validate_archive(&file, None).unwrap_err();
    assert_eq!(archive_error, tree_error);
    assert!(archive_error.contains("manifest"));
}
#[test]
fn corrupted_payload_and_foreign_entries_are_rejected() {
    let tree = fixture();
    fs::write(tree.path().join("README.md"), b"corrupt\n").unwrap();
    assert!(
        validate_tree(tree.path())
            .unwrap_err()
            .contains("hash mismatch")
    );
    let tree = fixture();
    fs::write(tree.path().join("foreign"), "extra").unwrap();
    assert!(
        validate_tree(tree.path())
            .unwrap_err()
            .contains("unexpected payload")
    );
}
#[test]
fn filesystem_links_and_extra_directories_are_rejected() {
    for hard in if cfg!(unix) {
        vec![false, true]
    } else {
        vec![true]
    } {
        let tree = fixture();
        let file = tree.path().join("README.md");
        fs::remove_file(&file).unwrap();
        if hard {
            fs::hard_link(tree.path().join("LICENSE"), &file).unwrap();
        } else {
            #[cfg(unix)]
            std::os::unix::fs::symlink(tree.path().join("LICENSE"), &file).unwrap();
        }
        assert!(validate_tree(tree.path()).unwrap_err().contains("linked"));
    }
    let tree = fixture();
    fs::create_dir(tree.path().join("empty-extra")).unwrap();
    assert!(
        validate_tree(tree.path())
            .unwrap_err()
            .contains("unexpected package directory")
    );
}
#[test]
fn malformed_metadata_is_rejected_before_payload_use() {
    let tree = fixture();
    let bytes = fs::read(tree.path().join(METADATA)).unwrap();
    for edit in ["duplicate", "case", "size", "mode", "version", "unknown"] {
        let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        match edit {
            "duplicate" => {
                let text = String::from_utf8(bytes.clone()).unwrap().replacen(
                    '{',
                    "{\"schemaVersion\":1,",
                    1,
                );
                assert!(
                    metadata(text.as_bytes())
                        .unwrap_err()
                        .contains("duplicate JSON key")
                );
                continue;
            }
            "case" => {
                let row = v["files"][1].clone();
                v["files"].as_array_mut().unwrap().push(row);
            }
            "size" => v["files"][0]["size"] = (MAX_BYTES + 1).into(),
            "mode" => v["files"][0]["mode"] = 0o777.into(),
            "version" => v["bundle"]["version"] = "01.2.3".into(),
            "unknown" => v["extra"] = true.into(),
            _ => unreachable!(),
        }
        assert!(
            metadata(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{edit}"
        );
    }
}

#[test]
fn component_metadata_does_not_restrict_package_acceptance() {
    for components in [
        None,
        Some(serde_json::json!({})),
        Some(serde_json::json!({"future-library": "development"})),
        Some(serde_json::json!({"pisct-cli": "not-a-version", "extra": 42})),
        Some(serde_json::json!({
            "pisct-cli": "1.0.0", "pisct-commit": "1.0.0",
            "pisct-dashboard": "1.0.0", "pisct-db": "1.0.0",
            "pisct-host": "1.0.0", "pisct-ledger": "1.0.0",
            "pisct-process": "1.0.0", "pisct-loc": "0.1.0",
        })),
    ] {
        let tree = fixture();
        let path = tree.path().join(METADATA);
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        if let Some(components) = components {
            value["components"] = components;
        } else {
            value.as_object_mut().unwrap().remove("components");
        }
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        let expected = validate_tree(tree.path()).expect("component metadata is informational");
        let download = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let file = download.path().join(format!("pisct-1.2.3-{TARGET}.tar.gz"));
        archive(tree.path(), &file, None);
        assert_eq!(validate_archive(&file, None).unwrap(), expected);
        assert_eq!(extract(&file, staging.path(), "1.2.3").unwrap(), expected);
    }
}
#[test]
fn archive_links_and_duplicate_paths_are_rejected_without_writes() {
    for (path, kind) in [
        (
            &format!("pisct-1.2.3-{TARGET}/link"),
            tar::EntryType::Symlink,
        ),
        (&format!("pisct-1.2.3-{TARGET}/link"), tar::EntryType::Link),
        (
            &format!("pisct-1.2.3-{TARGET}/README.md"),
            tar::EntryType::Regular,
        ),
        (
            &format!("pisct-1.2.3-{TARGET}/readme.md"),
            tar::EntryType::Regular,
        ),
    ] {
        let tree = fixture();
        let download = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let file = download.path().join(format!("pisct-1.2.3-{TARGET}.tar.gz"));
        archive(tree.path(), &file, Some((path, kind)));
        assert!(extract(&file, staging.path(), "1.2.3").is_err());
        assert!(fs::read_dir(staging.path()).unwrap().next().is_none());
    }
}
#[test]
fn checksum_and_version_mismatches_are_rejected() {
    let tree = fixture();
    let download = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let file = download.path().join(format!("pisct-1.2.3-{TARGET}.tar.gz"));
    archive(tree.path(), &file, None);
    assert!(
        extract(&file, staging.path(), "1.2.4")
            .unwrap_err()
            .contains("filename")
    );
    fs::write(
        file.with_file_name(&format!("pisct-1.2.3-{TARGET}.tar.gz.sha256")),
        format!("{}  pisct-1.2.3-{TARGET}.tar.gz\n", "0".repeat(64)),
    )
    .unwrap();
    assert!(
        extract(&file, staging.path(), "1.2.3")
            .unwrap_err()
            .contains("checksum mismatch")
    );
}
#[test]
fn unsafe_relative_paths_are_rejected() {
    for path in [
        "../escape",
        "/absolute",
        "ok/../escape",
        "ok//double",
        "ok/./dot",
        "ok\\windows",
        "ok/é",
    ] {
        assert!(safe_path(path).is_err());
    }
}

#[test]
fn foreign_targets_and_binary_names_are_rejected() {
    let tree = fixture();
    let path = tree.path().join(METADATA);
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    value["target"] = if TARGET == "x86_64-pc-windows-msvc" {
        "aarch64-apple-darwin".into()
    } else {
        "x86_64-pc-windows-msvc".into()
    };
    assert!(
        metadata(&serde_json::to_vec(&value).unwrap())
            .unwrap_err()
            .contains("target")
    );
    value["target"] = TARGET.into();
    let row = value["files"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["path"] == BINARY_PATH)
        .unwrap();
    row["path"] = if BINARY == "pisct.exe" {
        "bin/pisct".into()
    } else {
        "bin/pisct.exe".into()
    };
    assert!(metadata(&serde_json::to_vec(&value).unwrap()).is_err());
}

#[cfg(windows)]
#[test]
fn windows_junctions_are_rejected_before_following_the_directory() {
    let tree = fixture();
    let outside = tempfile::tempdir().unwrap();
    let redirected = tree.path().join("skills/example/redirected");
    let output = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(redirected.components().collect::<std::path::PathBuf>())
        .arg(outside.path().components().collect::<std::path::PathBuf>())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let error = validate_tree(tree.path()).unwrap_err();
    assert!(
        error.contains("directory") || error.contains("linked"),
        "{error}"
    );
    assert!(validate_tree(&redirected).unwrap_err().contains("root"));
    fs::remove_dir(redirected).unwrap();
    assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
}

#[test]
fn archive_traversal_is_rejected_before_extraction() {
    for malicious in [
        "../escape",
        "root\\..\\escape",
        "root/file:stream",
        "root/CON.txt",
        "root/trailing.",
    ] {
        let download = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        let file = download.path().join(format!("pisct-1.2.3-{TARGET}.tar.gz"));
        let encoder = flate2::write::GzEncoder::new(
            File::create(&file).unwrap(),
            flate2::Compression::fast(),
        );
        let mut builder = tar::Builder::new(encoder);
        builder.mode(tar::HeaderMode::Deterministic);
        let mut header = tar::Header::new_gnu();
        header.set_size(0);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        // A malicious header cannot be produced through Builder's checked path API.
        header.as_mut_bytes()[..malicious.len()].copy_from_slice(malicious.as_bytes());
        header.set_cksum();
        builder.append(&header, std::io::empty()).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        let hash = digest(File::open(&file).unwrap()).unwrap();
        fs::write(
            file.with_file_name(&format!("pisct-1.2.3-{TARGET}.tar.gz.sha256")),
            format!("{hash}  pisct-1.2.3-{TARGET}.tar.gz\n"),
        )
        .unwrap();
        assert!(
            extract(&file, staging.path(), "1.2.3")
                .unwrap_err()
                .contains("unsafe package path")
        );
        assert!(fs::read_dir(staging.path()).unwrap().next().is_none());
        assert!(!download.path().join("escape").exists());
    }
}

#[test]
#[ignore = "requires an explicitly selected published archive via PISCT_TEST_ARCHIVE"]
fn real_published_archive_extracts_with_the_native_validator() {
    let path = std::env::var_os("PISCT_TEST_ARCHIVE")
        .expect("PISCT_TEST_ARCHIVE must name a published archive");
    let path = Path::new(&path);
    let version = path
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix("pisct-")
        .unwrap()
        .strip_suffix(&format!("-{TARGET}.tar.gz"))
        .unwrap();
    let staging = tempfile::tempdir().unwrap();
    let result = extract(path, staging.path(), version).unwrap();
    assert_eq!(result.bundle.version, version);
    assert_eq!(validate_tree(staging.path()).unwrap(), result);
}

#[test]
fn finder_metadata_is_only_tolerated_in_installed_trees() {
    let tree = fixture();
    let expected = validate_tree(tree.path()).unwrap();
    fs::write(tree.path().join(".DS_Store"), b"Finder preferences").unwrap();
    fs::write(
        tree.path().join("skills/example/.DS_Store"),
        b"Finder preferences",
    )
    .unwrap();
    assert_eq!(validate_installed_tree(tree.path()).unwrap(), expected);
    assert!(validate_tree(tree.path()).is_err());
    let output = tempfile::tempdir().unwrap();
    let file = output.path().join(format!("pisct-1.2.3-{TARGET}.tar.gz"));
    archive(tree.path(), &file, None);
    assert!(validate_archive(&file, None).is_err());
    fs::write(tree.path().join("README.md"), b"corrupt\n").unwrap();
    assert!(
        validate_installed_tree(tree.path())
            .unwrap_err()
            .contains("hash mismatch")
    );
}
