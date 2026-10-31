//! The native counterpart of the published release package contract.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

#[cfg(not(windows))]
pub(super) const TARGET: &str = "aarch64-apple-darwin";
#[cfg(windows)]
pub(super) const TARGET: &str = "x86_64-pc-windows-msvc";
#[cfg(not(windows))]
pub(super) const BINARY: &str = "pisct";
#[cfg(windows)]
pub(super) const BINARY: &str = "pisct.exe";
#[cfg(not(windows))]
const BINARY_PATH: &str = "bin/pisct";
#[cfg(windows)]
const BINARY_PATH: &str = "bin/pisct.exe";
const METADATA: &str = "RELEASE-METADATA.json";
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_METADATA: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 10000;
const REQUIRED: &[&str] = &[
    ".codex-plugin/plugin.json",
    "README.md",
    "LICENSE",
    "NOTICE.md",
    BINARY_PATH,
    "docs/getting-started.md",
    "docs/how-to.md",
    "docs/reference.md",
    "docs/explanation.md",
];

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Metadata {
    pub schema_version: u32,
    pub source_commit: String,
    pub target: String,
    pub bundle: Bundle,
    /// Optional build information; never an installation acceptance criterion.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub components: serde_json::Value,
    pub files: Vec<Payload>,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bundle {
    pub name: String,
    pub version: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Payload {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub mode: u32,
}

fn require(condition: bool, message: impl Into<String>) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}
pub(super) fn plain_version(value: &str) -> bool {
    let parts: Vec<_> = value.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_digit())
                && (p.len() == 1 || !p.starts_with('0'))
        })
}
fn hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn safe_path(name: &str) -> Result<(), String> {
    require(
        !name.is_empty()
            && name.len() <= 1024
            && name.split('/').all(|p| {
                !p.is_empty()
                    && p != "."
                    && p != ".."
                    && !p.ends_with('.')
                    && !windows_device(p)
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            }),
        format!("unsafe package path: {name}"),
    )
}
fn windows_device(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|suffix| matches!(suffix.as_bytes(), [b'1'..=b'9']))
    })
}

pub(super) fn redirected(info: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        info.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }
    #[cfg(not(windows))]
    {
        info.is_symlink()
    }
}

pub(super) fn regular_file(path: &Path, info: &fs::Metadata) -> Result<bool, String> {
    if !info.is_file() || redirected(info) {
        return Ok(false);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
            .open(path)
            .map_err(|e| e.to_string())?;
        let details = winapi_util::file::information(&file).map_err(|e| e.to_string())?;
        Ok(details.number_of_links() == 1 && details.file_attributes() & 0x400 == 0)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(info.nlink() == 1)
    }
}

fn mode_matches(info: &fs::Metadata, mode: u32) -> bool {
    #[cfg(unix)]
    {
        info.mode() & 0o7777 == mode
    }
    #[cfg(windows)]
    {
        // Schema-one modes remain canonical archive metadata. Windows uses ACLs
        // and executable suffixes; readonly/write bits cannot represent them.
        let _ = (info, mode);
        true
    }
}

fn set_mode(file: &File, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    file.set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let _ = (file, mode);
    Ok(())
}
fn allowed_file(name: &str) -> bool {
    if safe_path(name).is_err() {
        return false;
    }
    // Existing installations may still contain the retired startup hook.
    if REQUIRED.contains(&name) || name == "hooks/hooks.json" {
        return true;
    }
    let parts: Vec<_> = name.split('/').collect();
    !parts.iter().any(|p| p.starts_with('.'))
        && parts.len() >= 3
        && (parts[0] == "licenses"
            || (parts[0] == "skills"
                && [".md", ".yaml", ".yml", ".json"]
                    .iter()
                    .any(|s| name.ends_with(s))))
}

