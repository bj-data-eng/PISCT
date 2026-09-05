use std::fs;

use super::*;

struct RepositoryFixture {
    _temporary: tempfile::TempDir,
    root: std::path::PathBuf,
}

impl RepositoryFixture {
    fn new() -> Self {
        let temporary = tempfile::tempdir().expect("isolated fixture");
        let root = temporary.path().canonicalize().expect("canonical root");
        fs::create_dir(root.join(".git")).expect("repository marker");
        fs::write(root.join("unrelated.txt"), b"keep this file").expect("unrelated file");
        Self {
            _temporary: temporary,
            root,
        }
    }

    fn destination(&self) -> std::path::PathBuf {
        self.root.join("plans/example/P01.md")
    }

    fn prepare_destination(&self, contents: &[u8]) {
        fs::create_dir_all(self.destination().parent().expect("parent"))
            .expect("destination directories");
        fs::write(self.destination(), contents).expect("destination contents");
    }

    fn assert_unrelated_unchanged(&self) {
        assert_eq!(
            fs::read(self.root.join("unrelated.txt")).expect("unrelated contents"),
            b"keep this file"
        );
        assert_eq!(
            fs::read_dir(self.root.join(".git"))
                .expect("administration entries")
                .count(),
            0
        );
    }
}

#[test]
fn absent_output_creates_only_fixed_directories_and_exact_bytes() {
    let repository = RepositoryFixture::new();
    let bytes = b"# Project\n*`P01/V01`*\n\n## 1 Scope\n\nExact source body.\n";
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), bytes)
            .expect("generated document"),
        WriteOutcome::Written
    );
    assert_eq!(fs::read(repository.destination()).expect("output"), bytes);
    let children: Vec<_> = fs::read_dir(repository.destination().parent().expect("parent"))
        .expect("output directory")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(children, ["P01.md"]);
    repository.assert_unrelated_unchanged();
}

#[test]
fn different_output_replaces_local_edits_without_retaining_old_bytes() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"local modifications must be replaced entirely");
    assert_eq!(
        write_generated(
            &repository.root,
            Path::new("plans/example/P01.md"),
            b"# Short\n"
        )
        .expect("replacement"),
        WriteOutcome::Written
    );
    assert_eq!(
        fs::read(repository.destination()).expect("output"),
        b"# Short\n"
    );
    repository.assert_unrelated_unchanged();
}

#[test]
fn identical_output_preserves_file_identity_and_modification_time() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"exact bytes\n");
    let before = fs::metadata(repository.destination()).expect("before metadata");
    assert_eq!(
        write_generated(
            &repository.root,
            Path::new("plans/example/P01.md"),
            b"exact bytes\n"
        )
        .expect("unchanged output"),
        WriteOutcome::Unchanged
    );
    let after = fs::metadata(repository.destination()).expect("after metadata");
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!((before.dev(), before.ino()), (after.dev(), after.ino()));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        assert_eq!(before.file_index(), after.file_index());
        assert_eq!(before.volume_serial_number(), after.volume_serial_number());
    }
    repository.assert_unrelated_unchanged();
}

#[test]
fn different_same_length_output_is_not_mistaken_for_identical_output() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"# Old\n");
    assert_eq!(
        write_generated(
            &repository.root,
            Path::new("plans/example/P01.md"),
            b"# New\n"
        )
        .expect("replacement"),
        WriteOutcome::Written
    );
    assert_eq!(fs::read(repository.destination()).unwrap(), b"# New\n");
}

