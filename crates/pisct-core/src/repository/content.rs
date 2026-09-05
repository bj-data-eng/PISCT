use std::fmt;

use pisct_git::{BlobEvidence, BlobMode, FileReferenceObservation, RepoPath};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{CoreError, ErrorKind, Phase, RepositoryKey, Result};

use super::{MAX_WORKTREE_LOCATION_BYTES, RepositoryRevision};

/// Repository-explicit live file-reference observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct RepositoryFileReference {
    repository: RepositoryKey,
    repository_revision: RepositoryRevision,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::FileReferenceObservationSchema")
    )]
    observation: FileReferenceObservation,
}

impl RepositoryFileReference {
    #[must_use]
    pub const fn new(
        repository: RepositoryKey,
        repository_revision: RepositoryRevision,
        observation: FileReferenceObservation,
    ) -> Self {
        Self {
            repository,
            repository_revision,
            observation,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn repository_revision(&self) -> RepositoryRevision {
        self.repository_revision
    }

    #[must_use]
    pub const fn observation(&self) -> &FileReferenceObservation {
        &self.observation
    }
}

/// Repository-explicit immutable blob evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RepositoryBlobEvidence {
    repository: RepositoryKey,
    repository_revision: RepositoryRevision,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::RepoPathSchema")
    )]
    path: RepoPath,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::BlobModeSchema")
    )]
    mode: BlobMode,
    #[cfg_attr(feature = "json-schema", schemars(length(max = 16777216)))]
    content: Box<[u8]>,
}

impl RepositoryBlobEvidence {
    const MAX_CONTENT_BYTES: usize = 16 * 1024 * 1024;

    pub(crate) fn new(
        repository: RepositoryKey,
        repository_revision: RepositoryRevision,
        evidence: BlobEvidence,
    ) -> Result<Self> {
        if evidence.content().len() > Self::MAX_CONTENT_BYTES {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Repository,
                "repository blob result exceeds the public evidence limit",
            ));
        }
        Ok(Self {
            repository,
            repository_revision,
            path: evidence.path().clone(),
            mode: evidence.mode(),
            content: evidence.content().into(),
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn repository_revision(&self) -> RepositoryRevision {
        self.repository_revision
    }

    #[must_use]
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    #[must_use]
    pub const fn mode(&self) -> BlobMode {
        self.mode
    }

    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.content
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryBlobEvidenceWire {
    repository: RepositoryKey,
    repository_revision: RepositoryRevision,
    path: RepoPath,
    mode: BlobMode,
    content: BoundedRepositoryBlobContent,
}

struct BoundedRepositoryBlobContent(Vec<u8>);

impl<'de> Deserialize<'de> for BoundedRepositoryBlobContent {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> de::Visitor<'de> for Visitor {
            type Value = BoundedRepositoryBlobContent;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    formatter,
                    "at most {} repository blob bytes",
                    RepositoryBlobEvidence::MAX_CONTENT_BYTES
                )
            }

            fn visit_seq<A>(self, mut sequence: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                let mut bytes = Vec::new();
                while let Some(byte) = sequence.next_element::<u8>()? {
                    if bytes.len() == RepositoryBlobEvidence::MAX_CONTENT_BYTES {
                        return Err(de::Error::custom(
                            "repository blob result exceeds the public evidence limit",
                        ));
                    }
                    bytes.push(byte);
                }
                Ok(BoundedRepositoryBlobContent(bytes))
            }
        }

        deserializer.deserialize_seq(Visitor)
    }
}

impl<'de> Deserialize<'de> for RepositoryBlobEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryBlobEvidenceWire::deserialize(deserializer)?;
        if wire.mode == BlobMode::Symlink {
            if wire.content.0.len() > MAX_WORKTREE_LOCATION_BYTES {
                return Err(de::Error::custom(
                    "repository symlink target exceeds the path limit",
                ));
            }
            std::str::from_utf8(&wire.content.0)
                .map_err(|_| de::Error::custom("repository symlink target is not UTF-8"))?;
        }
        Ok(Self {
            repository: wire.repository,
            repository_revision: wire.repository_revision,
            path: wire.path,
            mode: wire.mode,
            content: wire.content.0.into_boxed_slice(),
        })
    }
}
