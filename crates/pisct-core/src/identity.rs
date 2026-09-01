//! Portable workspace-scoped logical identities.

use serde::{Deserialize, Serialize};

use crate::{ProjectPath, RepositoryName, WorkspaceName};

/// One project path in its portable workspace namespace.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectKey {
    workspace: WorkspaceName,
    project: ProjectPath,
}

impl ProjectKey {
    /// Combines a portable workspace name and workspace-local project path.
    #[must_use]
    pub const fn new(workspace: WorkspaceName, project: ProjectPath) -> Self {
        Self { workspace, project }
    }

    /// Returns the workspace namespace.
    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }

    /// Returns the workspace-local project path.
    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }
}

/// One stable repository name in its portable workspace namespace.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryKey {
    workspace: WorkspaceName,
    repository: RepositoryName,
}

impl RepositoryKey {
    /// Combines a portable workspace and workspace-local repository name.
    #[must_use]
    pub const fn new(workspace: WorkspaceName, repository: RepositoryName) -> Self {
        Self {
            workspace,
            repository,
        }
    }

    /// Returns the workspace namespace.
    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }

    /// Returns the stable repository name.
    #[must_use]
    pub const fn repository(&self) -> &RepositoryName {
        &self.repository
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PathCode;

    #[test]
    fn workspace_scopes_otherwise_equal_local_names() {
        let first = ProjectKey::new(
            WorkspaceName::new("one").expect("workspace"),
            ProjectPath::new(PathCode::new(1).expect("code")),
        );
        let second = ProjectKey::new(
            WorkspaceName::new("two").expect("workspace"),
            ProjectPath::new(PathCode::new(1).expect("code")),
        );
        assert_ne!(first, second);
    }
}