#[test]
fn arbitrary_relative_and_absolute_outputs_are_rejected_without_creation() {
    let repository = RepositoryFixture::new();
    for relative in [
        "README.md",
        "plans/P01.md",
        "other/example/P01.md",
        "plans/example/../../P01.md",
        "plans/example/P01.md/child",
        "plans/example/arbitrary.md",
        "plans/.git/P01.md",
        "plans/example/P1.md",
        "plans/example/P00.md",
        "plans/example/P001.md",
        "plans/example/P01.txt",
        "plans/example/p01.md",
    ] {
        let error =
            write_generated(&repository.root, Path::new(relative), b"new").expect_err(relative);
        assert_eq!(error.kind(), WriteErrorKind::UnsafePath, "{relative}");
    }
    let error = write_generated(&repository.root, &repository.destination(), b"new")
        .expect_err("absolute destination");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert!(!repository.root.join("plans").exists());
    repository.assert_unrelated_unchanged();
}

#[test]
fn non_directory_parent_and_non_regular_output_remain_untouched() {
    let repository = RepositoryFixture::new();
    fs::write(repository.root.join("plans"), b"parent file").unwrap();
    let error = write_generated(&repository.root, Path::new("plans/example/P01.md"), b"new")
        .expect_err("file parent");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert_eq!(
        fs::read(repository.root.join("plans")).unwrap(),
        b"parent file"
    );

    let second = RepositoryFixture::new();
    fs::create_dir_all(second.destination()).unwrap();
    let error = write_generated(&second.root, Path::new("plans/example/P01.md"), b"new")
        .expect_err("directory destination");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert!(second.destination().is_dir());
}

#[test]
fn nested_repository_marker_blocks_replacement_without_touching_its_content() {
    for directory in ["plans", "plans/example"] {
        let repository = RepositoryFixture::new();
        repository.prepare_destination(b"old");
        let marker = repository.root.join(directory).join(".git");
        fs::write(&marker, b"gitdir: elsewhere\n").unwrap();
        let error = write_generated(&repository.root, Path::new("plans/example/P01.md"), b"new")
            .expect_err("nested repository");
        assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
        assert_eq!(fs::read(repository.destination()).unwrap(), b"old");
        assert_eq!(fs::read(marker).unwrap(), b"gitdir: elsewhere\n");
    }
}

#[test]
fn multiply_linked_destination_cannot_mutate_either_link() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"shared content");
    let alias = repository.root.join("alias.md");
    fs::hard_link(repository.destination(), &alias).unwrap();
    let error = write_generated(&repository.root, Path::new("plans/example/P01.md"), b"new")
        .expect_err("hard linked output");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert_eq!(
        fs::read(repository.destination()).unwrap(),
        b"shared content"
    );
    assert_eq!(fs::read(alias).unwrap(), b"shared content");
}

#[cfg(unix)]
#[test]
fn symbolic_link_components_cannot_redirect_any_output() {
    use std::os::unix::fs::symlink;

    for destination_link in [false, true] {
        let repository = RepositoryFixture::new();
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("P01.md");
        fs::write(&outside_file, b"outside content").unwrap();
        if destination_link {
            fs::create_dir_all(repository.destination().parent().unwrap()).unwrap();
            symlink(&outside_file, repository.destination()).unwrap();
        } else {
            fs::create_dir(repository.root.join("plans")).unwrap();
            symlink(outside.path(), repository.root.join("plans/example")).unwrap();
        }
        let error = write_generated(&repository.root, Path::new("plans/example/P01.md"), b"new")
            .expect_err("symbolic link output");
        assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
        assert_eq!(fs::read(outside_file).unwrap(), b"outside content");
    }
}

#[cfg(unix)]
#[test]
fn symbolic_link_registered_root_is_rejected_before_creation() {
    use std::os::unix::fs::symlink;

    let repository = RepositoryFixture::new();
    let aliases = tempfile::tempdir().unwrap();
    let alias = aliases.path().join("repository");
    symlink(&repository.root, &alias).unwrap();
    let error =
        write_generated(&alias, Path::new("plans/example/P01.md"), b"new").expect_err("root alias");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert!(!repository.root.join("plans").exists());
}

