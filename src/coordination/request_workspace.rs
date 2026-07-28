use std::{
    fmt,
    path::{Path, PathBuf},
};

use rmcp::{
    handler::server::common::{AsRequestContext, FromContextPart},
    model::Meta,
};

use super::{
    domain::CanonicalRepositoryRoot,
    git_adapter::{GitAdapterError, RepositoryObservation, inspect_worktree},
    sha256,
};

const TURN_METADATA_KEY: &str = "x-codex-turn-metadata";
const WORKSPACES_KEY: &str = "workspaces";
const MAX_WORKTREE_PATH_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone)]
pub(super) struct CallerMetadata(Meta);

impl CallerMetadata {
    #[cfg(test)]
    pub(super) fn for_worktree(worktree: &Path) -> Self {
        let mut meta = Meta::new();
        meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    worktree.to_string_lossy(): {
                        "associated_remote_urls": {},
                        "has_changes": false
                    }
                }
            }),
        );
        Self(meta)
    }

    #[cfg(test)]
    pub(super) fn without_turn_metadata() -> Self {
        Self(Meta::new())
    }

    pub(super) const fn meta(&self) -> &Meta {
        &self.0
    }
}

impl<C> FromContextPart<C> for CallerMetadata
where
    C: AsRequestContext,
{
    fn from_context_part(context: &mut C) -> Result<Self, rmcp::ErrorData> {
        Ok(Self(context.as_request_context().meta.clone()))
    }
}

#[derive(Debug, Clone)]
pub(super) struct CallerWorkspace {
    observation: RepositoryObservation,
    workspace_key: String,
    workspace_title: String,
}

impl CallerWorkspace {
    pub(super) async fn resolve(metadata: &CallerMetadata) -> Result<Self, CallerWorkspaceError> {
        let worktree = worktree_from_meta(metadata.meta())?;
        let observation = inspect_worktree(&worktree)
            .await
            .map_err(CallerWorkspaceError::Git)?;
        let workspace_title = workspace_title(&observation)?;
        let workspace_key = workspace_key(&workspace_title, observation.repository_directory())?;
        Ok(Self {
            observation,
            workspace_key,
            workspace_title,
        })
    }

    pub(super) async fn resolve_for_role(
        metadata: &CallerMetadata,
    ) -> Result<Option<Self>, CallerWorkspaceError> {
        match Self::resolve(metadata).await {
            Ok(caller) => Ok(Some(caller)),
            Err(
                CallerWorkspaceError::MissingTurnMetadata | CallerWorkspaceError::MissingWorkspaces,
            ) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) const fn observation(&self) -> &RepositoryObservation {
        &self.observation
    }

    pub(super) fn worktree_root(&self) -> &Path {
        Path::new(self.observation.worktree_root().as_str())
    }

    pub(super) const fn repository_directory(&self) -> &CanonicalRepositoryRoot {
        self.observation.repository_directory()
    }

    pub(super) fn workspace_key(&self) -> &str {
        &self.workspace_key
    }

    pub(super) fn workspace_title(&self) -> &str {
        &self.workspace_title
    }
}

#[derive(Debug)]
pub(super) enum CallerWorkspaceError {
    MissingTurnMetadata,
    MissingWorkspaces,
    AmbiguousWorkspaces,
    InvalidWorktreePath,
    InvalidWorkspaceTitle,
    Git(GitAdapterError),
}

impl fmt::Display for CallerWorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTurnMetadata => {
                formatter.write_str("request is missing Codex turn workspace metadata")
            }
            Self::MissingWorkspaces => formatter.write_str("request has no active Codex workspace"),
            Self::AmbiguousWorkspaces => {
                formatter.write_str("request has more than one active Codex workspace")
            }
            Self::InvalidWorktreePath => formatter.write_str("request workspace path is invalid"),
            Self::InvalidWorkspaceTitle => {
                formatter.write_str("caller repository has no valid workspace title")
            }
            Self::Git(error) => write!(
                formatter,
                "request workspace is not a trusted Git worktree: {error}"
            ),
        }
    }
}

impl std::error::Error for CallerWorkspaceError {}

