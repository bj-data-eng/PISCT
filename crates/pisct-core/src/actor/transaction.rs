use super::*;

impl CoreOwner {
    pub(super) async fn persist_repository(&mut self, desired: RepositoryBasis) -> Result<()> {
        let prepared = projection::prepare_repository_update(
            &self.persistence,
            &self.reader.domain,
            &desired,
        )?;
        let (mutation, expected) = prepared.into_parts();
        let machine_inputs = MachineInputs::from_authority(
            &self.reader.domain,
            &self.reader.projects,
            &self.reader.lifecycles,
            &expected,
            self.reader.domain.limits(),
        )?;
        let mut machine = self.reader.machine.clone();
        machine
            .apply(machine_inputs.delta_from(&self.reader.machine_inputs))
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
        let committed = self
            .persistence
            .commit(&self.reader.domain, mutation)
            .await?;
        let disposition = committed.disposition();
        let domain = committed.into_state();
        let rebuilt = projection::rebuild_repositories(&domain)?;
        let decoded = projection::DecodedLifecycle::new(&domain)?;
        let rebuilt_projects = decoded.rebuild_planning()?;
        let rebuilt_lifecycles = decoded.rebuild_lifecycle(&rebuilt_projects)?;
        if let CommitDisposition::Diverged(kind) = disposition {
            let machine_inputs = MachineInputs::from_decoded_authority(
                &decoded,
                &rebuilt_projects,
                &rebuilt_lifecycles,
                &rebuilt,
                domain.limits(),
            )?;
            let machine = machine_inputs.machine()?;
            self.reader.domain = domain;
            self.reader.projects = rebuilt_projects;
            self.reader.lifecycles = rebuilt_lifecycles;
            self.reader.repositories = rebuilt;
            self.reader.machine_inputs = machine_inputs;
            self.reader.machine = machine;
            return Err(CoreError::message(
                kind,
                Phase::Persist,
                "repository workspace CAS lost; authoritative state was reloaded",
            ));
        }
        if rebuilt != expected
            || rebuilt_projects != self.reader.projects
            || rebuilt_lifecycles != self.reader.lifecycles
        {
            return Err(corrupt(
                "committed repository authority differs from its prevalidated rebuild",
            ));
        }
        let committed_inputs = MachineInputs::from_decoded_authority(
            &decoded,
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
        self.reader.domain = domain;
        self.reader.projects = rebuilt_projects;
        self.reader.lifecycles = rebuilt_lifecycles;
        self.reader.repositories = rebuilt;
        self.reader.machine_inputs = committed_inputs;
        self.reader.machine = machine;
        Ok(())
    }

    pub(super) async fn insert_project(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = LifecycleState::new(key.project());
        Box::pin(self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[]))
            .await?;
        self.reader.current_epoch(&key)
    }

    pub(super) async fn replace_project(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = self
            .reader
            .lifecycles
            .get(&key)
            .cloned()
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        Box::pin(self.persist_project(key.clone(), Some(planning), Some(lifecycle), false, &[]))
            .await?;
        self.reader.current_epoch(&key)
    }

