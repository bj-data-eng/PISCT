use super::*;

impl CoreOwner {
    pub(super) async fn persist_repository(&mut self, desired: RepositoryBasis) -> Result<()> {
        let prepared =
            projection::prepare_repository_update(&self.persistence, &self.domain, &desired)?;
        let (mutation, expected) = prepared.into_parts();
        let machine_inputs = MachineInputs::from_authority(
            &self.domain,
            &self.projects,
            &self.lifecycles,
            &expected,
            self.domain.limits(),
        )?;
        let mut machine = self.machine.clone();
        machine
            .apply(machine_inputs.delta_from(&self.machine_inputs))
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::InvalidTransition,
                    Phase::Derive,
                    "compiled coordination rules rejected the repository delta",
                    error,
                )
            })?;
        validate_machine(&machine)?;
        let rebuilt_machine = machine_inputs.machine()?;
        if machine.basis() != rebuilt_machine.basis()
            || machine.digests() != rebuilt_machine.digests()
        {
            return Err(corrupt(
                "incremental repository state differs from a complete rebuild",
            ));
        }
        let committed = self.persistence.commit(&self.domain, mutation).await?;
        let disposition = committed.disposition();
        let domain = committed.into_state();
        let rebuilt = projection::rebuild_repositories(&domain)?;
        let rebuilt_projects = projection::rebuild(&domain)?;
        let rebuilt_lifecycles = projection::rebuild_lifecycle(&domain, &rebuilt_projects)?;
        if let CommitDisposition::Diverged(kind) = disposition {
            let machine_inputs = MachineInputs::from_authority(
                &domain,
                &rebuilt_projects,
                &rebuilt_lifecycles,
                &rebuilt,
                domain.limits(),
            )?;
            let machine = machine_inputs.machine()?;
            self.domain = domain;
            self.projects = rebuilt_projects;
            self.lifecycles = rebuilt_lifecycles;
            self.repositories = rebuilt;
            self.machine_inputs = machine_inputs;
            self.machine = machine;
            return Err(CoreError::message(
                kind,
                Phase::Persist,
                "repository workspace CAS lost; authoritative state was reloaded",
            ));
        }
        if rebuilt != expected
            || rebuilt_projects != self.projects
            || rebuilt_lifecycles != self.lifecycles
        {
            return Err(corrupt(
                "committed repository authority differs from its prevalidated rebuild",
            ));
        }
        let committed_inputs = MachineInputs::from_authority(
            &domain,
            &rebuilt_projects,
            &rebuilt_lifecycles,
            &rebuilt,
            domain.limits(),
        )?;
        if committed_inputs != machine_inputs {
            return Err(corrupt(
                "committed repository projection changes coordination inputs",
            ));
        }
        self.domain = domain;
        self.projects = rebuilt_projects;
        self.lifecycles = rebuilt_lifecycles;
        self.repositories = rebuilt;
        self.machine_inputs = committed_inputs;
        self.machine = machine;
        Ok(())
    }

    pub(super) async fn insert_project(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = LifecycleState::new(key.project());
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    pub(super) async fn replace_project(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = self
            .lifecycles
            .get(&key)
            .cloned()
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), false, &[])
            .await?;
        self.current_epoch(&key)
    }

    pub(super) async fn replace_project_with_workspace(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = self
            .lifecycles
            .get(&key)
            .cloned()
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    pub(super) async fn replace_lifecycle(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        let planning = self.project(&key)?.clone();
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), false, &[])
            .await?;
        self.current_epoch(&key)
    }

    pub(super) async fn replace_lifecycle_with_workspace(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        let planning = self.project(&key)?.clone();
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    pub(super) async fn replace_authority_with_workspace(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    pub(super) async fn replace_lifecycle_with_repositories(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
        repository_updates: &[RepositoryBasis],
    ) -> Result<ProjectEpoch> {
        let planning = self.project(&key)?.clone();
        self.persist_project(
            key.clone(),
            Some(planning),
            Some(lifecycle),
            true,
            repository_updates,
        )
        .await?;
        self.current_epoch(&key)
    }

    pub(super) async fn delete_project(&mut self, key: &ProjectKey) -> Result<()> {
        let lifecycle = self
            .lifecycles
            .get(key)
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        if lifecycle != &LifecycleState::new(key.project()) {
            return Err(conflict(
                "a project with lifecycle authority cannot be semantically deleted",
            ));
        }
        self.persist_project(key.clone(), None, None, true, &[])
            .await
    }

    pub(super) async fn persist_project(
        &mut self,
        key: ProjectKey,
        planning: Option<ProjectPlanning>,
        lifecycle: Option<LifecycleState>,
        touch_workspace: bool,
        repository_updates: &[RepositoryBasis],
    ) -> Result<()> {
        let planning = match (planning, lifecycle.as_ref()) {
            (Some(planning), Some(lifecycle)) => {
                Some(planning.with_derived_locked_prefixes(lifecycle.locked_prefixes())?)
            }
            (planning, _) => planning,
        };
        let prepared = projection::prepare_authority_project(
            &self.persistence,
            &self.domain,
            &key,
            planning.as_ref(),
            lifecycle.as_ref(),
        )?;
        let (mut mutation, expected, expected_lifecycles) = prepared.into_parts();
        let expected_repositories = if repository_updates.is_empty() {
            self.repositories.clone()
        } else {
            if repository_updates
                .iter()
                .any(|basis| basis.repository().workspace() != key.workspace())
            {
                return Err(CoreError::message(
                    ErrorKind::InvalidInput,
                    Phase::Repository,
                    "one role return cannot update repositories in another workspace",
                ));
            }
            let prepared_repositories = projection::prepare_repository_updates(
                &self.persistence,
                &self.domain,
                repository_updates,
            )?;
            let (repository_mutation, expected_repositories) = prepared_repositories.into_parts();
            mutation.merge(repository_mutation)?;
            expected_repositories
        };
        let machine_inputs = MachineInputs::from_authority(
            &self.domain,
            &expected,
            &expected_lifecycles,
            &expected_repositories,
            self.domain.limits(),
        )?;
        let mut machine = self.machine.clone();
        machine
            .apply(machine_inputs.delta_from(&self.machine_inputs))
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::InvalidTransition,
                    Phase::Derive,
                    "compiled coordination rules rejected the proposed planning delta",
                    error,
                )
            })?;
        validate_machine(&machine)?;
        let rebuilt_machine = machine_inputs.machine()?;
        if machine.basis() != rebuilt_machine.basis()
            || machine.digests() != rebuilt_machine.digests()
        {
            return Err(corrupt(
                "incremental coordination state differs from a complete rebuild",
            ));
        }
        if touch_workspace {
            mutation.touch_workspace(key.workspace().clone());
        }
        mutation.touch_project(key);
        let committed = self.persistence.commit(&self.domain, mutation).await?;
        let disposition = committed.disposition();
        let domain = committed.into_state();
        let rebuilt = projection::rebuild(&domain)?;
        let rebuilt_lifecycles = projection::rebuild_lifecycle(&domain, &rebuilt)?;
        let rebuilt_repositories = projection::rebuild_repositories(&domain)?;
        if let CommitDisposition::Diverged(kind) = disposition {
            let authoritative_inputs = MachineInputs::from_authority(
                &domain,
                &rebuilt,
                &rebuilt_lifecycles,
                &rebuilt_repositories,
                domain.limits(),
            )?;
            let authoritative_machine = authoritative_inputs.machine()?;
            self.domain = domain;
            self.projects = rebuilt;
            self.lifecycles = rebuilt_lifecycles;
            self.repositories = rebuilt_repositories;
            self.machine_inputs = authoritative_inputs;
            self.machine = authoritative_machine;
            return Err(CoreError::message(
                kind,
                Phase::Persist,
                "project CAS lost; authoritative state was reloaded",
            ));
        }
        if rebuilt != expected {
            return Err(corrupt(
                "committed normalized planning differs from its prevalidated rebuild",
            ));
        }
        if rebuilt_lifecycles != expected_lifecycles {
            return Err(corrupt(
                "committed normalized lifecycle differs from its prevalidated rebuild",
            ));
        }
        if rebuilt_repositories != expected_repositories {
            return Err(corrupt(
                "committed repository authority differs from its prevalidated delta",
            ));
        }
        let committed_inputs = MachineInputs::from_authority(
            &domain,
            &rebuilt,
            &rebuilt_lifecycles,
            &rebuilt_repositories,
            domain.limits(),
        )?;
        if committed_inputs != machine_inputs {
            return Err(corrupt(
                "committed authority changes prevalidated coordination inputs",
            ));
        }
        self.domain = domain;
        self.projects = rebuilt;
        self.lifecycles = rebuilt_lifecycles;
        self.repositories = rebuilt_repositories;
        self.machine_inputs = committed_inputs;
        self.machine = machine;
        Ok(())
    }
}