// serde_json::Value normally accepts repeated object keys. Reject them recursively,
// including maps and plugin manifest fields, before typed deserialization.
struct UniqueJson(serde_json::Value);
impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = UniqueJson;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON with unique object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(UniqueJson(v.into()))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(UniqueJson(v.into()))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(UniqueJson(v.into()))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Ok(UniqueJson(v.into()))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(UniqueJson(v.into()))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueJson(serde_json::Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(UniqueJson(value)) = seq.next_element()? {
                    values.push(value);
                }
                Ok(UniqueJson(values.into()))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = serde_json::Map::new();
                while let Some((key, UniqueJson(value))) = map.next_entry::<String, UniqueJson>()? {
                    if values.insert(key.clone(), value).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON key: {key}"
                        )));
                    }
                }
                Ok(UniqueJson(values.into()))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}
fn json(data: &[u8]) -> Result<serde_json::Value, String> {
    serde_json::from_slice::<UniqueJson>(data)
        .map(|v| v.0)
        .map_err(|e| format!("invalid JSON: {e}"))
}
fn metadata(data: &[u8]) -> Result<Metadata, String> {
    let value: Metadata = serde_json::from_value(json(data)?)
        .map_err(|e| format!("invalid release metadata: {e}"))?;
    require(value.schema_version == 1, "unsupported metadata schema")?;
    require(hex(&value.source_commit, 40), "invalid source commit")?;
    require(value.target == TARGET, "unsupported release target")?;
    require(
        value.bundle.name == "pisct" && plain_version(&value.bundle.version),
        "invalid bundle identity/version",
    )?;
    require(
        !value.files.is_empty() && value.files.len() <= MAX_FILES,
        "invalid file inventory",
    )?;
    let mut names = BTreeSet::new();
    let mut previous = "";
    let mut total = 0_u64;
    for row in &value.files {
        require(
            allowed_file(&row.path),
            format!("unexpected payload file: {}", row.path),
        )?;
        require(
            row.size <= MAX_BYTES && hex(&row.sha256, 64),
            "invalid payload size/digest",
        )?;
        require(
            row.mode
                == if row.path.starts_with("bin/") {
                    0o755
                } else {
                    0o644
                },
            "invalid payload mode",
        )?;
        total += row.size;
        require(
            row.path.as_str() > previous && names.insert(row.path.to_ascii_lowercase()),
            "inventory paths must be sorted and unique (including case)",
        )?;
        previous = &row.path;
    }
    require(total <= MAX_BYTES, "release exceeds expanded size limit")?;
    require(
        REQUIRED
            .iter()
            .all(|n| value.files.iter().any(|r| r.path == *n)),
        "release is missing required payload files",
    )?;
    require(
        value
            .files
            .iter()
            .any(|r| r.path.starts_with("licenses/") && r.size > 0),
        "release contains no bundled license material",
    )?;
    require(
        value
            .files
            .iter()
            .any(|r| r.path.starts_with("skills/") && r.path.ends_with("/SKILL.md")),
        "release contains no skills",
    )?;
    Ok(value)
}
fn manifest(data: &[u8], metadata: &Metadata) -> Result<(), String> {
    let value = json(data)?;
    require(
        value.is_object()
            && value["name"] == "pisct"
            && value["version"] == metadata.bundle.version
            && value["skills"] == "./skills/"
            && value.get("mcpServers").is_none(),
        "plugin manifest does not match release identity",
    )
}
fn digest(mut stream: impl Read) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 65536];
    loop {
        let count = stream.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
fn directories(metadata: &Metadata) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for row in &metadata.files {
        let mut path = row.path.as_str();
        while let Some((parent, _)) = path.rsplit_once('/') {
            result.insert(parent.to_owned());
            path = parent;
        }
    }
    result
}
pub(super) fn validate_tree(root: &Path) -> Result<Metadata, String> {
    validate_tree_contents(root, false)
}