    pub(super) async fn replace_project_with_workspace(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = self
            .reader
            .lifecycles
            .get(&key)
            .cloned()
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        Box::pin(self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[]))
            .await?;
        self.reader.current_epoch(&key)
    }

    pub(super) async fn replace_lifecycle(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        let planning = self.reader.project(&key)?.clone();
        Box::pin(self.persist_project(key.clone(), Some(planning), Some(lifecycle), false, &[]))
            .await?;
        self.reader.current_epoch(&key)
    }

    pub(super) async fn replace_lifecycle_with_workspace(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        let planning = self.reader.project(&key)?.clone();
        Box::pin(self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[]))
            .await?;
        self.reader.current_epoch(&key)
    }

    pub(super) async fn replace_authority_with_workspace(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        Box::pin(self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[]))
            .await?;
        self.reader.current_epoch(&key)
    }

    pub(super) async fn replace_lifecycle_with_repositories(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
        repository_updates: &[RepositoryBasis],
    ) -> Result<ProjectEpoch> {
        let planning = self.reader.project(&key)?.clone();
        Box::pin(self.persist_project(
            key.clone(),
            Some(planning),
            Some(lifecycle),
            true,
            repository_updates,
        ))
        .await?;
        self.reader.current_epoch(&key)
    }

    pub(super) async fn delete_project(&mut self, key: &ProjectKey) -> Result<()> {
        let lifecycle = self
            .reader
            .lifecycles
            .get(key)
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        if lifecycle != &LifecycleState::new(key.project()) {
            return Err(conflict(
                "a project with lifecycle authority cannot be semantically deleted",
            ));
        }
        Box::pin(self.persist_project(key.clone(), None, None, true, &[])).await
    }

    pub(super) async fn persist_project(
        &mut self,
        key: ProjectKey,
        planning: Option<ProjectPlanning>,
        lifecycle: Option<LifecycleState>,
        touch_workspace: bool,
        repository_updates: &[RepositoryBasis],
    ) -> Result<()> {
        Box::pin(self.persist_project_with_purge_marker(
            key,
            planning,
            lifecycle,
            touch_workspace,
            repository_updates,
            None,
        ))
        .await
    }

    pub(super) async fn persist_planning_purge(
        &mut self,
        key: ProjectKey,
        prepared: Box<crate::projection::PreparedAuthorityProjection>,
        marker: crate::state::PlanningPurgeMarker,
        project_root: bool,
    ) -> Result<()> {
        Box::pin(self.persist_authority_projection(
            key,
            *prepared,
            true,
            &[],
            Some((marker, project_root)),
        ))
        .await
    }

    async fn persist_project_with_purge_marker(
        &mut self,
        key: ProjectKey,
        planning: Option<ProjectPlanning>,
        lifecycle: Option<LifecycleState>,
        touch_workspace: bool,
        repository_updates: &[RepositoryBasis],
        purge_marker: Option<(crate::state::PlanningPurgeMarker, bool)>,
    ) -> Result<()> {
        let planning = match (planning, lifecycle.as_ref()) {
            (Some(planning), Some(lifecycle)) => {
                Some(planning.with_derived_locked_prefixes(lifecycle.locked_prefixes())?)
            }
            (planning, _) => planning,
        };
        let prepared = projection::prepare_authority_project(
            &self.persistence,
            &self.reader.domain,
            &key,
            planning.as_ref(),
            lifecycle.as_ref(),
        )?;
        Box::pin(self.persist_authority_projection(
            key,
            prepared,
            touch_workspace,
            repository_updates,
            purge_marker,
        ))
        .await
    }

    async fn persist_authority_projection(
        &mut self,
        key: ProjectKey,
        prepared: crate::projection::PreparedAuthorityProjection,
        touch_workspace: bool,
        repository_updates: &[RepositoryBasis],
        purge_marker: Option<(crate::state::PlanningPurgeMarker, bool)>,
    ) -> Result<()> {
        let crate::projection::PreparedAuthorityParts {
            mut mutation,
            projects: expected,
            lifecycles: expected_lifecycles,
            repositories: purged_repositories,
        } = prepared.into_parts();
        let expected_repositories = if repository_updates.is_empty() {
            purged_repositories.unwrap_or_else(|| self.reader.repositories.clone())
        } else {
            if purged_repositories.is_some() {
                return Err(corrupt(
                    "one transition cannot purge repository owners and adopt source",
                ));
            }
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
                &self.reader.domain,
                repository_updates,
            )?;
            let (repository_mutation, expected_repositories) = prepared_repositories.into_parts();
            mutation.merge(repository_mutation)?;
            expected_repositories
        };
        let machine_inputs = MachineInputs::from_authority(
            &self.reader.domain,
            &expected,
            &expected_lifecycles,
            &expected_repositories,
            self.reader.domain.limits(),
        )?;
        let mut machine = self.reader.machine.clone();
        machine
            .apply(machine_inputs.delta_from(&self.reader.machine_inputs))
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
        if let Some((marker, true)) = purge_marker {
            mutation.mark_workspace_purge(key.workspace().clone(), marker);
        } else if touch_workspace {
            mutation.touch_workspace(key.workspace().clone());
        }
        if let Some((marker, false)) = purge_marker {
            mutation.mark_project_purge(key.clone(), marker);
        } else if purge_marker.is_some() {
            mutation.remove_project_for_purge(key.clone())?;
        } else {
            mutation.touch_project(key);
        }
        let committed = self
            .persistence
            .commit(&self.reader.domain, mutation)
            .await?;
        let disposition = committed.disposition();
        let domain = committed.into_state();
        let decoded = projection::DecodedLifecycle::new(&domain)?;
        let rebuilt = decoded.rebuild_planning()?;
        let rebuilt_lifecycles = decoded.rebuild_lifecycle(&rebuilt)?;
        let rebuilt_repositories = projection::rebuild_repositories(&domain)?;
        if let CommitDisposition::Diverged(kind) = disposition {
            let authoritative_inputs = MachineInputs::from_decoded_authority(
                &decoded,
                &rebuilt,
                &rebuilt_lifecycles,
                &rebuilt_repositories,
                domain.limits(),
            )?;
            let authoritative_machine = authoritative_inputs.machine()?;
            self.reader.domain = domain;
            self.reader.projects = rebuilt;
            self.reader.lifecycles = rebuilt_lifecycles;
            self.reader.repositories = rebuilt_repositories;
            self.reader.machine_inputs = authoritative_inputs;
            self.reader.machine = authoritative_machine;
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
        let committed_inputs = MachineInputs::from_decoded_authority(
            &decoded,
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
        self.reader.domain = domain;
        self.reader.projects = rebuilt;
        self.reader.lifecycles = rebuilt_lifecycles;
        self.reader.repositories = rebuilt_repositories;
        self.reader.machine_inputs = committed_inputs;
        self.reader.machine = machine;
        Ok(())
    }
}
