use std::{
    collections::BTreeMap,
    fmt, fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

use super::sha256;

use super::{
    bootstrap::parse_document_file, domain::ContentDigest, path::HierarchyPath,
    renderer::GeneratedProjectCandidate,
};

#[derive(Debug)]
pub(super) enum DriftError {
    InvalidRoot(PathBuf),
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    Symlink(PathBuf),
    InvalidEntry(PathBuf),
}

impl fmt::Display for DriftError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRoot(path) => {
                write!(
                    formatter,
                    "drift root '{}' is not the owned project folder",
                    path.display()
                )
            }
            Self::Read { path, source } => {
                write!(
                    formatter,
                    "cannot read drift path '{}': {source}",
                    path.display()
                )
            }
            Self::Symlink(path) => {
                write!(formatter, "drift path '{}' is a symlink", path.display())
            }
            Self::InvalidEntry(path) => {
                write!(
                    formatter,
                    "drift path '{}' is not a normalized regular entry",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for DriftError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DriftEntry {
    path: String,
    expected_digest: Option<ContentDigest>,
    observed_digest: Option<ContentDigest>,
}

impl DriftEntry {
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    pub(super) const fn expected_digest(&self) -> Option<&ContentDigest> {
        self.expected_digest.as_ref()
    }

    pub(super) const fn observed_digest(&self) -> Option<&ContentDigest> {
        self.observed_digest.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DriftPreview {
    added: Vec<DriftEntry>,
    removed: Vec<DriftEntry>,
    changed: Vec<DriftEntry>,
    unexpected: Vec<DriftEntry>,
}

impl DriftPreview {
    pub(super) fn added(&self) -> &[DriftEntry] {
        &self.added
    }

    pub(super) fn removed(&self) -> &[DriftEntry] {
        &self.removed
    }

    pub(super) fn changed(&self) -> &[DriftEntry] {
        &self.changed
    }

    pub(super) fn unexpected(&self) -> &[DriftEntry] {
        &self.unexpected
    }

    pub(super) const fn is_clean(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
            && self.unexpected.is_empty()
    }

    pub(super) fn digest(&self) -> ContentDigest {
        let mut framed = b"surgeist-agent:coordination:generated-drift:v1".to_vec();
        for (kind, entries) in [
            ("added", self.added()),
            ("removed", self.removed()),
            ("changed", self.changed()),
            ("unexpected", self.unexpected()),
        ] {
            for entry in entries {
                append_digest_part(&mut framed, kind.as_bytes());
                append_digest_part(&mut framed, entry.path().as_bytes());
                append_digest_part(
                    &mut framed,
                    entry
                        .expected_digest()
                        .map_or("", ContentDigest::as_str)
                        .as_bytes(),
                );
                append_digest_part(
                    &mut framed,
                    entry
                        .observed_digest()
                        .map_or("", ContentDigest::as_str)
                        .as_bytes(),
                );
            }
        }
        ContentDigest::parse(sha256::digest_hex(&framed))
            .expect("sha256 helper emits a canonical drift digest")
    }
}

fn append_digest_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

impl GeneratedProjectCandidate {
    pub(super) fn preview_drift(
        &self,
        existing_project_folder: Option<&Path>,
    ) -> Result<DriftPreview, DriftError> {
        let expected = expected_files(self);
        let Some(root) = existing_project_folder else {
            return Ok(missing_folder_preview(self.project_folder(), &expected));
        };
        let metadata = match fs::symlink_metadata(root) {
            Ok(metadata) => metadata,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(missing_folder_preview(self.project_folder(), &expected));
            }
            Err(source) => {
                return Err(DriftError::Read {
                    path: root.to_path_buf(),
                    source,
                });
            }
        };
        if metadata.file_type().is_symlink() {
            return Err(DriftError::Symlink(root.to_path_buf()));
        }
        let expected_folder_name = self
            .project_folder()
            .rsplit_once('/')
            .map_or(self.project_folder(), |(_, folder)| folder);
        if !metadata.is_dir()
            || root.file_name().and_then(std::ffi::OsStr::to_str) != Some(expected_folder_name)
        {
            return Err(DriftError::InvalidRoot(root.to_path_buf()));
        }

        let mut observed = BTreeMap::new();
        collect_regular_files(root, root, &mut observed)?;
        let mut added = Vec::new();
        let mut changed = Vec::new();
        for (relative_path, expected_digest) in &expected {
            let path = format!("{}/{relative_path}", self.project_folder());
            match observed.remove(relative_path) {
                None => added.push(DriftEntry {
                    path,
                    expected_digest: Some(expected_digest.clone()),
                    observed_digest: None,
                }),
                Some(observed_digest) if observed_digest != *expected_digest => {
                    changed.push(DriftEntry {
                        path,
                        expected_digest: Some(expected_digest.clone()),
                        observed_digest: Some(observed_digest),
                    });
                }
                Some(_) => {}
            }
        }

        let mut removed = Vec::new();
        let mut unexpected = Vec::new();
        for (relative_path, observed_digest) in observed {
            let entry = DriftEntry {
                path: format!("{}/{relative_path}", self.project_folder()),
                expected_digest: None,
                observed_digest: Some(observed_digest),
            };
            if canonical_generated_path(expected_folder_name, self.project_path(), &relative_path) {
                removed.push(entry);
            } else {
                unexpected.push(entry);
            }
        }
        Ok(DriftPreview {
            added,
            removed,
            changed,
            unexpected,
        })
    }
}

fn expected_files(candidate: &GeneratedProjectCandidate) -> BTreeMap<String, ContentDigest> {
    let prefix = format!("{}/", candidate.project_folder());
    candidate
        .files()
        .iter()
        .map(|file| {
            (
                file.path()
                    .as_str()
                    .strip_prefix(&prefix)
                    .expect("candidate paths are constrained to their project folder")
                    .to_owned(),
                file.digest().clone(),
            )
        })
        .collect()
}

fn missing_folder_preview(
    project_folder: &str,
    expected: &BTreeMap<String, ContentDigest>,
) -> DriftPreview {
    let added = expected
        .iter()
        .map(|(path, digest)| DriftEntry {
            path: format!("{project_folder}/{path}"),
            expected_digest: Some(digest.clone()),
            observed_digest: None,
        })
        .collect();
    DriftPreview {
        added,
        removed: Vec::new(),
        changed: Vec::new(),
        unexpected: Vec::new(),
    }
}

fn collect_regular_files(
    root: &Path,
    directory: &Path,
    output: &mut BTreeMap<String, ContentDigest>,
) -> Result<(), DriftError> {
    let entries = fs::read_dir(directory).map_err(|source| DriftError::Read {
        path: directory.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| DriftError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|source| DriftError::Read {
            path: path.clone(),
            source,
        })?;
        if metadata.file_type().is_symlink() {
            return Err(DriftError::Symlink(path));
        }
        let relative_path = normalized_relative_path(root, &path)?;
        if metadata.is_dir() {
            collect_regular_files(root, &path, output)?;
        } else if metadata.is_file() {
            let mut file = fs::File::open(&path).map_err(|source| DriftError::Read {
                path: path.clone(),
                source,
            })?;
            let opened_metadata = file.metadata().map_err(|source| DriftError::Read {
                path: path.clone(),
                source,
            })?;
            if !opened_metadata.is_file() {
                return Err(DriftError::InvalidEntry(path));
            }
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)
                .map_err(|source| DriftError::Read {
                    path: path.clone(),
                    source,
                })?;
            output.insert(relative_path, digest(&bytes));
        } else {
            return Err(DriftError::InvalidEntry(path));
        }
    }
    Ok(())
}

fn normalized_relative_path(root: &Path, path: &Path) -> Result<String, DriftError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| DriftError::InvalidEntry(path.to_path_buf()))?;
    let mut components = Vec::new();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err(DriftError::InvalidEntry(path.to_path_buf()));
        };
        let component = component
            .to_str()
            .ok_or_else(|| DriftError::InvalidEntry(path.to_path_buf()))?;
        if component.is_empty()
            || matches!(component, "." | "..")
            || component.contains(['\\', '/', '\0'])
        {
            return Err(DriftError::InvalidEntry(path.to_path_buf()));
        }
        components.push(component);
    }
    if components.is_empty() {
        return Err(DriftError::InvalidEntry(path.to_path_buf()));
    }
    Ok(components.join("/"))
}

fn canonical_generated_path(
    project_folder_name: &str,
    project_path: &HierarchyPath,
    relative_path: &str,
) -> bool {
    relative_path == "manifest.json"
        || parse_document_file(project_folder_name, project_path, relative_path).is_ok()
}

fn digest(bytes: &[u8]) -> ContentDigest {
    ContentDigest::parse(sha256::digest_hex(bytes)).expect("sha256 helper emits a canonical digest")
}