/// Finder metadata is local installation state, never part of a release package.
pub(super) fn validate_installed_tree(root: &Path) -> Result<Metadata, String> {
    validate_tree_contents(root, true)
}

pub(super) fn finder_metadata(path: &Path) -> Result<bool, String> {
    if path.file_name() != Some(std::ffi::OsStr::new(".DS_Store")) {
        return Ok(false);
    }
    let info = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    require(
        regular_file(path, &info)?,
        format!(
            "Finder metadata must be a regular single-link file: {}",
            path.display()
        ),
    )?;
    Ok(true)
}

fn validate_tree_contents(root: &Path, installed: bool) -> Result<Metadata, String> {
    let info = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    require(
        info.is_dir() && !redirected(&info),
        "bundle root must be a regular directory",
    )?;
    let metadata_path = root.join(METADATA);
    let info = fs::symlink_metadata(&metadata_path).map_err(|e| e.to_string())?;
    require(
        regular_file(&metadata_path, &info)? && info.len() <= MAX_METADATA,
        "missing or invalid metadata file",
    )?;
    let value = metadata(&fs::read(metadata_path).map_err(|e| e.to_string())?)?;
    let expected: BTreeMap<_, _> = value.files.iter().map(|r| (r.path.as_str(), r)).collect();
    let dirs = directories(&value);
    let mut found = BTreeSet::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if installed && finder_metadata(&path)? {
                continue;
            }
            let name = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_str()
                .ok_or("non-UTF-8 package path")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            let info = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if info.is_dir() {
                require(
                    !redirected(&info) && dirs.contains(&name),
                    format!("unexpected package directory: {name}"),
                )?;
                pending.push(path);
                continue;
            }
            require(
                regular_file(&path, &info)?,
                format!("special or linked package file is forbidden: {name}"),
            )?;
            if name == METADATA {
                require(mode_matches(&info, 0o644), "invalid metadata mode")?;
                continue;
            }
            let row = expected
                .get(name.as_str())
                .ok_or_else(|| format!("unexpected payload file: {name}"))?;
            require(
                info.len() == row.size && mode_matches(&info, row.mode),
                format!("payload size/mode mismatch: {name}"),
            )?;
            require(
                digest(File::open(path).map_err(|e| e.to_string())?)? == row.sha256,
                format!("payload hash mismatch: {name}"),
            )?;
            found.insert(name);
        }
    }
    require(
        found
            .iter()
            .map(String::as_str)
            .eq(expected.keys().copied()),
        "payload inventory mismatch",
    )?;
    manifest(
        &fs::read(root.join(".codex-plugin/plugin.json")).map_err(|e| e.to_string())?,
        &value,
    )?;
    Ok(value)
}

