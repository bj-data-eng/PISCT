//! Recoverable managed marketplace replacement. Codex owns registration and trust.
use super::package::{self, Metadata};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;
const OWNER: &str = "pisct-release-installer";

pub(super) struct Installed {
    pub(super) version: String,
    pub(super) pending: Option<String>,
    pub(super) pending_package: Option<PathBuf>,
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
// Inventories use slash-separated package paths on every native platform.
fn portable_path(path: &Path) -> Result<String> {
    path.components()
        .map(|part| match part {
            std::path::Component::Normal(name) => name
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| "non-UTF8 managed path".to_owned()),
            _ => Err("managed inventory path must be relative and normalized".into()),
        })
        .collect::<Result<Vec<_>>>()
        .map(|parts| parts.join("/"))
}
#[cfg(test)]
fn private_temp() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    {
        use windows_permissions::{
            LocalBox, SecurityDescriptor,
            constants::{SeObjectType, SecurityInformation},
            utilities::current_process_sid,
            wrappers,
        };
        let sid = current_process_sid().unwrap();
        let descriptor: LocalBox<SecurityDescriptor> =
            format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")
                .parse()
                .unwrap();
        let mut file = OpenOptions::new()
            .access_mode(0x8004_0000)
            .custom_flags(0x0200_0000)
            .open(temp.path())
            .unwrap();
        wrappers::SetSecurityInfo(
            &mut file,
            SeObjectType::SE_FILE_OBJECT,
            SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
            None,
            None,
            descriptor.dacl(),
            None,
        )
        .unwrap();
    }
    temp
}
#[cfg(test)]
fn file_identity(path: &Path) -> (u64, u64) {
    #[cfg(unix)]
    {
        let metadata = fs::metadata(path).unwrap();
        (metadata.dev(), metadata.ino())
    }
    #[cfg(windows)]
    {
        let file = File::open(path).unwrap();
        let info = winapi_util::file::information(&file).unwrap();
        (info.volume_serial_number(), info.file_index())
    }
}
fn ensure(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}
fn regular(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(error)?;
    ensure(
        package::regular_file(path, &m)?,
        &format!("expected an unlinked regular file: {}", path.display()),
    )
}
fn directory(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path).map_err(error)?;
    ensure(
        metadata.is_dir() && !package::redirected(&metadata),
        &format!("expected a regular directory: {}", path.display()),
    )
}
fn read_json(path: &Path) -> Result<Value> {
    regular(path)?;
    ensure(
        fs::metadata(path).map_err(error)?.len() < 16 * 1024 * 1024,
        "managed metadata exceeds size limit",
    )?;
    serde_json::from_slice(&fs::read(path).map_err(error)?).map_err(error)
}
fn sync(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        File::open(path).and_then(|f| f.sync_all()).map_err(error)
    }
    #[cfg(windows)]
    {
        crate::install::sync_directory(path)
    }
}
fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path.parent().ok_or("missing journal parent")?;
    use std::io::Write;
    let temporary = path.with_extension("json.tmp");
    if temporary.try_exists().map_err(error)? {
        regular(&temporary)?;
        fs::remove_file(&temporary).map_err(error)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(error)?;
    file.write_all(&serde_json::to_vec(value).map_err(error)?)
        .map_err(error)?;
    file.sync_all().map_err(error)?;
    fs::rename(&temporary, path).map_err(error)?;
    sync(parent)
}
fn base_path() -> Result<PathBuf> {
    #[cfg(unix)]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME is missing")?;
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or(home.join(".local/share"));
        ensure(data.is_absolute(), "application data path must be absolute")?;
        Ok(data.join("pisct/.plugin-install"))
    }
    #[cfg(windows)]
    {
        let data = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or("LOCALAPPDATA is missing")?;
        ensure(data.is_absolute(), "LOCALAPPDATA must be absolute")?;
        Ok(data.join("pisct/.plugin-install"))
    }
}
fn base() -> Result<PathBuf> {
    let base = base_path()?;
    for ancestor in base.ancestors() {
        directory(ancestor)?;
    }
    #[cfg(windows)]
    {
        crate::install::verify_owned_directory(base.parent().ok_or("missing installer parent")?)?;
        crate::install::verify_owned_directory(&base)?;
    }
    ensure(
        read_json(&base.join("INSTALLER.json"))? == json!({"schemaVersion":2,"owner":OWNER}),
        "unrecognized installer ownership; use a managed PISCT installation",
    )?;
    #[cfg(unix)]
    {
        let m = fs::metadata(&base).map_err(error)?;
        ensure(
            m.uid() == rustix::process::getuid().as_raw() && m.mode() & 0o022 == 0,
            "installer directory must be user-owned and not group/world writable",
        )?;
    }
    let allowed = [
        "INSTALLER.json",
        "install.lock",
        "stage",
        "rollback",
        "transaction.json",
        "transaction.json.tmp",
    ];
    for entry in fs::read_dir(&base).map_err(error)? {
        let entry = entry.map_err(error)?;
        if package::finder_metadata(&entry.path())? {
            continue;
        }
        ensure(
            allowed.iter().any(|n| entry.file_name() == OsStr::new(n)),
            "unexpected files in installer directory",
        )?;
        ensure(
            !entry.file_type().map_err(error)?.is_symlink(),
            "symlink in installer state",
        )?;
    }
    base.canonicalize().map_err(error)
}
fn command_json(args: &[&OsStr]) -> Result<Value> {
    let args: Vec<OsString> = args.iter().map(|a| a.to_os_string()).collect();
    let output = super::command(OsStr::new("codex"), &args)?;
    serde_json::from_slice(&output.stdout).map_err(error)
}
fn registered_path_matches(reported: &Path, expected: &Path) -> bool {
    #[cfg(unix)]
    {
        reported == expected
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        // Registration is checked after promotion, when both directories must
        // exist. Codex may remove Rust's verbatim prefix when reporting them.
        // Reject network/device paths before any filesystem access, and reject
        // redirection before canonicalization can erase its provenance.
        let canonical = |path: &Path| {
            if !path.is_absolute()
                || !matches!(path.components().next(), Some(Component::Prefix(prefix))
                    if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
                || path
                    .components()
                    .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
                || path
                    .ancestors()
                    .any(|ancestor| directory(ancestor).is_err())
            {
                return None;
            }
            path.canonicalize().ok()
        };
        canonical(reported)
            .zip(canonical(expected))
            .is_some_and(|(reported, expected)| reported == expected)
    }
}
fn local_source_matches(source: &Value, root: &Path) -> bool {
    #[cfg(unix)]
    {
        source == &json!({"source":"local","path":root.join("plugins/pisct")})
    }
    #[cfg(windows)]
    {
        source.as_object().is_some_and(|source| {
            source.len() == 2
                && source.get("source").is_some_and(|kind| kind == "local")
                && source
                    .get("path")
                    .and_then(Value::as_str)
                    .is_some_and(|path| {
                        registered_path_matches(Path::new(path), &root.join("plugins/pisct"))
                    })
        })
    }
}
fn codex_state(root: &Path, require_enabled: bool) -> Result<String> {
    let markets = command_json(&[
        OsStr::new("plugin"),
        OsStr::new("marketplace"),
        OsStr::new("list"),
        OsStr::new("--json"),
    ])?;
    let plugins = command_json(&[
        OsStr::new("plugin"),
        OsStr::new("list"),
        OsStr::new("--json"),
    ])?;
    let markets = markets["marketplaces"]
        .as_array()
        .ok_or("unexpected Codex marketplace response")?;
    let ours: Vec<_> = markets.iter().filter(|v| v["name"] == "pisct").collect();
    ensure(
        ours.len() == 1
            && ours[0]["root"]
                .as_str()
                .is_some_and(|p| registered_path_matches(Path::new(p), root)),
        "PISCT marketplace is not the managed local installation",
    )?;
    let plugins = plugins["installed"]
        .as_array()
        .ok_or("unexpected Codex plugin response")?;
    let ours: Vec<_> = plugins
        .iter()
        .filter(|v| {
            v["name"] == "pisct"
                || v["pluginId"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("pisct@"))
        })
        .collect();
    ensure(ours.len() == 1, "expected exactly one managed PISCT plugin")?;
    let plugin = ours[0];
    ensure(
        plugin["pluginId"] == "pisct@pisct"
            && plugin["installed"] == true
            && local_source_matches(&plugin["source"], root),
        "PISCT plugin has an unrecognized installation source",
    )?;
    ensure(
        !require_enabled || plugin["enabled"] == true,
        "Codex did not enable the updated plugin",
    )?;
    plugin["version"]
        .as_str()
        .map(str::to_owned)
        .ok_or("missing installed plugin version".into())
}
fn marketplace() -> Value {
    json!({"name":"pisct","interface":{"displayName":"PISCT"},"plugins":[{"name":"pisct","source":{"source":"local","path":"./plugins/pisct"},"policy":{"installation":"AVAILABLE","authentication":"ON_INSTALL"},"category":"Developer Tools"}]})
}
fn entries(path: &Path, allowed: &[&str]) -> Result<()> {
    directory(path)?;
    let mut names = Vec::new();
    for entry in fs::read_dir(path).map_err(error)? {
        let entry = entry.map_err(error)?;
        if !package::finder_metadata(&entry.path())? {
            names.push(entry.file_name());
        }
    }
    ensure(
        names.len() == allowed.len()
            && names
                .iter()
                .all(|n| allowed.iter().any(|a| n == OsStr::new(a))),
        &format!("unexpected managed files: {}", path.display()),
    )
}
fn validate_market(path: &Path) -> Result<Metadata> {
    entries(path, &[".agents", "plugins"])?;
    entries(&path.join(".agents"), &["plugins"])?;
    entries(&path.join(".agents/plugins"), &["marketplace.json"])?;
    entries(&path.join("plugins"), &["pisct"])?;
    ensure(
        read_json(&path.join(".agents/plugins/marketplace.json"))? == marketplace(),
        "managed marketplace definition changed",
    )?;
    package::validate_installed_tree(&path.join("plugins/pisct"))
}
fn metadata_value(metadata: &Metadata) -> Result<Value> {
    serde_json::to_value(metadata).map_err(error)
}
fn matches(path: &Path, expected: &Value) -> Result<()> {
    ensure(
        metadata_value(&validate_market(path)?)? == *expected,
        "managed package differs from transaction; preserve files and inspect the conflict",
    )
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    schema_version: u32,
    phase: String,
    old: Value,
    target: Value,
}
fn journal(base: &Path) -> Result<Option<Journal>> {
    let path = base.join("transaction.json");
    if !path.try_exists().map_err(error)? {
        return Ok(None);
    }
    let journal: Journal = serde_json::from_value(read_json(&path)?).map_err(error)?;
    ensure(
        journal.schema_version == 3
            && ["preparing", "prepared", "complete"].contains(&journal.phase.as_str()),
        "unrecognized installer transaction",
    )?;
    Ok(Some(journal))
}
pub(super) fn installed() -> Result<Installed> {
    let base = base()?;
    let root = base
        .parent()
        .ok_or("missing installer parent")?
        .join("marketplace");
    let recovery = journal(&base)?;
    ensure(
        recovery.as_ref().is_none_or(|j| !j.old.is_null()),
        "unfinished fresh installation must be resumed with self install",
    )?;
    let version = if root.exists() {
        codex_state(&root, false)?
    } else {
        missing_source_version(
            &base,
            recovery
                .as_ref()
                .ok_or("missing managed source without recovery journal")?,
        )?
    };
    let pending = recovery
        .as_ref()
        .and_then(|j| j.target["bundle"]["version"].as_str().map(str::to_owned));
    let pending_package = recovery.as_ref().and_then(|journal| {
        [root.join("plugins/pisct"), base.join("stage/plugins/pisct")]
            .into_iter()
            .find(|path| {
                package::validate_installed_tree(path)
                    .and_then(|m| metadata_value(&m))
                    .is_ok_and(|m| m == journal.target)
            })
    });
    if let Some(journal) = recovery {
        if root.exists() {
            let value = metadata_value(&validate_market(&root)?)?;
            ensure(
                value == journal.old || value == journal.target,
                "current package conflicts with update journal",
            )?;
        } else {
            matches(&base.join("rollback"), &journal.old)?;
        }
    } else {
        validate_market(&root)?;
    }
    Ok(Installed {
        version,
        pending,
        pending_package,
    })
}
struct Lock(File);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
fn lock(base: &Path) -> Result<Lock> {
    let path = base.join("install.lock");
    regular(&path)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    #[cfg(windows)]
    options.custom_flags(0x0020_0000);
    let file = options.open(&path).map_err(error)?;
    file.try_lock()
        .map_err(|e| format!("another installer holds the update lock: {e}"))?;
    let temporary = base.join("transaction.json.tmp");
    if temporary.try_exists().map_err(error)? {
        regular(&temporary)?;
        fs::remove_file(temporary).map_err(error)?;
    }
    Ok(Lock(file))
}
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    directory(from)?;
    fs::create_dir(to).map_err(error)?;
    for entry in fs::read_dir(from).map_err(error)? {
        let entry = entry.map_err(error)?;
        let source = entry.path();
        if package::finder_metadata(&source)? {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.file_type().map_err(error)?.is_dir() {
            copy_tree(&source, &target)?;
        } else {
            regular(&source)?;
            let copying = target.with_file_name(format!(
                "{}.copying",
                target
                    .file_name()
                    .ok_or("missing payload name")?
                    .to_string_lossy()
            ));
            fs::copy(&source, &copying).map_err(error)?;
            #[cfg(unix)]
            let durable_copy = File::open(&copying);
            #[cfg(windows)]
            let durable_copy = OpenOptions::new().write(true).open(&copying);
            durable_copy.and_then(|f| f.sync_all()).map_err(error)?;
            fs::rename(copying, target).map_err(error)?;
        }
    }
    sync(to)
}
fn promote(base: &Path, journal: &Journal) -> Result<()> {
    let current = base
        .parent()
        .ok_or("missing installer parent")?
        .join("marketplace");
    let rollback = base.join("rollback");
    let stage = base.join("stage");
    if journal.old.is_null() {
        ensure(
            !rollback.exists(),
            "unexpected rollback in fresh installation",
        )?;
        if current.exists() {
            matches(&current, &journal.target)?;
            ensure(!stage.exists(), "unexpected stage after fresh promotion")?;
        } else {
            matches(&stage, &journal.target)?;
            fs::rename(&stage, &current).map_err(error)?;
            sync(base)?;
            sync(base.parent().ok_or("missing installer parent")?)?;
        }
        return Ok(());
    }
    if rollback.exists() {
        matches(&rollback, &journal.old)?;
    }
    if current.exists() {
        let value = metadata_value(&validate_market(&current)?)?;
        if value == journal.target {
            if stage.exists() {
                ensure(
                    journal.old == journal.target && !rollback.exists(),
                    "unexpected staged package after promotion",
                )?;
                matches(&stage, &journal.target)?;
                fs::remove_dir_all(&stage).map_err(error)?;
                sync(base)?;
            }
            return Ok(());
        }
        ensure(
            value == journal.old && !rollback.exists(),
            "unexpected current/rollback update state",
        )?;
        matches(&stage, &journal.target)?;
        fs::rename(&current, &rollback).map_err(error)?;
        sync(base)?;
        sync(base.parent().ok_or("missing installer parent")?)?;
    }
    matches(&rollback, &journal.old)?;
    matches(&stage, &journal.target)?;
    fs::rename(stage, current).map_err(error)?;
    sync(base)?;
    sync(base.parent().ok_or("missing installer parent")?)
}
pub(super) fn apply(staged: &Path, metadata: &Metadata) -> Result<()> {
    let base = base()?;
    let guard = lock(&base)?;
    let current = base
        .parent()
        .ok_or("missing installer parent")?
        .join("marketplace");
    let staged = staged.to_path_buf();
    ensure(
        metadata_value(&package::validate_installed_tree(&staged)?)? == metadata_value(metadata)?,
        "staged package metadata changed",
    )?;
    let staged = if !current.exists() {
        let recovery = journal(&base)?.ok_or("missing managed source without recovery journal")?;
        missing_source_version(&base, &recovery)?;
        ensure(
            recovery.target == metadata_value(metadata)?,
            "unfinished update must use exact same release",
        )?;
        let source_was_stage = staged == base.join("stage/plugins/pisct");
        promote(&base, &recovery)?;
        if source_was_stage {
            current.join("plugins/pisct")
        } else {
            staged
        }
    } else {
        staged
    };
    let installed_version = codex_state(&current, false)?;
    ensure(
        version_key(&metadata.bundle.version)? >= version_key(&installed_version)?,
        "refusing a release downgrade",
    )?;
    let target = metadata_value(metadata)?;
    ensure(
        metadata_value(&package::validate_installed_tree(&staged)?)? == target,
        "staged package metadata changed",
    )?;
    let mut journal = if let Some(journal) = journal(&base)? {
        ensure(
            journal.target == target,
            "unfinished update must be retried with the exact same release",
        )?;
        journal
    } else {
        ensure(
            !base.join("stage").exists() && !base.join("rollback").exists(),
            "unrecognized staging or rollback residue",
        )?;
        let old = metadata_value(&validate_market(&current)?)?;
        ensure(
            old["bundle"]["version"] == installed_version,
            "managed source and installed plugin versions differ",
        )?;
        ensure(
            old["bundle"]["version"] != target["bundle"]["version"] || old == target,
            "same-version release contents differ from installed package",
        )?;
        let journal = Journal {
            schema_version: 3,
            phase: "preparing".into(),
            old,
            target,
        };
        write_json(&base.join("transaction.json"), &journal)?;
        journal
    };
    if journal.phase == "preparing" {
        let market = base.join("stage");
        prepare_stage(&market, &staged, &journal.target)?;
        journal.phase = "prepared".into();
        write_json(&base.join("transaction.json"), &journal)?;
    }
    if journal.phase == "complete" {
        verify_completion(&current, &journal.target)?;
        matches(&current, &journal.target)?;
        cleanup(&base, &journal)?;
        guard.0.unlock().map_err(error)?;
        return Ok(());
    }
    promote(&base, &journal)?;
    finish_registration(&base, &current, &mut journal)?;
    guard.0.unlock().map_err(error)?;
    Ok(())
}

fn finish_registration(base: &Path, current: &Path, journal: &mut Journal) -> Result<()> {
    command_json(&[
        OsStr::new("plugin"),
        OsStr::new("add"),
        OsStr::new("pisct@pisct"),
        OsStr::new("--json"),
    ])?;
    let expected = journal.target["bundle"]["version"]
        .as_str()
        .ok_or("missing target version")?;
    ensure(
        codex_state(current, true)? == expected,
        "Codex did not confirm target plugin version; retry exact release",
    )?;
    let executable = current.join("plugins/pisct/bin").join(package::BINARY);
    super::command(
        executable.as_os_str(),
        &[OsString::from("self"), OsString::from("install")],
    )?;
    matches(current, &journal.target)?;
    verify_completion(current, &journal.target)?;
    journal.phase = "complete".into();
    write_json(&base.join("transaction.json"), &journal)?;
    cleanup(base, journal)?;
    Ok(())
}

// Cleanup is restartable even after individual old payload files were removed.
fn cleanup(base: &Path, journal: &Journal) -> Result<()> {
    let backup = base.join("rollback");
    if backup.exists() {
        let mut expected = std::collections::BTreeMap::<PathBuf, Vec<u8>>::new();
        expected.insert(
            PathBuf::from(".agents/plugins/marketplace.json"),
            serde_json::to_vec(&marketplace()).map_err(error)?,
        );
        clean_remaining(&backup, &backup, &journal.old, &expected)?;
    }
    fs::remove_file(base.join("transaction.json")).map_err(error)?;
    sync(base)
}
fn clean_remaining(
    root: &Path,
    path: &Path,
    metadata: &Value,
    special: &std::collections::BTreeMap<PathBuf, Vec<u8>>,
) -> Result<()> {
    directory(path)?;
    let relative = path.strip_prefix(root).map_err(error)?;
    if !relative.as_os_str().is_empty() {
        let prefix = format!("{}/", portable_path(relative)?);
        let known = [".agents/", ".agents/plugins/", "plugins/", "plugins/pisct/"]
            .contains(&prefix.as_str())
            || metadata["files"].as_array().is_some_and(|files| {
                files.iter().any(|v| {
                    v["path"]
                        .as_str()
                        .is_some_and(|p| format!("plugins/pisct/{p}").starts_with(&prefix))
                })
            });
        ensure(known, "unknown directory in managed cleanup")?;
    }
    for entry in fs::read_dir(path).map_err(error)? {
        let entry = entry.map_err(error)?;
        let file = entry.path();
        if package::finder_metadata(&file)? {
            fs::remove_file(&file).map_err(error)?;
            continue;
        }
        if entry.file_type().map_err(error)?.is_dir() {
            clean_remaining(root, &file, metadata, special)?;
        } else {
            regular(&file)?;
            let relative = file.strip_prefix(root).map_err(error)?;
            let spelling = portable_path(relative)?;
            if spelling == ".agents/plugins/marketplace.json.tmp"
                || spelling.strip_suffix(".copying").is_some_and(|original| {
                    original == "plugins/pisct/RELEASE-METADATA.json"
                        || original.strip_prefix("plugins/pisct/").is_some_and(|p| {
                            metadata["files"]
                                .as_array()
                                .is_some_and(|files| files.iter().any(|f| f["path"] == p))
                        })
                })
            {
                fs::remove_file(&file).map_err(error)?;
                continue;
            }
            if special.contains_key(relative) {
                ensure(
                    read_json(&file)? == marketplace(),
                    "modified rollback marketplace",
                )?;
            } else if relative == Path::new("plugins/pisct/RELEASE-METADATA.json") {
                ensure(read_json(&file)? == *metadata, "modified rollback metadata")?;
            } else {
                let payload =
                    portable_path(relative.strip_prefix("plugins/pisct").map_err(error)?)?;
                let record = metadata["files"]
                    .as_array()
                    .ok_or("missing backup inventory")?
                    .iter()
                    .find(|v| v["path"] == payload)
                    .ok_or("unknown backup file")?;
                ensure(
                    fs::metadata(&file).map_err(error)?.len()
                        == record["size"].as_u64().ok_or("missing backup size")?,
                    "modified rollback payload size",
                )?;
                let bytes = fs::read(&file).map_err(error)?;
                ensure(
                    record["size"].as_u64() == Some(bytes.len() as u64)
                        && record["sha256"].as_str() == Some(digest(&bytes).as_str()),
                    "modified rollback payload",
                )?;
            }
            fs::remove_file(&file).map_err(error)?;
        }
    }
    fs::remove_dir(path).map_err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    #[cfg(windows)]
    #[test]
    fn registered_directories_accept_native_and_verbatim_spellings_only_for_the_same_source() {
        let temporary = private_temp();
        let root = temporary.path().join("Managed source 資料");
        let foreign = temporary.path().join("foreign");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&foreign).unwrap();
        let canonical = root.canonicalize().unwrap();
        assert!(registered_path_matches(&root, &canonical));
        assert!(registered_path_matches(&canonical, &root));
        for rejected in [
            foreign,
            temporary.path().join("missing"),
            root.join(".."),
            PathBuf::from("relative"),
            PathBuf::from(r"\\foreign-server\share\source"),
            PathBuf::from(r"\\?\UNC\foreign-server\share\source"),
            PathBuf::from(r"\\.\C:\source"),
        ] {
            assert!(!registered_path_matches(&rejected, &canonical));
            assert!(!registered_path_matches(&canonical, &rejected));
        }
    }

    #[cfg(windows)]
    #[test]
    fn registered_sources_reject_junction_aliases_before_canonicalizing() {
        let temporary = private_temp();
        let root = temporary.path().join("managed");
        let junction = temporary.path().join("redirected");
        fs::create_dir(&root).unwrap();
        let output = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&root)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let reported = junction.canonicalize().unwrap();
        assert_eq!(reported, root.canonicalize().unwrap());
        let accepted =
            registered_path_matches(&junction, &root) || registered_path_matches(&root, &junction);
        fs::remove_dir(&junction).unwrap();
        assert!(
            !accepted,
            "a junction alias must not identify managed source"
        );
        assert!(root.is_dir(), "junction cleanup must preserve its target");
    }

    #[cfg(windows)]
    #[test]
    fn local_source_identity_preserves_the_exact_two_key_contract() {
        let temporary = private_temp();
        let root = temporary.path().join("marketplace");
        let payload = root.join("plugins/pisct");
        fs::create_dir_all(&payload).unwrap();
        let canonical = root.canonicalize().unwrap();
        assert!(local_source_matches(
            &json!({"source":"local","path":payload}),
            &canonical
        ));
        for rejected in [
            json!({"source":"remote","path":payload}),
            json!({"source":"local","path":payload,"extra":true}),
            json!({"source":"local"}),
            json!({"source":"local","path":42}),
            json!({"source":"local","path":root}),
        ] {
            assert!(!local_source_matches(&rejected, &canonical), "{rejected}");
        }
    }

    #[test]
    fn interrupted_initial_marker_write_recovers_under_the_stable_lock() {
        let temp = private_temp();
        let path = temp.path().join("installer");
        fs::create_dir(&path).unwrap();
        File::create(path.join("install.lock")).unwrap();
        let inode = file_identity(&path.join("install.lock"));
        fs::write(path.join("INSTALLER.json.tmp"), b"{partial").unwrap();
        let guard = lock(&path).unwrap();
        assert!(initialize_base(&path).is_err());
        assert!(!path.join("INSTALLER.json").exists());
        drop(guard);
        initialize_base(&path).unwrap();
        assert_eq!(
            read_json(&path.join("INSTALLER.json")).unwrap(),
            json!({"schemaVersion":2,"owner":OWNER})
        );
        assert_eq!(file_identity(&path.join("install.lock")), inode);
        assert!(!path.join("INSTALLER.json.tmp").exists());
    }
    #[cfg(unix)]
    #[test]
    fn copying_rejects_symlinks_instead_of_following_external_content() {
        let temporary = private_temp();
        let source = temporary.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(temporary.path().join("external"), b"unchanged").unwrap();
        symlink(temporary.path().join("external"), source.join("link")).unwrap();
        assert!(copy_tree(&source, &temporary.path().join("target")).is_err());
        assert_eq!(
            fs::read(temporary.path().join("external")).unwrap(),
            b"unchanged"
        );
    }
    #[test]
    fn stable_lock_is_nonblocking_and_explicitly_released_with_duplicate_descriptor() {
        let temporary = private_temp();
        File::create(temporary.path().join("install.lock")).unwrap();
        let guard = lock(temporary.path()).unwrap();
        let duplicate = guard.0.try_clone().unwrap();
        assert!(lock(temporary.path()).is_err());
        drop(guard);
        let second = lock(temporary.path()).unwrap();
        assert!(temporary.path().join("install.lock").is_file());
        drop(second);
        drop(duplicate);
    }
    #[test]
    fn cleanup_restarts_after_prior_payload_files_were_removed() {
        let temporary = private_temp();
        let root = temporary.path().join("rollback");
        fs::create_dir_all(root.join("plugins/pisct")).unwrap();
        fs::write(root.join("plugins/pisct/README.md"), b"old").unwrap();
        let old = json!({"files":[{"path":"README.md","size":3,"sha256":digest(b"old")},{"path":"LICENSE","size":0,"sha256":digest(b"")}]});
        let journal = Journal {
            schema_version: 3,
            phase: "complete".into(),
            old,
            target: json!({}),
        };
        write_json(&temporary.path().join("transaction.json"), &journal).unwrap();
        cleanup(temporary.path(), &journal).unwrap();
        assert!(!root.exists());
        assert!(!temporary.path().join("transaction.json").exists());
    }
    #[test]
    fn modified_remaining_backup_file_is_preserved_as_conflict() {
        let temporary = private_temp();
        let root = temporary.path().join("rollback");
        fs::create_dir_all(root.join("plugins/pisct")).unwrap();
        fs::write(root.join("plugins/pisct/README.md"), b"user edit").unwrap();
        let old = json!({"files":[{"path":"README.md","size":3,"sha256":digest(b"old")}]});
        let journal = Journal {
            schema_version: 3,
            phase: "complete".into(),
            old,
            target: json!({}),
        };
        write_json(&temporary.path().join("transaction.json"), &journal).unwrap();
        assert!(cleanup(temporary.path(), &journal).is_err());
        assert_eq!(
            fs::read(root.join("plugins/pisct/README.md")).unwrap(),
            b"user edit"
        );
        assert!(temporary.path().join("transaction.json").exists());
    }
}

fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn verify_completion(current: &Path, target: &Value) -> Result<()> {
    let version = target["bundle"]["version"]
        .as_str()
        .ok_or("missing target bundle version")?;
    ensure(
        codex_state(current, true)? == version,
        "Codex version changed during update",
    )?;
    #[cfg(unix)]
    let executable = {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME missing")?;
        home.join(".local/bin/pisct")
    };
    #[cfg(windows)]
    let executable = crate::install::target_path()?;
    regular(&executable)?;
    let record = target["files"]
        .as_array()
        .ok_or("missing package files")?
        .iter()
        .find(|r| r["path"] == format!("bin/{}", package::BINARY))
        .ok_or("missing executable inventory")?;
    ensure(
        record["sha256"].as_str() == Some(digest(&fs::read(&executable).map_err(error)?).as_str()),
        "installed executable does not match target release",
    )
}
fn clean_partial(path: &Path, metadata: &Value) -> Result<()> {
    let mut special = std::collections::BTreeMap::new();
    special.insert(
        PathBuf::from(".agents/plugins/marketplace.json"),
        Vec::new(),
    );
    clean_remaining(path, path, metadata, &special)
}

fn version_key(value: &str) -> Result<Vec<(usize, String)>> {
    ensure(package::plain_version(value), "invalid version")?;
    Ok(value.split('.').map(|s| (s.len(), s.to_owned())).collect())
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use std::collections::BTreeMap;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    fn fixture(market: &Path, version: &str) -> Value {
        let root = market.join("plugins/pisct");
        fs::create_dir_all(&root).unwrap();
        let mut files = BTreeMap::new();
        let binary = format!("bin/{}", package::BINARY);
        for name in [
            "README.md",
            "LICENSE",
            "NOTICE.md",
            "hooks/hooks.json",
            binary.as_str(),
            "docs/getting-started.md",
            "docs/how-to.md",
            "docs/reference.md",
            "docs/explanation.md",
            "skills/example/SKILL.md",
            "licenses/example/LICENSE",
        ] {
            files.insert(name, b"fixture".to_vec());
        }
        files.insert(
            ".codex-plugin/plugin.json",
            serde_json::to_vec(&json!({"name":"pisct","version":version,"skills":"./skills/"}))
                .unwrap(),
        );
        let mut inventory = Vec::new();
        for (path, bytes) in files {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, &bytes).unwrap();
            let mode = if path == binary { 0o755 } else { 0o644 };
            #[cfg(unix)]
            fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
            inventory
                .push(json!({"path":path,"size":bytes.len(),"sha256":digest(&bytes),"mode":mode}));
        }
        let components: BTreeMap<_, _> = [
            "pisct-cli",
            "pisct-commit",
            "pisct-dashboard",
            "pisct-db",
            "pisct-host",
            "pisct-ledger",
            "pisct-process",
        ]
        .into_iter()
        .map(|s| (s, "1.0.0"))
        .collect();
        let metadata = json!({"schemaVersion":1,"sourceCommit":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","target":package::TARGET,"bundle":{"name":"pisct","version":version},"components":components,"files":inventory});
        fs::write(
            root.join("RELEASE-METADATA.json"),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();
        fs::create_dir_all(market.join(".agents/plugins")).unwrap();
        write_json(
            &market.join(".agents/plugins/marketplace.json"),
            &marketplace(),
        )
        .unwrap();
        validate_market(market).unwrap();
        metadata
    }
    #[test]
    fn finder_metadata_does_not_block_managed_update_and_cleanup() {
        let temp = private_temp();
        let base = temp.path().join("installer");
        fs::create_dir(&base).unwrap();
        let current = temp.path().join("marketplace");
        let old = fixture(&current, "1.0.0");
        let target = fixture(&base.join("stage"), "1.0.1");
        for root in [&current, &base.join("stage")] {
            for directory in [
                "",
                ".agents",
                ".agents/plugins",
                "plugins",
                "plugins/pisct",
                "plugins/pisct/skills/example",
            ] {
                fs::write(
                    root.join(directory).join(".DS_Store"),
                    b"Finder view preferences",
                )
                .unwrap();
            }
        }
        matches(&current, &old).expect("Finder files must not invalidate installed payload");
        assert!(
            package::validate_tree(&current.join("plugins/pisct")).is_err(),
            "release package validation remains strict"
        );
        let journal = Journal {
            schema_version: 3,
            phase: "prepared".into(),
            old,
            target,
        };
        promote(&base, &journal).unwrap();
        promote(&base, &journal).unwrap();
        matches(&current, &journal.target).unwrap();
        write_json(&base.join("transaction.json"), &journal).unwrap();
        cleanup(&base, &journal).unwrap();
        assert!(!base.join("rollback").exists());
        assert!(!base.join("transaction.json").exists());
        assert_eq!(
            fs::read(current.join(".DS_Store")).unwrap(),
            b"Finder view preferences"
        );
    }

    #[test]
    fn finder_exception_rejects_links_directories_and_other_unknown_files() {
        for location in [".DS_Store", "plugins/pisct/.DS_Store"] {
            for kind in ["symlink", "hardlink", "directory", "foreign"] {
                #[cfg(windows)]
                if kind == "symlink" {
                    continue;
                }
                let temp = private_temp();
                let market = temp.path().join("marketplace");
                fixture(&market, "1.0.0");
                let path = market.join(location);
                let external = temp.path().join("external");
                fs::write(&external, b"preserve").unwrap();
                match kind {
                    #[cfg(unix)]
                    "symlink" => std::os::unix::fs::symlink(&external, &path).unwrap(),
                    "hardlink" => fs::hard_link(&external, &path).unwrap(),
                    "directory" => fs::create_dir(&path).unwrap(),
                    _ => fs::write(path.with_file_name(".foreign"), b"preserve").unwrap(),
                }
                assert!(validate_market(&market).is_err(), "{location}: {kind}");
                assert_eq!(fs::read(&external).unwrap(), b"preserve");
            }
        }
    }

    #[test]
    fn fresh_promotion_is_restartable_without_a_rollback_package() {
        let temp = private_temp();
        let base = temp.path().join("installer");
        fs::create_dir(&base).unwrap();
        let target = fixture(&base.join("stage"), "1.0.0");
        let journal = Journal {
            schema_version: 3,
            phase: "prepared".into(),
            old: Value::Null,
            target,
        };
        promote(&base, &journal).unwrap();
        promote(&base, &journal).unwrap();
        matches(&temp.path().join("marketplace"), &journal.target).unwrap();
        assert!(!base.join("rollback").exists());
    }
    #[test]
    fn legacy_pending_journal_is_rejected_without_rewriting_it() {
        let temp = private_temp();
        let bytes = br#"{"schemaVersion":2,"phase":"prepared"}"#;
        fs::write(temp.path().join("transaction.json"), bytes).unwrap();
        assert!(journal(temp.path()).is_err());
        assert_eq!(
            fs::read(temp.path().join("transaction.json")).unwrap(),
            bytes
        );
    }
    #[test]
    fn promotion_resumes_after_old_directory_was_moved() {
        let temp = private_temp();
        let base = temp.path().join("installer");
        fs::create_dir(&base).unwrap();
        let current = temp.path().join("marketplace");
        let old = fixture(&current, "1.0.0");
        let target = fixture(&base.join("stage"), "1.1.0");
        fs::rename(current, base.join("rollback")).unwrap();
        let journal = Journal {
            schema_version: 3,
            phase: "prepared".into(),
            old,
            target,
        };
        assert_eq!(missing_source_version(&base, &journal).unwrap(), "1.0.0");
        assert!(!temp.path().join("marketplace").exists());
        promote(&base, &journal).unwrap();
        matches(&temp.path().join("marketplace"), &journal.target).unwrap();
        matches(&base.join("rollback"), &journal.old).unwrap();
        promote(&base, &journal).unwrap();
    }
    #[test]
    fn changed_staged_file_blocks_promotion_and_preserves_current() {
        let temp = private_temp();
        let base = temp.path().join("installer");
        fs::create_dir(&base).unwrap();
        let current = temp.path().join("marketplace");
        let old = fixture(&current, "1.0.0");
        let target = fixture(&base.join("stage"), "1.1.0");
        fs::write(base.join("stage/plugins/pisct/README.md"), b"changed").unwrap();
        let journal = Journal {
            schema_version: 3,
            phase: "prepared".into(),
            old,
            target,
        };
        assert!(promote(&base, &journal).is_err());
        matches(&current, &journal.old).unwrap();
        assert!(!base.join("rollback").exists());
    }
    #[test]
    fn retained_payload_completes_missing_envelope_without_deleting_its_own_input() {
        let temp = private_temp();
        let market = temp.path().join("stage");
        let target = fixture(&market, "1.1.0");
        fs::remove_dir_all(market.join(".agents")).unwrap();
        let payload = market.join("plugins/pisct");
        let inode = file_identity(&payload.join("bin").join(package::BINARY));
        prepare_stage(&market, &payload, &target).unwrap();
        matches(&market, &target).unwrap();
        assert_eq!(
            file_identity(&payload.join("bin").join(package::BINARY)),
            inode
        );
    }
    #[test]
    fn retained_payload_completes_interrupted_manifest_write() {
        let temp = private_temp();
        let market = temp.path().join("stage");
        let target = fixture(&market, "1.1.0");
        fs::remove_file(market.join(".agents/plugins/marketplace.json")).unwrap();
        fs::write(
            market.join(".agents/plugins/marketplace.json.tmp"),
            b"{incomplete",
        )
        .unwrap();
        prepare_stage(&market, &market.join("plugins/pisct"), &target).unwrap();
        matches(&market, &target).unwrap();
        assert!(!market.join(".agents/plugins/marketplace.json.tmp").exists());
    }
    #[test]
    fn interrupted_payload_copy_is_discarded_only_for_inventory_owned_path() {
        let temp = private_temp();
        let market = temp.path().join("stage");
        let metadata = fixture(&market, "1.0.0");
        fs::remove_file(market.join("plugins/pisct/README.md")).unwrap();
        fs::write(market.join("plugins/pisct/README.md.copying"), b"partial").unwrap();
        clean_partial(&market, &metadata).unwrap();
        assert!(!market.exists());
    }
}

fn missing_source_version(base: &Path, journal: &Journal) -> Result<String> {
    ensure(
        journal.phase == "prepared",
        "missing source is not a recoverable promotion boundary",
    )?;
    matches(&base.join("rollback"), &journal.old)?;
    matches(&base.join("stage"), &journal.target)?;
    journal.old["bundle"]["version"]
        .as_str()
        .map(str::to_owned)
        .ok_or("missing original version".into())
}

fn prepare_stage(market: &Path, staged: &Path, target: &Value) -> Result<()> {
    if matches(market, target).is_ok() {
        return Ok(());
    }
    let retained = market.join("plugins/pisct");
    let complete_payload = package::validate_installed_tree(&retained)
        .and_then(|m| metadata_value(&m))
        .is_ok_and(|m| m == *target);
    if !complete_payload {
        if market.exists() {
            clean_partial(market, target)?;
        }
        fs::create_dir(market).map_err(error)?;
        fs::create_dir(market.join("plugins")).map_err(error)?;
        copy_tree(staged, &retained)?;
    }
    // A retained complete payload may itself be the retry input. Complete its
    // envelope in place; never delete that input while preparing the same stage.
    subset_entries(market, &["plugins", ".agents"])?;
    entries(&market.join("plugins"), &["pisct"])?;
    let agents = market.join(".agents");
    if agents.try_exists().map_err(error)? {
        subset_entries(&agents, &["plugins"])?;
    } else {
        fs::create_dir(&agents).map_err(error)?;
    }
    let definitions = agents.join("plugins");
    if definitions.try_exists().map_err(error)? {
        subset_entries(&definitions, &["marketplace.json", "marketplace.json.tmp"])?;
    } else {
        fs::create_dir(&definitions).map_err(error)?;
    }
    let manifest = definitions.join("marketplace.json");
    if manifest.try_exists().map_err(error)? {
        ensure(
            read_json(&manifest)? == marketplace(),
            "modified staged marketplace definition",
        )?;
    }
    write_json(&manifest, &marketplace())?;
    matches(market, target)
}
fn subset_entries(path: &Path, allowed: &[&str]) -> Result<()> {
    directory(path)?;
    for entry in fs::read_dir(path).map_err(error)? {
        let entry = entry.map_err(error)?;
        if package::finder_metadata(&entry.path())? {
            continue;
        }
        ensure(
            allowed
                .iter()
                .any(|name| entry.file_name() == OsStr::new(name)),
            "unexpected staged marketplace entries",
        )?;
        ensure(
            !entry.file_type().map_err(error)?.is_symlink(),
            "symlink in staged marketplace",
        )?;
    }
    Ok(())
}

// Fresh installs use the same journal, staging, promotion and completion owner.
// A null old package means there is no prior payload to retire.
pub(super) fn fresh_preflight() -> Result<Option<PathBuf>> {
    let path = base_path()?;
    for ancestor in path.ancestors() {
        if fs::symlink_metadata(ancestor).is_ok() {
            directory(ancestor)?;
        }
    }
    if path.try_exists().map_err(error)?
        && !path.join("INSTALLER.json").try_exists().map_err(error)?
    {
        initialization_entries(&path)?;
    } else if path.try_exists().map_err(error)? {
        let base = base()?;
        if let Some(journal) = journal(&base)? {
            ensure(
                journal.old.is_null(),
                "unfinished update must be resumed with self update",
            )?;
            return Ok([
                base.parent()
                    .ok_or("missing installer parent")?
                    .join("marketplace/plugins/pisct"),
                base.join("stage/plugins/pisct"),
            ]
            .into_iter()
            .find(|p| {
                package::validate_installed_tree(p)
                    .and_then(|m| metadata_value(&m))
                    .is_ok_and(|m| m == journal.target)
            }));
        }
    }
    let current = path
        .parent()
        .ok_or("missing installer parent")?
        .join("marketplace");
    ensure(
        fs::symlink_metadata(&current).is_err(),
        "existing marketplace requires explicit removal before fresh installation",
    )?;
    fresh_codex_state(None)?;
    Ok(None)
}
fn fresh_codex_state(recovery_root: Option<&Path>) -> Result<bool> {
    let markets = command_json(&[
        OsStr::new("plugin"),
        OsStr::new("marketplace"),
        OsStr::new("list"),
        OsStr::new("--json"),
    ])?;
    let plugins = command_json(&[
        OsStr::new("plugin"),
        OsStr::new("list"),
        OsStr::new("--json"),
    ])?;
    let mut registered = false;
    for market in markets["marketplaces"]
        .as_array()
        .ok_or("unexpected Codex marketplace response")?
    {
        ensure(
            market.is_object() && market["name"].is_string() && market["root"].is_string(),
            "invalid Codex marketplace entry",
        )?;
        if market["name"] == "pisct" {
            ensure(!registered, "duplicate PISCT marketplaces")?;
            registered = true;
            ensure(
                recovery_root.is_some_and(|root| {
                    market["root"]
                        .as_str()
                        .is_some_and(|s| registered_path_matches(Path::new(s), root))
                }),
                "PISCT marketplace already exists; remove it explicitly before a fresh install",
            )?;
        }
    }
    let mut matching_plugins = 0;
    for plugin in plugins["installed"]
        .as_array()
        .ok_or("unexpected Codex plugin response")?
    {
        ensure(
            plugin.is_object() && plugin["name"].is_string() && plugin["pluginId"].is_string(),
            "invalid Codex installed plugin entry",
        )?;
        if plugin["name"] == "pisct"
            || plugin["pluginId"]
                .as_str()
                .is_some_and(|s| s.starts_with("pisct@"))
        {
            matching_plugins += 1;
            ensure(matching_plugins == 1, "duplicate PISCT plugin identities")?;
            ensure(
                recovery_root.is_some_and(|root| {
                    plugin["pluginId"] == "pisct@pisct"
                        && local_source_matches(&plugin["source"], root)
                }),
                "PISCT plugin already exists; uninstall it before a fresh install",
            )?;
        }
    }
    Ok(registered)
}
fn create_base() -> Result<PathBuf> {
    let path = base_path()?;
    for ancestor in path.ancestors() {
        if fs::symlink_metadata(ancestor).is_ok() {
            directory(ancestor)?;
        }
    }
    let parent = path.parent().ok_or("missing installer parent")?;
    #[cfg(unix)]
    {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(error)?;
        let m = fs::metadata(parent).map_err(error)?;
        ensure(
            m.uid() == rustix::process::getuid().as_raw() && m.mode() & 0o022 == 0,
            "application directory must be user-owned and not group/world writable",
        )?;
        if !path.exists() {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&path)
                .map_err(error)?;
        }
        let info = fs::metadata(&path).map_err(error)?;
        ensure(
            info.uid() == rustix::process::getuid().as_raw() && info.mode() & 0o022 == 0,
            "installer directory must be user-owned and not group/world writable",
        )?;
    }
    #[cfg(windows)]
    {
        crate::install::create_private_directory(parent)?;
        crate::install::create_private_directory(&path)?;
    }
    if path.join("INSTALLER.json").try_exists().map_err(error)? {
        base()?;
    }
    initialize_base(&path)?;
    base()
}
fn initialization_entries(path: &Path) -> Result<()> {
    subset_entries(path, &["install.lock", "INSTALLER.json.tmp"])?;
    for entry in fs::read_dir(path).map_err(error)? {
        regular(&entry.map_err(error)?.path())?;
    }
    ensure(
        !path
            .parent()
            .ok_or("missing installer parent")?
            .join("marketplace")
            .try_exists()
            .map_err(error)?,
        "unmanaged marketplace collision",
    )
}
fn initialize_base(path: &Path) -> Result<()> {
    let marker = path.join("INSTALLER.json");
    if !marker.try_exists().map_err(error)? {
        initialization_entries(path)?;
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    options
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    #[cfg(windows)]
    options.custom_flags(0x0020_0000);
    let file = options.open(path.join("install.lock")).map_err(error)?;
    regular(&path.join("install.lock"))?;
    file.try_lock()
        .map_err(|e| format!("another installer holds the installation lock: {e}"))?;
    let guard = Lock(file);
    if !marker.try_exists().map_err(error)? {
        initialization_entries(path)?;
        write_json(&marker, &json!({"schemaVersion":2,"owner":OWNER}))?;
    } else {
        ensure(
            read_json(&marker)? == json!({"schemaVersion":2,"owner":OWNER}),
            "unrecognized installer ownership",
        )?;
    }
    guard.0.unlock().map_err(error)
}
pub(super) fn install_fresh(staged: &Path, metadata: &Metadata) -> Result<()> {
    let target = metadata_value(metadata)?;
    ensure(
        metadata_value(&package::validate_installed_tree(staged)?)? == target,
        "staged package changed",
    )?;
    let base = create_base()?;
    let guard = lock(&base)?;
    let current = base
        .parent()
        .ok_or("missing installer parent")?
        .join("marketplace");
    let mut journal = if let Some(journal) = journal(&base)? {
        ensure(
            journal.old.is_null() && journal.target == target,
            "unfinished installation must use the exact same package",
        )?;
        journal
    } else {
        fresh_codex_state(None)?;
        ensure(
            !current.try_exists().map_err(error)?
                && !base.join("stage").exists()
                && !base.join("rollback").exists(),
            "existing managed payload requires explicit removal before fresh installation",
        )?;
        let journal = Journal {
            schema_version: 3,
            phase: "preparing".into(),
            old: Value::Null,
            target,
        };
        write_json(&base.join("transaction.json"), &journal)?;
        journal
    };
    if journal.phase == "preparing" {
        prepare_stage(&base.join("stage"), staged, &journal.target)?;
        journal.phase = "prepared".into();
        write_json(&base.join("transaction.json"), &journal)?;
    }
    promote(&base, &journal)?;
    let registered = fresh_codex_state(Some(&current))?;
    if journal.phase == "complete" {
        verify_completion(&current, &journal.target)?;
        cleanup(&base, &journal)?;
    } else {
        if !registered {
            command_json(&[
                OsStr::new("plugin"),
                OsStr::new("marketplace"),
                OsStr::new("add"),
                current.as_os_str(),
                OsStr::new("--json"),
            ])?;
        }
        finish_registration(&base, &current, &mut journal)?;
    }
    guard.0.unlock().map_err(error)
}
