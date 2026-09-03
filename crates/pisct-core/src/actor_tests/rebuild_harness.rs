use std::path::{Path, PathBuf};

use pisct_db::Database;
use pisct_git::{GitLimits, GitRuntime};

use super::super::{
    Command, CommandResult, CoreConfig, CoreOwner, MachineInputs, Query, QueryResult, RepositoryKey,
};

/// File-backed actor fixture that proves both incremental derivation and cold
/// recovery after every command boundary.
pub(super) struct CoreHarness {
    _directory: tempfile::TempDir,
    database_path: PathBuf,
    owner: Option<CoreOwner>,
}

impl CoreHarness {
    pub(super) async fn open() -> Self {
        let directory = tempfile::tempdir().expect("temporary core directory");
        let database_path = directory.path().join("core.db");
        let database = Database::open(&database_path)
            .await
            .expect("open harness database");
        let git = GitRuntime::new(GitLimits::default()).expect("create harness Git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("open core owner");
        let harness = Self {
            _directory: directory,
            database_path,
            owner: Some(owner),
        };
        harness.assert_independent_rebuild();
        harness
    }

    pub(super) fn owner(&self) -> &CoreOwner {
        self.owner.as_ref().expect("harness owner is open")
    }

    pub(super) fn domain(&self) -> &crate::state::DomainState {
        &self.owner().domain
    }

    fn owner_mut(&mut self) -> &mut CoreOwner {
        self.owner.as_mut().expect("harness owner is open")
    }

    /// Crosses the same serde boundary as a public transport, executes the
    /// command, then proves cold recovery regardless of success or failure.
    pub(super) async fn apply(&mut self, command: Command) -> crate::Result<CommandResult> {
        let command = serde_json::from_value(
            serde_json::to_value(command).expect("serialize public command"),
        )
        .expect("deserialize public command");
        let before_domain = self.owner().domain.clone();
        let before_projects = self.owner().projects.clone();
        let before_lifecycles = self.owner().lifecycles.clone();
        let before_repositories = self.owner().repositories.clone();
        let before_inputs = self.owner().machine_inputs.clone();
        let before_machine_basis = self.owner().machine.basis();
        let before_machine_digests = self.owner().machine.digests();
        let result = self.owner_mut().execute(command).await;
        if let Ok(value) = &result {
            let wire = serde_json::to_value(value).expect("serialize public command result");
            let decoded: CommandResult =
                serde_json::from_value(wire.clone()).expect("deserialize public command result");
            assert_eq!(
                serde_json::to_value(decoded).expect("reserialize public command result"),
                wire,
                "public result wire form is not canonical"
            );
        } else {
            let owner = self.owner();
            assert_eq!(owner.domain, before_domain, "failed command mutated domain");
            assert_eq!(
                owner.projects, before_projects,
                "failed command mutated planning"
            );
            assert_eq!(
                owner.lifecycles, before_lifecycles,
                "failed command mutated lifecycle"
            );
            assert_eq!(
                owner.repositories, before_repositories,
                "failed command mutated repositories"
            );
            assert_eq!(
                owner.machine_inputs, before_inputs,
                "failed command mutated machine inputs"
            );
            assert_eq!(owner.machine.basis(), before_machine_basis);
            assert_eq!(owner.machine.digests(), before_machine_digests);
        }
        self.assert_independent_rebuild();
        self.reopen_and_assert().await;
        result
    }

    /// Executes one public query at the FIFO actor boundary and gives reads
    /// the same rebuild/reopen proof as mutations.
    pub(super) async fn query(&mut self, query: Query) -> crate::Result<QueryResult> {
        let query =
            serde_json::from_value(serde_json::to_value(query).expect("serialize public query"))
                .expect("deserialize public query");
        let before_domain = self.owner().domain.clone();
        let before_projects = self.owner().projects.clone();
        let before_lifecycles = self.owner().lifecycles.clone();
        let before_repositories = self.owner().repositories.clone();
        let before_inputs = self.owner().machine_inputs.clone();
        let before_machine_basis = self.owner().machine.basis();
        let before_machine_digests = self.owner().machine.digests();
        let result = self.owner_mut().execute_query(query).await;
        if let Ok(value) = &result {
            let wire = serde_json::to_value(value).expect("serialize public query result");
            let decoded: QueryResult =
                serde_json::from_value(wire.clone()).expect("deserialize public query result");
            assert_eq!(
                serde_json::to_value(decoded).expect("reserialize public query result"),
                wire,
                "public query-result wire form is not canonical"
            );
        }
        let owner = self.owner();
        assert_eq!(owner.domain, before_domain, "query mutated domain");
        assert_eq!(owner.projects, before_projects, "query mutated planning");
        assert_eq!(
            owner.lifecycles, before_lifecycles,
            "query mutated lifecycle"
        );
        assert_eq!(
            owner.repositories, before_repositories,
            "query mutated repositories"
        );
        assert_eq!(
            owner.machine_inputs, before_inputs,
            "query mutated machine inputs"
        );
        assert_eq!(owner.machine.basis(), before_machine_basis);
        assert_eq!(owner.machine.digests(), before_machine_digests);
        self.assert_independent_rebuild();
        self.reopen_and_assert().await;
        result
    }

    pub(super) async fn reopen(&mut self) {
        self.assert_independent_rebuild();
        self.reopen_and_assert().await;
    }

    /// Performs repository preview and confirmation on one owner because the
    /// prepared physical observation is intentionally transient. Authority is
    /// rebuilt and cold-reopened only after the atomic confirmation.
    pub(super) async fn attach_repository(
        &mut self,
        key: &RepositoryKey,
        worktree: &Path,
    ) -> crate::RepositoryAttachment {
        let preview = self
            .owner_mut()
            .preview_repository(key, worktree)
            .await
            .expect("preview repository attachment");
        self.assert_independent_rebuild();
        let CommandResult::RepositoryConfirmed(confirmed) = self
            .owner_mut()
            .confirm_repository(preview, worktree)
            .await
            .expect("confirm repository attachment")
        else {
            panic!("unexpected repository confirmation result");
        };
        let attachment = confirmed.attachment().clone();
        self.assert_independent_rebuild();
        self.reopen_and_assert().await;
        attachment
    }

    pub(super) async fn close(mut self) {
        let owner = self.owner.take().expect("harness owner is open");
        owner.git.shutdown().await.expect("shut down Git runtime");
    }

    fn assert_independent_rebuild(&self) {
        let owner = self.owner();
        let projects = crate::projection::rebuild(&owner.domain)
            .expect("independently rebuild planning projection");
        assert_eq!(owner.projects, projects, "incremental planning diverged");

        let lifecycles = crate::projection::rebuild_lifecycle(&owner.domain, &projects)
            .expect("independently rebuild lifecycle projection");
        assert_eq!(
            owner.lifecycles, lifecycles,
            "incremental lifecycle diverged"
        );

        let repositories = crate::projection::rebuild_repositories(&owner.domain)
            .expect("independently rebuild repository projection");
        assert_eq!(
            owner.repositories, repositories,
            "incremental repository authority diverged"
        );

        let inputs = MachineInputs::from_authority(
            &owner.domain,
            &projects,
            &lifecycles,
            &repositories,
            owner.domain.limits(),
        )
        .expect("independently rebuild machine inputs");
        assert_eq!(
            owner.machine_inputs, inputs,
            "incremental machine inputs diverged"
        );
        let machine = inputs.machine().expect("independently rebuild machine");
        assert_eq!(owner.machine.basis(), machine.basis());
        assert_eq!(owner.machine.digests(), machine.digests());
    }

    async fn reopen_and_assert(&mut self) {
        let before = self.owner();
        let expected_domain = before.domain.clone();
        let expected_projects = before.projects.clone();
        let expected_lifecycles = before.lifecycles.clone();
        let expected_repositories = before.repositories.clone();
        let expected_inputs = before.machine_inputs.clone();
        let expected_machine_basis = before.machine.basis();
        let expected_machine_digests = before.machine.digests();

        let owner = self.owner.take().expect("harness owner is open");
        owner
            .git
            .shutdown()
            .await
            .expect("shut down prior Git runtime");
        drop(owner);

        let database = Database::open(&self.database_path)
            .await
            .expect("reopen harness database");
        let git = GitRuntime::new(GitLimits::default()).expect("create fresh Git runtime");
        let reopened = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("reopen core owner");

        assert_eq!(
            reopened.domain, expected_domain,
            "cold domain load diverged"
        );
        assert_eq!(
            reopened.projects, expected_projects,
            "cold planning projection diverged"
        );
        assert_eq!(
            reopened.lifecycles, expected_lifecycles,
            "cold lifecycle projection diverged"
        );
        assert_eq!(
            reopened.repositories, expected_repositories,
            "cold repository projection diverged"
        );
        assert_eq!(
            reopened.machine_inputs, expected_inputs,
            "cold machine inputs diverged"
        );
        assert_eq!(reopened.machine.basis(), expected_machine_basis);
        assert_eq!(reopened.machine.digests(), expected_machine_digests);
        self.owner = Some(reopened);
        self.assert_independent_rebuild();
    }
}