fn inspect_archive(
    path: &Path,
    expected_version: &str,
    destination: Option<&Path>,
) -> Result<Metadata, String> {
    let stem = format!("pisct-{expected_version}-{TARGET}");
    let metadata_name = format!("{stem}/{METADATA}");
    let mut found_metadata = None;
    let mut headers = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0_u64;
    let mut archive = open_archive(path)?;
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        require(headers.len() < MAX_FILES * 3, "too many archive entries")?;
        let kind = entry.header().entry_type();
        require(
            kind.is_file() || kind.is_dir(),
            "archive links/special files are forbidden",
        )?;
        if let Some(extensions) = entry.pax_extensions().map_err(|e| e.to_string())? {
            for extension in extensions {
                let extension = extension.map_err(|e| e.to_string())?;
                require(
                    !extension.key_bytes().starts_with(b"GNU.sparse"),
                    "sparse archive files are forbidden",
                )?;
            }
        }
        let raw_name = entry.path_bytes();
        let raw_name = std::str::from_utf8(&raw_name).map_err(|_| "non-UTF-8 archive path")?;
        let name = if kind.is_dir() {
            raw_name.trim_end_matches('/')
        } else {
            raw_name
        }
        .to_owned();
        safe_path(&name)?;
        require(
            seen.insert(name.to_ascii_lowercase()),
            format!("duplicate archive path: {name}"),
        )?;
        let size = entry.size();
        let mode = entry.header().mode().map_err(|e| e.to_string())?;
        require(
            matches!(mode, 0o644 | 0o755),
            format!("unsafe archive mode: {name}"),
        )?;
        require(size <= MAX_BYTES, "archive expanded size limit exceeded")?;
        total += size;
        require(total <= MAX_BYTES, "archive expanded size limit exceeded")?;
        if name == metadata_name && kind.is_file() {
            require(
                size <= MAX_METADATA && mode == 0o644,
                "invalid metadata size/mode",
            )?;
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
            found_metadata = Some(metadata(&data)?);
        }
        headers.push((name, kind.is_dir(), size, mode));
    }
    let metadata = found_metadata.ok_or("archive must contain exactly one root metadata file")?;
    require(
        metadata.bundle.version == expected_version,
        "release version mismatch",
    )?;
    let expected: BTreeMap<_, _> = metadata
        .files
        .iter()
        .map(|r| (r.path.as_str(), r))
        .collect();
    let mut dirs: BTreeSet<_> = directories(&metadata)
        .into_iter()
        .map(|d| format!("{stem}/{d}"))
        .collect();
    dirs.insert(stem.clone());
    let mut found = BTreeSet::new();
    for (name, directory, size, mode) in &headers {
        if *directory {
            require(
                dirs.contains(name) && *mode == 0o755,
                format!("unexpected archive directory: {name}"),
            )?;
            continue;
        }
        let relative = name
            .strip_prefix(&format!("{stem}/"))
            .ok_or("archive root does not match release identity")?;
        if relative == METADATA {
            continue;
        }
        let row = expected
            .get(relative)
            .ok_or_else(|| format!("unexpected archive file: {relative}"))?;
        require(
            *size == row.size && *mode == row.mode,
            format!("payload size/mode mismatch: {relative}"),
        )?;
        found.insert(relative);
    }
    require(
        found.iter().copied().eq(expected.keys().copied()),
        "payload inventory mismatch",
    )?;
    let mut archive = open_archive(path)?;
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        if entry.header().entry_type().is_dir() {
            continue;
        }
        let name = String::from_utf8(entry.path_bytes().into_owned())
            .map_err(|_| "non-UTF-8 archive path")?;
        let relative = name
            .strip_prefix(&format!("{stem}/"))
            .ok_or("archive root does not match release identity")?;
        if let Some(row) = expected.get(relative) {
            if relative == ".codex-plugin/plugin.json" {
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                require(
                    digest(bytes.as_slice())? == row.sha256,
                    "plugin manifest hash mismatch",
                )?;
                manifest(&bytes, &metadata)?;
                continue;
            }
            require(
                digest(&mut entry)? == row.sha256,
                format!("payload hash mismatch: {relative}"),
            )?;
        }
    }
    if let Some(destination) = destination {
        let mut archive = open_archive(path)?;
        for entry in archive.entries().map_err(|e| e.to_string())? {
            let mut entry = entry.map_err(|e| e.to_string())?;
            if entry.header().entry_type().is_dir() {
                continue;
            }
            let name = String::from_utf8(entry.path_bytes().into_owned())
                .map_err(|_| "non-UTF-8 archive path")?;
            let relative = name
                .strip_prefix(&format!("{stem}/"))
                .ok_or("archive root does not match release identity")?;
            // Every output was authorized against the metadata before any write.
            let output = destination.join(relative);
            fs::create_dir_all(output.parent().ok_or("invalid output path")?)
                .map_err(|e| e.to_string())?;
            let mut file = File::create_new(&output).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut file).map_err(|e| e.to_string())?;
            file.flush().map_err(|e| e.to_string())?;
            set_mode(&file, entry.header().mode().map_err(|e| e.to_string())?)?;
        }
        validate_tree(destination)?;
    }
    Ok(metadata)
}
fn open_archive(
    path: &Path,
) -> Result<tar::Archive<std::io::Take<flate2::read::GzDecoder<File>>>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    // Bound decompression including archive padding and extension records, not just payloads.
    Ok(tar::Archive::new(
        flate2::read::GzDecoder::new(file).take(MAX_BYTES + 64 * 1024 * 1024),
    ))
}
fn checked_archive(archive: &Path, expected_version: &str) -> Result<String, String> {
    require(
        plain_version(expected_version),
        "version must be plain exact SemVer",
    )?;
    let info = fs::symlink_metadata(archive).map_err(|e| e.to_string())?;
    require(
        regular_file(archive, &info)? && info.len() <= MAX_BYTES,
        "archive must be a bounded regular file",
    )?;
    let filename = archive
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid archive filename")?;
    require(
        filename == format!("pisct-{expected_version}-{TARGET}.tar.gz"),
        "archive filename does not match release identity",
    )?;
    let checksum_path = archive.with_file_name(format!("{filename}.sha256"));
    let info = fs::symlink_metadata(&checksum_path).map_err(|e| e.to_string())?;
    require(
        regular_file(&checksum_path, &info)? && info.len() < 4096,
        "adjacent archive checksum is required",
    )?;
    let checksum = fs::read_to_string(checksum_path).map_err(|e| e.to_string())?;
    let digest_value = checksum
        .get(..64)
        .ok_or("invalid adjacent checksum record")?;
    require(
        hex(digest_value, 64) && checksum == format!("{digest_value}  {filename}\n"),
        "invalid adjacent checksum record",
    )?;
    require(
        digest(File::open(archive).map_err(|e| e.to_string())?)? == digest_value,
        "archive checksum mismatch",
    )?;
    Ok(digest_value.to_owned())
}