#[test]
fn preparation_failure_preserves_original_and_removes_owned_temporary() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let error = write_with_hook(
        &repository.root,
        Path::new("plans/example/P01.md"),
        b"new",
        |point| {
            if point == WritePoint::BeforeReplacement {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "injected before replacement",
                ))
            } else {
                Ok(())
            }
        },
    )
    .expect_err("injected failure");
    assert_eq!(error.kind(), WriteErrorKind::Io);
    assert_eq!(
        error
            .source()
            .unwrap()
            .downcast_ref::<io::Error>()
            .unwrap()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_eq!(fs::read(repository.destination()).unwrap(), b"old");
    assert_eq!(
        fs::read_dir(repository.destination().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
    repository.assert_unrelated_unchanged();
}

#[test]
fn post_replacement_failure_retains_new_file_and_exact_retry_is_unchanged() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let error = write_with_hook(
        &repository.root,
        Path::new("plans/example/P01.md"),
        b"new",
        |point| {
            if point == WritePoint::AfterReplacement {
                Err(io::Error::other("injected after replacement"))
            } else {
                Ok(())
            }
        },
    )
    .expect_err("unknown acknowledgement");
    assert_eq!(error.kind(), WriteErrorKind::OutcomeUnknown);
    assert_eq!(
        error.source().unwrap().to_string(),
        "injected after replacement"
    );
    assert_eq!(fs::read(repository.destination()).unwrap(), b"new");
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), b"new")
            .expect("exact retry"),
        WriteOutcome::Unchanged
    );
    assert_eq!(
        fs::read_dir(repository.destination().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn concurrent_destination_edit_is_preserved_and_stops_replacement() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let error = write_with_hook(
        &repository.root,
        Path::new("plans/example/P01.md"),
        b"new",
        |point| {
            if point == WritePoint::BeforeReplacement {
                fs::write(repository.destination(), b"concurrent user's replacement")?;
            }
            Ok(())
        },
    )
    .expect_err("concurrent destination change");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert_eq!(
        fs::read(repository.destination()).unwrap(),
        b"concurrent user's replacement"
    );
    assert_eq!(
        fs::read_dir(repository.destination().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
}

#[cfg(unix)]
#[test]
fn renamed_destination_directory_keeps_original_and_reclaims_owned_temporary() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let parent = repository.destination().parent().unwrap().to_path_buf();
    let moved = repository.root.join("plans/moved");
    let error = write_with_hook(
        &repository.root,
        Path::new("plans/example/P01.md"),
        b"new",
        |point| {
            if point == WritePoint::BeforeReplacement {
                fs::rename(&parent, &moved)?;
                fs::create_dir(&parent)?;
                fs::write(parent.join("P01.md"), b"replacement directory's file")?;
            }
            Ok(())
        },
    )
    .expect_err("parent directory replacement");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert_eq!(fs::read(moved.join("P01.md")).unwrap(), b"old");
    assert_eq!(
        fs::read(parent.join("P01.md")).unwrap(),
        b"replacement directory's file"
    );
    assert_eq!(fs::read_dir(&moved).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
}

#[test]
fn generated_content_larger_than_comparison_buffer_is_streamed_exactly() {
    let repository = RepositoryFixture::new();
    let mut old = vec![b'a'; 20_000];
    repository.prepare_destination(&old);
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), &old)
            .expect("unchanged large output"),
        WriteOutcome::Unchanged
    );
    old[16_384] = b'b';
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), &old)
            .expect("large output changed late"),
        WriteOutcome::Written
    );
    assert_eq!(fs::read(repository.destination()).unwrap(), old);
}

#[test]
fn empty_output_is_valid_and_unchanged_after_creation() {
    let repository = RepositoryFixture::new();
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), b"")
            .expect("empty output"),
        WriteOutcome::Written
    );
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), b"")
            .expect("unchanged empty output"),
        WriteOutcome::Unchanged
    );
}