fn worktree_from_meta(meta: &Meta) -> Result<PathBuf, CallerWorkspaceError> {
    let turn = meta
        .0
        .get(TURN_METADATA_KEY)
        .and_then(serde_json::Value::as_object)
        .ok_or(CallerWorkspaceError::MissingTurnMetadata)?;
    let workspaces = turn
        .get(WORKSPACES_KEY)
        .and_then(serde_json::Value::as_object)
        .ok_or(CallerWorkspaceError::MissingWorkspaces)?;
    if workspaces.is_empty() {
        return Err(CallerWorkspaceError::MissingWorkspaces);
    }
    if workspaces.len() != 1 {
        return Err(CallerWorkspaceError::AmbiguousWorkspaces);
    }
    let (path, details) = workspaces
        .iter()
        .next()
        .ok_or(CallerWorkspaceError::MissingWorkspaces)?;
    if !details.is_object()
        || path.is_empty()
        || path.len() > MAX_WORKTREE_PATH_BYTES
        || path.chars().any(char::is_control)
        || !Path::new(path).is_absolute()
    {
        return Err(CallerWorkspaceError::InvalidWorktreePath);
    }
    Ok(PathBuf::from(path))
}

fn workspace_title(observation: &RepositoryObservation) -> Result<String, CallerWorkspaceError> {
    let common_directory = Path::new(observation.repository_directory().as_str());
    let repository_root = common_directory
        .parent()
        .ok_or(CallerWorkspaceError::InvalidWorkspaceTitle)?;
    let title = repository_root
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(CallerWorkspaceError::InvalidWorkspaceTitle)?;
    if title.is_empty() || title.chars().any(char::is_control) {
        return Err(CallerWorkspaceError::InvalidWorkspaceTitle);
    }
    Ok(title.to_owned())
}

fn workspace_key(
    title: &str,
    repository_directory: &CanonicalRepositoryRoot,
) -> Result<String, CallerWorkspaceError> {
    let digest = sha256::digest_hex(repository_directory.as_str().as_bytes());
    let suffix = digest
        .strip_prefix("sha256:")
        .and_then(|hex| hex.get(..12))
        .ok_or(CallerWorkspaceError::InvalidWorkspaceTitle)?;
    Ok(format!("{title}-{suffix}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_and_ambiguous_metadata_fail_before_git_inspection() {
        let missing = CallerMetadata(Meta::new());
        assert!(matches!(
            CallerWorkspace::resolve(&missing).await,
            Err(CallerWorkspaceError::MissingTurnMetadata)
        ));

        let mut ambiguous_meta = Meta::new();
        ambiguous_meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    "/tmp/one": {},
                    "/tmp/two": {}
                }
            }),
        );
        let ambiguous = CallerMetadata(ambiguous_meta);
        assert!(matches!(
            CallerWorkspace::resolve(&ambiguous).await,
            Err(CallerWorkspaceError::AmbiguousWorkspaces)
        ));
    }

    #[tokio::test]
    async fn repository_workspace_is_derived_from_request_metadata() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical repository");
        let caller = CallerWorkspace::resolve(&CallerMetadata::for_worktree(&root))
            .await
            .expect("caller workspace");
        assert_eq!(caller.worktree_root(), root);
        assert!(caller.workspace_key().starts_with("surgeist-agent-"));
        assert_eq!(caller.workspace_title(), "surgeist-agent");
    }

    #[tokio::test]
    async fn role_resolution_allows_absent_but_not_ambiguous_workspace_metadata() {
        assert!(
            CallerWorkspace::resolve_for_role(&CallerMetadata::without_turn_metadata())
                .await
                .expect("missing role metadata")
                .is_none()
        );

        let mut ambiguous_meta = Meta::new();
        ambiguous_meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    "/tmp/one": {},
                    "/tmp/two": {}
                }
            }),
        );
        assert!(matches!(
            CallerWorkspace::resolve_for_role(&CallerMetadata(ambiguous_meta)).await,
            Err(CallerWorkspaceError::AmbiguousWorkspaces)
        ));
    }

    #[tokio::test]
    async fn relative_and_non_git_workspace_roots_are_rejected() {
        let mut relative_meta = Meta::new();
        relative_meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    "relative/repository": {}
                }
            }),
        );
        assert!(matches!(
            CallerWorkspace::resolve(&CallerMetadata(relative_meta)).await,
            Err(CallerWorkspaceError::InvalidWorktreePath)
        ));

        let non_git = std::env::temp_dir().join(format!(
            "surgeist-request-workspace-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir(&non_git).expect("non-Git workspace");
        let result = CallerWorkspace::resolve(&CallerMetadata::for_worktree(&non_git)).await;
        std::fs::remove_dir(&non_git).expect("remove non-Git workspace");
        assert!(matches!(result, Err(CallerWorkspaceError::Git(_))));
    }
}
