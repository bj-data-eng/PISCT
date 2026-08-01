use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::{
    lifecycle_oracle::ImportFixtureAuthority,
    scenario_model::{ScenarioDocument, ValidatedScenario, validate_scenario},
};

pub(crate) const MAX_SCENARIO_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScenarioLoadError {
    source: PathBuf,
    location: String,
    detail: String,
}

impl ScenarioLoadError {
    fn new(source: &Path, location: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            source: source.to_owned(),
            location: location.into(),
            detail: detail.into(),
        }
    }
}

impl fmt::Display for ScenarioLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} at {}: {}",
            self.source.display(),
            self.location,
            self.detail
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixturePacketDeclarations {
    schema: u64,
    packets: Vec<FixturePacketDeclaration>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixturePacketDeclaration {
    id: String,
    path: String,
    #[serde(default)]
    import_authority: Option<ImportFixtureAuthorityDeclaration>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportFixtureAuthorityDeclaration {
    project_folder: String,
    project_path: String,
    packet_digest: String,
    document_count: u32,
    retired_allocation_count: u32,
}

pub(crate) fn parse_scenario_bytes(
    source: &Path,
    bytes: &[u8],
) -> Result<ValidatedScenario, ScenarioLoadError> {
    if bytes.len() > MAX_SCENARIO_BYTES {
        return Err(ScenarioLoadError::new(
            source,
            "$",
            format!("scenario exceeds {MAX_SCENARIO_BYTES} bytes"),
        ));
    }
    let document = serde_json::from_slice::<ScenarioDocument>(bytes).map_err(|error| {
        ScenarioLoadError::new(
            source,
            format!("line {} column {}", error.line(), error.column()),
            format!("scenario schema rejected JSON: {error}"),
        )
    })?;
    let fixture_packets = fixture_packets(source)?;
    validate_scenario(source, document, &fixture_packets)
        .map_err(|error| ScenarioLoadError::new(source, error.location, error.detail))
}

pub(crate) fn load_scenario_file(path: &Path) -> Result<ValidatedScenario, ScenarioLoadError> {
    let manifest_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = path.strip_prefix(manifest_root).unwrap_or(path);
    let file = fs::File::open(path)
        .map_err(|error| ScenarioLoadError::new(source, "$", format!("read failed: {error}")))?;
    let mut bytes = Vec::with_capacity(MAX_SCENARIO_BYTES.min(64 * 1024));
    file.take((MAX_SCENARIO_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| ScenarioLoadError::new(source, "$", format!("read failed: {error}")))?;
    parse_scenario_bytes(source, &bytes)
}

pub(crate) fn discover_scenario_files(root: &Path) -> Result<Vec<PathBuf>, ScenarioLoadError> {
    let mut pending = vec![root.to_owned()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory).map_err(|error| {
            ScenarioLoadError::new(root, "$", format!("discovery failed: {error}"))
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                ScenarioLoadError::new(root, "$", format!("discovery failed: {error}"))
            })?;
            let file_type = entry.file_type().map_err(|error| {
                ScenarioLoadError::new(root, "$", format!("discovery failed: {error}"))
            })?;
            let path = entry.path();
            if file_type.is_symlink() {
                return Err(ScenarioLoadError::new(
                    &path,
                    "$",
                    "scenario discovery rejects symbolic links",
                ));
            }
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file()
                && path
                    .extension()
                    .is_some_and(|extension| extension == "json")
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn fixture_packets(
    source: &Path,
) -> Result<BTreeMap<String, Option<ImportFixtureAuthority>>, ScenarioLoadError> {
    let declaration_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/fixtures/packets.json");
    let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/fixtures");
    let declarations =
        serde_json::from_str::<FixturePacketDeclarations>(include_str!("fixtures/packets.json"))
            .map_err(|error| {
                ScenarioLoadError::new(
                    &declaration_path,
                    format!("line {} column {}", error.line(), error.column()),
                    format!("fixture packet declarations are invalid: {error}"),
                )
            })?;
    if declarations.schema != 1 {
        return Err(ScenarioLoadError::new(
            &declaration_path,
            "$.schema",
            "fixture packet declaration schema must equal 1",
        ));
    }
    let canonical_root = fixture_root.canonicalize().map_err(|error| {
        ScenarioLoadError::new(
            &declaration_path,
            "$.packets",
            format!("fixture root cannot be canonicalized: {error}"),
        )
    })?;
    let mut ids = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut packets = BTreeMap::new();
    for (index, packet) in declarations.packets.iter().enumerate() {
        if packet.id.is_empty()
            || !packet
                .id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(ScenarioLoadError::new(
                &declaration_path,
                format!("$.packets[{index}].id"),
                "fixture packet id is not normalized lowercase-kebab",
            ));
        }
        if !ids.insert(packet.id.as_str()) {
            return Err(ScenarioLoadError::new(
                &declaration_path,
                format!("$.packets[{index}].id"),
                "duplicate fixture packet id",
            ));
        }
        validate_fixture_packet_path(
            source,
            &declaration_path,
            &canonical_root,
            index,
            &packet.path,
        )?;
        if !paths.insert(packet.path.clone()) {
            return Err(ScenarioLoadError::new(
                &declaration_path,
                format!("$.packets[{index}].path"),
                "duplicate fixture packet path",
            ));
        }
        let import_authority = packet
            .import_authority
            .as_ref()
            .map(|authority| {
                ImportFixtureAuthority::new(
                    authority.project_folder.clone(),
                    &authority.project_path,
                    authority.packet_digest.clone(),
                    authority.document_count,
                    authority.retired_allocation_count,
                )
                .map_err(|detail| {
                    ScenarioLoadError::new(
                        &declaration_path,
                        format!("$.packets[{index}].import_authority"),
                        detail,
                    )
                })
            })
            .transpose()?;
        packets.insert(packet.path.clone(), import_authority);
    }
    Ok(packets)
}

fn validate_fixture_packet_path(
    source: &Path,
    declaration_path: &Path,
    canonical_root: &Path,
    index: usize,
    relative: &str,
) -> Result<(), ScenarioLoadError> {
    if relative.is_empty()
        || relative.starts_with('/')
        || relative.ends_with('/')
        || relative.contains('\\')
        || relative.contains("//")
        || relative
            .split('/')
            .any(|component| matches!(component, "" | "." | ".."))
    {
        return Err(ScenarioLoadError::new(
            declaration_path,
            format!("$.packets[{index}].path"),
            format!("fixture packet path {relative:?} is not normalized"),
        ));
    }
    let packet = canonical_root
        .join(relative)
        .canonicalize()
        .map_err(|error| {
            ScenarioLoadError::new(
                declaration_path,
                format!("$.packets[{index}].path"),
                format!(
                    "fixture packet used by {} is unavailable: {error}",
                    source.display()
                ),
            )
        })?;
    if !packet.starts_with(canonical_root) || !packet.is_dir() {
        return Err(ScenarioLoadError::new(
            declaration_path,
            format!("$.packets[{index}].path"),
            "fixture packet escapes the fixture root or is not a directory",
        ));
    }
    reject_symlinks(declaration_path, index, &packet)?;
    Ok(())
}

fn reject_symlinks(
    declaration_path: &Path,
    index: usize,
    root: &Path,
) -> Result<(), ScenarioLoadError> {
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory).map_err(|error| {
            ScenarioLoadError::new(
                declaration_path,
                format!("$.packets[{index}].path"),
                format!("fixture packet cannot be inspected: {error}"),
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                ScenarioLoadError::new(
                    declaration_path,
                    format!("$.packets[{index}].path"),
                    format!("fixture packet cannot be inspected: {error}"),
                )
            })?;
            let file_type = entry.file_type().map_err(|error| {
                ScenarioLoadError::new(
                    declaration_path,
                    format!("$.packets[{index}].path"),
                    format!("fixture packet cannot be inspected: {error}"),
                )
            })?;
            if file_type.is_symlink() {
                return Err(ScenarioLoadError::new(
                    declaration_path,
                    format!("$.packets[{index}].path"),
                    format!(
                        "fixture packet contains symbolic link {}",
                        entry.path().display()
                    ),
                ));
            }
            if file_type.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_checked_in_scenarios() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/scenario_cases/schema-v1");
    let files = discover_scenario_files(&root).expect("checked-in scenario discovery");
    assert!(!files.is_empty(), "checked-in scenario cases are absent");
    assert!(files.windows(2).all(|pair| pair[0] < pair[1]));
    for file in files {
        load_scenario_file(&file)
            .unwrap_or_else(|error| panic!("checked-in valid scenario rejected: {error}"));
    }
}