pub(super) fn archive_version(archive: &Path) -> Result<String, String> {
    let name = archive
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid archive filename")?;
    let version = name
        .strip_prefix("pisct-")
        .and_then(|name| name.strip_suffix(&format!("-{TARGET}.tar.gz")))
        .ok_or("invalid archive filename")?;
    require(plain_version(version), "invalid archive version")?;
    Ok(version.to_owned())
}

pub(super) fn validate_archive(archive: &Path, expected: Option<&str>) -> Result<Metadata, String> {
    let version = archive_version(archive)?;
    require(
        expected.is_none_or(|expected| expected == version),
        "release version mismatch",
    )?;
    let checksum = checked_archive(archive, &version)?;
    let metadata = inspect_archive(archive, &version, None)?;
    require(
        digest(File::open(archive).map_err(|e| e.to_string())?)? == checksum,
        "archive changed during validation",
    )?;
    Ok(metadata)
}

pub(super) fn contract() -> serde_json::Value {
    serde_json::json!({"target":TARGET,"binary_names":[BINARY],"component_names":[],
        "metadata":METADATA,"required_files":REQUIRED,"max_bytes":MAX_BYTES,"max_files":MAX_FILES})
}

pub(super) fn extract(
    archive: &Path,
    destination: &Path,
    expected_version: &str,
) -> Result<Metadata, String> {
    let digest_value = checked_archive(archive, expected_version)?;
    let info = fs::symlink_metadata(destination).map_err(|e| e.to_string())?;
    require(
        info.is_dir()
            && !redirected(&info)
            && fs::read_dir(destination)
                .map_err(|e| e.to_string())?
                .next()
                .is_none(),
        "extraction destination must be an empty regular directory",
    )?;
    let metadata = inspect_archive(archive, expected_version, Some(destination))?;
    require(
        digest(File::open(archive).map_err(|e| e.to_string())?)? == digest_value,
        "archive changed during extraction",
    )?;
    Ok(metadata)
}

#[cfg(test)]
mod tests;
