#![cfg(windows)]

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows_permissions::{
    LocalBox, SecurityDescriptor,
    constants::{SeObjectType, SecurityInformation},
    utilities::current_process_sid,
    wrappers,
};

fn directory_handle(path: &Path) -> File {
    OpenOptions::new()
        .access_mode(0x8004_0000)
        .custom_flags(0x0020_0000 | 0x0200_0000)
        .open(path)
        .unwrap()
}

fn set_directory_acl(path: &Path, broaden: bool) {
    let sid = current_process_sid().unwrap();
    let extra = if broaden { "(A;;GW;;;WD)" } else { "" };
    let descriptor: LocalBox<SecurityDescriptor> =
        format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA){extra}")
            .parse()
            .unwrap();
    wrappers::SetSecurityInfo(
        &mut directory_handle(path),
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
        None,
        None,
        descriptor.dacl(),
        None,
    )
    .unwrap();
}

fn directory_acl(path: &Path) -> OsString {
    let descriptor = wrappers::GetSecurityInfo(
        &directory_handle(path),
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Dacl,
    )
    .unwrap();
    wrappers::ConvertSecurityDescriptorToStringSecurityDescriptor(
        &descriptor,
        SecurityInformation::Dacl,
    )
    .unwrap()
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn visit(root: &Path, path: &Path, entries: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_owned();
            if entry.file_type().unwrap().is_dir() {
                entries.insert(relative, None);
                visit(root, &path, entries);
            } else {
                entries.insert(relative, Some(fs::read(path).unwrap()));
            }
        }
    }
    let mut entries = BTreeMap::new();
    visit(root, root, &mut entries);
    entries
}

#[test]
fn update_rejects_a_broadened_application_parent_without_changing_files_or_acls() {
    let temporary = tempfile::tempdir().unwrap();
    let data = temporary.path().join("Local data 🦀");
    let application = data.join("pisct");
    let installer = application.join(".plugin-install");
    fs::create_dir_all(&installer).unwrap();
    set_directory_acl(&application, false);
    set_directory_acl(&installer, false);
    fs::write(
        installer.join("INSTALLER.json"),
        br#"{"schemaVersion":2,"owner":"pisct-release-installer"}"#,
    )
    .unwrap();
    fs::write(installer.join("install.lock"), b"").unwrap();
    fs::write(application.join("user-owned.txt"), b"preserve this file").unwrap();

    // The installer retains its protected DACL while its application parent
    // gains foreign mutation rights. Admission must inspect both directories.
    set_directory_acl(&application, true);
    let application_acl = directory_acl(&application);
    let installer_acl = directory_acl(&installer);
    let before = snapshot(&data);
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .current_dir(temporary.path())
        .env("LOCALAPPDATA", &data)
        .env("PATH", "")
        .args(["self", "update", "--check"])
        .output()
        .unwrap();

    assert_eq!(snapshot(&data), before, "rejected admission changed files");
    assert_eq!(directory_acl(&application), application_acl);
    assert_eq!(directory_acl(&installer), installer_acl);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("grants mutation outside the user, SYSTEM, and administrators"),
        "application parent must be rejected before marketplace discovery: {output:?}"
    );
}
