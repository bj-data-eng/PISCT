use std::path::{Path, PathBuf};

use pisct_db::Database;
use pisct_git::{GitLimits, GitRuntime};

use super::super::{
    Command, CommandResult, CoreConfig, CoreOwner, MachineInputs, ProjectKey, Query, QueryResult,
    RepositoryKey,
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
        &self.owner().reader.domain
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
        let before_domain = self.owner().reader.domain.clone();
        let before_projects = self.owner().reader.projects.clone();
        let before_lifecycles = self.owner().reader.lifecycles.clone();
        let before_repositories = self.owner().reader.repositories.clone();
        let before_inputs = self.owner().reader.machine_inputs.clone();
        let before_machine_basis = self.owner().reader.machine.basis();
        let before_machine_digests = self.owner().reader.machine.digests();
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
            assert_eq!(
                owner.reader.domain, before_domain,
                "failed command mutated domain"
            );
            assert_eq!(
                owner.reader.projects, before_projects,
                "failed command mutated planning"
            );
            assert_eq!(
                owner.reader.lifecycles, before_lifecycles,
                "failed command mutated lifecycle"
            );
            assert_eq!(
                owner.reader.repositories, before_repositories,
                "failed command mutated repositories"
            );
            assert_eq!(
                owner.reader.machine_inputs, before_inputs,
                "failed command mutated machine inputs"
            );
            assert_eq!(owner.reader.machine.basis(), before_machine_basis);
            assert_eq!(owner.reader.machine.digests(), before_machine_digests);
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
        let before_domain = self.owner().reader.domain.clone();
        let before_projects = self.owner().reader.projects.clone();
        let before_lifecycles = self.owner().reader.lifecycles.clone();
        let before_repositories = self.owner().reader.repositories.clone();
        let before_inputs = self.owner().reader.machine_inputs.clone();
        let before_machine_basis = self.owner().reader.machine.basis();
        let before_machine_digests = self.owner().reader.machine.digests();
        let result = self.owner_mut().reader.execute_query(query).await;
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
        assert_eq!(owner.reader.domain, before_domain, "query mutated domain");
        assert_eq!(
            owner.reader.projects, before_projects,
            "query mutated planning"
        );
        assert_eq!(
            owner.reader.lifecycles, before_lifecycles,
            "query mutated lifecycle"
        );
        assert_eq!(
            owner.reader.repositories, before_repositories,
            "query mutated repositories"
        );
        assert_eq!(
            owner.reader.machine_inputs, before_inputs,
            "query mutated machine inputs"
        );
        assert_eq!(owner.reader.machine.basis(), before_machine_basis);
        assert_eq!(owner.reader.machine.digests(), before_machine_digests);
        self.assert_independent_rebuild();
        self.reopen_and_assert().await;
        result
    }

    pub(super) async fn reopen(&mut self) {
        self.assert_independent_rebuild();
        self.reopen_and_assert().await;
    }

    /// Installs a source-backed historical authority fixture through the same
    /// persistence projection used by actor commands, then proves rebuild and
    /// cold recovery. This is test-only support for legacy-record regression
    /// cases; production transitions never use it.
    pub(super) async fn replace_project_authority_for_fixture(
        &mut self,
        key: ProjectKey,
        planning: crate::ProjectPlanning,
        lifecycle: crate::lifecycle::LifecycleState,
    ) {
        self.owner_mut()
            .persist_project(key, Some(planning), Some(lifecycle), true, &[])
            .await
            .expect("persist fixture authority");
        self.assert_independent_rebuild();
        self.reopen_and_assert().await;
    }

    /// Builds one source-backed historical checkout before it is persisted,
    /// allowing a fixture to preserve an old frozen impact generation and its
    /// matching immutable execution identity atomically. Production checkout
    /// always derives its planning context from current authority.
    pub(super) async fn checkout_role_into_legacy_fixture(
        &mut self,
        project: &ProjectKey,
        epoch: crate::ProjectEpoch,
        action: crate::ActionKind,
        target: crate::RevisionPath,
        expected_attempt: crate::AttemptNumber,
        legacy_impact_generation: crate::ProjectRevision,
    ) -> crate::RoleAssignment {
        let (planning, lifecycle, assignment) = {
            let owner = self.owner_mut();
            owner
                .reader
                .guard_epoch(project, epoch)
                .expect("fixture checkout epoch");
            let current = owner
                .reader
                .lifecycle_context(project)
                .expect("fixture lifecycle context");
            let impact_generations = current
                .impact_generations()
                .iter()
                .map(|(path, generation)| {
                    (
                        *path,
                        if *path == target.path() {
                            legacy_impact_generation
                        } else {
                            *generation
                        },
                    )
                })
                .collect::<Vec<_>>();
            let planning_context = crate::LifecyclePlanningContext::new(
                current.project(),
                current.selected().to_vec(),
                impact_generations,
                current.dependencies().to_vec(),
                current.lineage().to_vec(),
                current.planning_reviews().to_vec(),
                current.candidate().cloned(),
            )
            .with_source(
                current.git_scopes().to_vec(),
                current.current_source_basis().clone(),
            );
            let context = crate::LifecycleContext::new(
                planning_context,
                current.occupied_attempts().to_vec(),
                owner.reader.domain.limits(),
            )
            .expect("legacy fixture lifecycle context");
            let planning = owner
                .reader
                .projects
                .get(project)
                .expect("fixture planning authority")
                .clone();
            let mut lifecycle = owner
                .reader
                .lifecycles
                .get(project)
                .expect("fixture lifecycle authority")
                .clone();
            let prepared = lifecycle
                .prepare_role_assignment(
                    project,
                    &context,
                    action,
                    crate::ActionTarget::Revision(target),
                    expected_attempt,
                    owner.reader.domain.limits(),
                )
                .expect("fixture prepared assignment");
            owner
                .reader
                .observe_assignment_evidence(project.workspace(), prepared.evidence())
                .await
                .expect("fixture assignment observation");
            let spans = owner
                .reader
                .capture_role_assignment_spans(project, &context, &prepared)
                .await
                .expect("fixture assignment spans");
            let assignment = lifecycle
                .checkout_role_with_spans(
                    project,
                    &context,
                    prepared,
                    spans,
                    owner.reader.domain.limits(),
                )
                .expect("fixture checkout");
            (planning, lifecycle, assignment)
        };
        self.replace_project_authority_for_fixture(project.clone(), planning, lifecycle)
            .await;
        assignment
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
            .reader
            .preview_repository(key, worktree)
            .await
            .expect("preview repository attachment");
        self.assert_independent_rebuild();
        let CommandResult::RepositoryConfirmed(confirmed) = self
            .owner_mut()
            .confirm_repository(preview)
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
        owner
            .reader
            .git
            .shutdown()
            .await
            .expect("shut down Git runtime");
    }

    fn assert_independent_rebuild(&self) {
        let owner = self.owner();
        let projects = crate::projection::rebuild(&owner.reader.domain)
            .expect("independently rebuild planning projection");
        assert_eq!(
            owner.reader.projects, projects,
            "incremental planning diverged"
        );

        let lifecycles = crate::projection::rebuild_lifecycle(&owner.reader.domain, &projects)
            .expect("independently rebuild lifecycle projection");
        assert_eq!(
            owner.reader.lifecycles, lifecycles,
            "incremental lifecycle diverged"
        );

        let repositories = crate::projection::rebuild_repositories(&owner.reader.domain)
            .expect("independently rebuild repository projection");
        assert_eq!(
            owner.reader.repositories, repositories,
            "incremental repository authority diverged"
        );

        let inputs = MachineInputs::from_authority(
            &owner.reader.domain,
            &projects,
            &lifecycles,
            &repositories,
            owner.reader.domain.limits(),
        )
        .expect("independently rebuild machine inputs");
        assert_eq!(
            owner.reader.machine_inputs, inputs,
            "incremental machine inputs diverged"
        );
        let machine = inputs.machine().expect("independently rebuild machine");
        assert_eq!(owner.reader.machine.basis(), machine.basis());
        assert_eq!(owner.reader.machine.digests(), machine.digests());
    }

    async fn reopen_and_assert(&mut self) {
        let before = self.owner();
        let expected_domain = before.reader.domain.clone();
        let expected_projects = before.reader.projects.clone();
        let expected_lifecycles = before.reader.lifecycles.clone();
        let expected_repositories = before.reader.repositories.clone();
        let expected_inputs = before.reader.machine_inputs.clone();
        let expected_machine_basis = before.reader.machine.basis();
        let expected_machine_digests = before.reader.machine.digests();

        let owner = self.owner.take().expect("harness owner is open");
        owner
            .reader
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
            reopened.reader.domain, expected_domain,
            "cold domain load diverged"
        );
        assert_eq!(
            reopened.reader.projects, expected_projects,
            "cold planning projection diverged"
        );
        assert_eq!(
            reopened.reader.lifecycles, expected_lifecycles,
            "cold lifecycle projection diverged"
        );
        assert_eq!(
            reopened.reader.repositories, expected_repositories,
            "cold repository projection diverged"
        );
        assert_eq!(
            reopened.reader.machine_inputs, expected_inputs,
            "cold machine inputs diverged"
        );
        assert_eq!(reopened.reader.machine.basis(), expected_machine_basis);
        assert_eq!(reopened.reader.machine.digests(), expected_machine_digests);
        self.owner = Some(reopened);
        self.assert_independent_rebuild();
    }
}