#[test]
fn similarly_named_unowned_temporary_is_never_swept() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let unowned = repository
        .destination()
        .parent()
        .unwrap()
        .join(".pisct-generation-existing");
    fs::write(&unowned, b"another operation owns this").unwrap();
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), b"new")
            .expect("generated document"),
        WriteOutcome::Written
    );
    assert_eq!(fs::read(unowned).unwrap(), b"another operation owns this");
}

#[test]
fn unknown_temporary_identity_is_a_cleanup_blocker_and_not_a_delete_target() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let parent = repository.destination().parent().unwrap().to_path_buf();
    let moved = parent.join("moved-owned-temporary");
    let mut substituted = None;
    let error = write_with_hook(
        &repository.root,
        Path::new("plans/example/P01.md"),
        b"new",
        |point| {
            if point == WritePoint::BeforeReplacement {
                let temporary = fs::read_dir(&parent)?
                    .map(|entry| entry.map(|entry| entry.path()))
                    .collect::<io::Result<Vec<_>>>()?
                    .into_iter()
                    .find(|path| {
                        path.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with(".pisct-generation-")
                    })
                    .expect("owned temporary exists before replacement");
                fs::rename(&temporary, &moved)?;
                fs::write(&temporary, b"unrelated replacement at temporary name")?;
                substituted = Some(temporary);
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "primary preparation failure",
                ));
            }
            Ok(())
        },
    )
    .expect_err("cleanup cannot find its original identity");
    assert_eq!(error.kind(), WriteErrorKind::CleanupUnknown);
    assert_eq!(
        error.source().unwrap().to_string(),
        "primary preparation failure"
    );
    assert!(
        error
            .cleanup
            .as_ref()
            .unwrap()
            .source
            .to_string()
            .contains("exact file")
    );
    assert!(
        error
            .to_string()
            .contains("plans/example/.pisct-generation-")
    );
    assert_eq!(fs::read(repository.destination()).unwrap(), b"old");
    assert_eq!(fs::read(moved).unwrap(), b"new");
    assert_eq!(
        fs::read(substituted.unwrap()).unwrap(),
        b"unrelated replacement at temporary name"
    );
}

#[test]
fn same_length_temporary_edit_is_rejected_before_replacing_original() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let parent = repository.destination().parent().unwrap().to_path_buf();
    let error = write_with_hook(
        &repository.root,
        Path::new("plans/example/P01.md"),
        b"new",
        |point| {
            if point == WritePoint::BeforeReplacement {
                let temporary = fs::read_dir(&parent)?
                    .map(|entry| entry.map(|entry| entry.path()))
                    .collect::<io::Result<Vec<_>>>()?
                    .into_iter()
                    .find(|path| {
                        path.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with(".pisct-generation-")
                    })
                    .expect("owned temporary");
                fs::write(temporary, b"bad")?;
            }
            Ok(())
        },
    )
    .expect_err("changed temporary content");
    assert_eq!(error.kind(), WriteErrorKind::UnsafePath);
    assert_eq!(fs::read(repository.destination()).unwrap(), b"old");
    assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
}

#[test]
fn same_length_post_replacement_edit_reports_outcome_uncertainty() {
    let repository = RepositoryFixture::new();
    repository.prepare_destination(b"old");
    let error = write_with_hook(
        &repository.root,
        Path::new("plans/example/P01.md"),
        b"new",
        |point| {
            if point == WritePoint::AfterReplacement {
                fs::write(repository.destination(), b"bad")?;
            }
            Ok(())
        },
    )
    .expect_err("changed replacement content");
    assert_eq!(error.kind(), WriteErrorKind::OutcomeUnknown);
    assert_eq!(fs::read(repository.destination()).unwrap(), b"bad");
    assert_eq!(
        write_generated(&repository.root, Path::new("plans/example/P01.md"), b"new")
            .expect("exact guarded request may refresh the file"),
        WriteOutcome::Written
    );
}
