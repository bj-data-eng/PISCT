use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::{Path, PathBuf},
};

use gix::bstr::ByteSlice;
use serde::{Deserialize, Serialize};

use super::sha256;

use super::domain::{ContentDigest, ModelError, RepositoryRelativePath};

const STATUS_DIGEST_FRAME: &[u8] = b"surgeist-agent:coordination:git-status:v1";

#[derive(Debug)]
pub(super) enum StatusError {
    NonUtf8Path,
    InvalidPath(ModelError),
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    UnsupportedEntry(PathBuf),
    Digest(ModelError),
}

impl fmt::Display for StatusError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonUtf8Path => formatter.write_str("Git status contains a non-UTF-8 path"),
            Self::InvalidPath(error) | Self::Digest(error) => error.fmt(formatter),
            Self::Read { path, source } => {
                write!(
                    formatter,
                    "cannot fingerprint '{}': {source}",
                    path.display()
                )
            }
            Self::UnsupportedEntry(path) => {
                write!(
                    formatter,
                    "status path '{}' is not a regular file or symbolic link",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for StatusError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StatusPlane {
    Index,
    Worktree,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct StatusEntry {
    path: RepositoryRelativePath,
    planes: BTreeSet<StatusPlane>,
    digest: ContentDigest,
}

impl StatusEntry {
    pub(super) const fn path(&self) -> &RepositoryRelativePath {
        &self.path
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct StatusSnapshot {
    entries: Vec<StatusEntry>,
    digest: ContentDigest,
}

impl StatusSnapshot {
    pub(super) fn from_gix(
        repository: &gix::Repository,
        worktree: &Path,
    ) -> Result<Self, StatusError> {
        let items = repository
            .status(gix::progress::Discard)
            .map_err(backend)?
            .untracked_files(gix::status::UntrackedFiles::Files)
            .index_worktree_submodules(None)
            .into_iter(Vec::<gix::bstr::BString>::new())
            .map_err(backend)?;
        let mut by_path = BTreeMap::<RepositoryRelativePath, RawStatus>::new();
        for item in items {
            let item = item.map_err(backend)?;
            let path = item
                .location()
                .to_str()
                .map_err(|_| StatusError::NonUtf8Path)?;
            let path = RepositoryRelativePath::normalize(path.to_owned())
                .map_err(StatusError::InvalidPath)?;
            let raw = by_path.entry(path).or_default();
            match &item {
                gix::status::Item::IndexWorktree(change) => {
                    raw.planes.insert(StatusPlane::Worktree);
                    raw.details.push(format!("{:?}", change.summary()));
                }
                gix::status::Item::TreeIndex(change) => {
                    raw.planes.insert(StatusPlane::Index);
                    raw.details.push(format!("{change:?}"));
                }
            }
        }

        let mut entries = Vec::with_capacity(by_path.len());
        for (path, mut raw) in by_path {
            raw.details.sort();
            let worktree_fingerprint = if raw.planes.contains(&StatusPlane::Worktree) {
                fingerprint_worktree_path(worktree, &path)?
            } else {
                Vec::new()
            };
            let mut framed = Vec::new();
            append_part(&mut framed, path.as_str().as_bytes());
            for plane in &raw.planes {
                append_part(&mut framed, format!("{plane:?}").as_bytes());
            }
            for detail in raw.details {
                append_part(&mut framed, detail.as_bytes());
            }
            append_part(&mut framed, &worktree_fingerprint);
            entries.push(StatusEntry {
                path,
                planes: raw.planes,
                digest: digest(&framed)?,
            });
        }

        let mut framed = Vec::new();
        append_part(&mut framed, STATUS_DIGEST_FRAME);
        for entry in &entries {
            append_part(&mut framed, entry.path.as_str().as_bytes());
            append_part(&mut framed, entry.digest.as_str().as_bytes());
        }
        Ok(Self {
            entries,
            digest: digest(&framed)?,
        })
    }

    pub(super) fn entries(&self) -> &[StatusEntry] {
        &self.entries
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }

    #[cfg(test)]
    pub(super) const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    pub(super) const fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn entry_map(&self) -> BTreeMap<&RepositoryRelativePath, &ContentDigest> {
        self.entries
            .iter()
            .map(|entry| (entry.path(), entry.digest()))
            .collect()
    }
}

#[derive(Default)]
struct RawStatus {
    planes: BTreeSet<StatusPlane>,
    details: Vec<String>,
}

fn fingerprint_worktree_path(
    worktree: &Path,
    path: &RepositoryRelativePath,
) -> Result<Vec<u8>, StatusError> {
    let absolute = worktree.join(path.as_str());
    let metadata = match fs::symlink_metadata(&absolute) {
        Ok(metadata) => metadata,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(b"missing".to_vec());
        }
        Err(source) => {
            return Err(StatusError::Read {
                path: absolute,
                source,
            });
        }
    };
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(&absolute).map_err(|source| StatusError::Read {
            path: absolute,
            source,
        })?;
        let target = target
            .to_str()
            .ok_or(StatusError::NonUtf8Path)?
            .as_bytes()
            .to_vec();
        let mut framed = b"symlink".to_vec();
        append_part(&mut framed, &target);
        return Ok(framed);
    }
    if metadata.is_file() {
        let mut framed = b"file".to_vec();
        append_part(
            &mut framed,
            &fs::read(&absolute).map_err(|source| StatusError::Read {
                path: absolute,
                source,
            })?,
        );
        return Ok(framed);
    }
    Err(StatusError::UnsupportedEntry(absolute))
}

fn digest(bytes: &[u8]) -> Result<ContentDigest, StatusError> {
    ContentDigest::parse(sha256::digest_hex(bytes)).map_err(StatusError::Digest)
}

fn append_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

fn backend(error: impl fmt::Display) -> StatusError {
    StatusError::Read {
        path: PathBuf::from("<git-status>"),
        source: std::io::Error::other(error.to_string()),
    }
}
