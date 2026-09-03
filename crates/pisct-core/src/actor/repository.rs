use super::*;

impl CoreOwner {
    pub(super) async fn preview_repository(
        &mut self,
        key: &RepositoryKey,
        worktree: &std::path::Path,
    ) -> Result<RepositoryChangePreview> {
        let worktree = canonicalize_repository_worktree(worktree).await?;
        let observation = self
            .git
            .inspect_worktree(&worktree)
            .await
            .map_err(map_git_error)?;
        let prepared = self
            .repository_preview_from_observation(key, observation)
            .await?;
        let preview = prepared.preview.clone();
        let worktree = prepared
            .observation
            .identity()
            .worktree_root()
            .to_path_buf();
        let preview_key = (key.clone(), preview.next_revision(), worktree);
        if !self.repository_previews.contains_key(&preview_key)
            && self.repository_previews.len() >= self.domain.limits().max_mutations_per_transition()
        {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Repository,
                "active repository preview capacity is exhausted",
            ));
        }
        self.repository_previews.insert(preview_key, prepared);
        Ok(preview)
    }

    pub(super) async fn repository_preview_from_observation(
        &self,
        key: &RepositoryKey,
        observation: pisct_git::RepositoryObservation,
    ) -> Result<PreparedRepositoryChange> {
        if !observation.status().entries().is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "manual repository attachment and adoption require a clean worktree",
            ));
        }
        let guard = self.workspace_guard(key.workspace())?;
        let (previous_revision, next_revision, kind, impact, span_proof) = if let Some(ledger) =
            self.repositories.get(key)
        {
            let current = ledger.current_basis();
            let location = WorktreeLocation::from_native(observation.identity().worktree_root())?;
            let same_location = current.location() == location;
            let same_snapshot = current.snapshot()?.matches(&observation);
            if same_location && same_snapshot {
                return Err(CoreError::message(
                    ErrorKind::Conflict,
                    Phase::Repository,
                    "repository observation is already current",
                ));
            }
            let (impact, span_proof) = if !same_location && same_snapshot {
                (RepositoryImpact::None, None)
            } else if same_location {
                let basis = current.native_span_basis()?;
                let proof = self.git.derive_span(&basis).await;
                match proof {
                    Ok(proof) if observation_matches_span(&observation, &basis, &proof) => {
                        match crate::repository::span_impact(&proof) {
                            Ok(impact) => (impact, Some(proof)),
                            Err(_) => (RepositoryImpact::EntireRepository, None),
                        }
                    }
                    Ok(_) | Err(_) => (RepositoryImpact::EntireRepository, None),
                }
            } else {
                (RepositoryImpact::EntireRepository, None)
            };
            let kind = if same_location {
                RepositoryChangeKind::Adopt
            } else {
                RepositoryChangeKind::Reattach
            };
            let next = current.revision().checked_next().ok_or_else(|| {
                CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Repository,
                    "repository revision is exhausted",
                )
            })?;
            (Some(current.revision()), next, kind, impact, span_proof)
        } else {
            (
                None,
                RepositoryRevision::INITIAL,
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository,
                None,
            )
        };
        let (affected_projects, blockers) = self.repository_impact(key, &impact)?;
        let head = crate::RepositoryHeadIdentity::new(
            observation.head().reference().clone(),
            observation.head().commit().clone(),
        );
        let preview = RepositoryChangePreview::new(RepositoryChangePreviewParts {
            repository: key.clone(),
            guard,
            previous_revision,
            next_revision,
            kind,
            head,
            impact: impact.clone(),
            affected_projects,
            blockers,
        })?;
        Ok(PreparedRepositoryChange {
            preview,
            observation,
            span_proof,
        })
    }

    pub(super) fn repository_impact(
        &self,
        key: &RepositoryKey,
        impact: &RepositoryImpact,
    ) -> Result<(Vec<ProjectKey>, Vec<RepositoryBlockingOwner>)> {
        if matches!(impact, RepositoryImpact::None) {
            // An equivalent reattachment does not invalidate logical source
            // authority, but it does replace the physical worktree captured
            // by a live source-mutating owner. Keep read-only work live while
            // preventing that owner from later returning evidence against a
            // predecessor location that no longer exists.
            let mut blockers = Vec::new();
            for (project, lifecycle) in self
                .lifecycles
                .iter()
                .filter(|(project, _)| project.workspace() == key.workspace())
            {
                for record in lifecycle.role_attempts().filter(|record| {
                    record.is_live()
                        && assignment_physically_owns_repository(record.assignment(), key)
                }) {
                    let reference = lifecycle
                        .execution_reference(
                            crate::lifecycle::CompatibilityExecutionIdentity::Role(
                                record.assignment().attempt(),
                            ),
                        )
                        .cloned()
                        .ok_or_else(|| corrupt("live repository owner has no execution"))?;
                    blockers.push(RepositoryBlockingOwner::new(project.clone(), reference));
                }
                for record in lifecycle.effects().filter(|record| {
                    record.is_live() && effect_physically_owns_repository(record.assignment(), key)
                }) {
                    let reference = lifecycle
                        .execution_reference(
                            crate::lifecycle::CompatibilityExecutionIdentity::ManagedEffect(
                                record.assignment().checkout(),
                            ),
                        )
                        .cloned()
                        .ok_or_else(|| corrupt("live repository owner has no execution"))?;
                    blockers.push(RepositoryBlockingOwner::new(project.clone(), reference));
                }
            }
            blockers.sort();
            return Ok((Vec::new(), blockers));
        }

        // Planning supplies the exact scope-intersection predicate. Until a
        // project declares authority in this repository, its work is not
        // affected merely because it shares the workspace namespace.
        let mut affected = self
            .projects
            .iter()
            .filter_map(|(project, planning)| {
                (project.workspace() == key.workspace()
                    && planning.git_scopes().any(|scope| {
                        scope.repository() == key.repository() && impact.intersects(scope)
                    }))
                .then_some(project.clone())
            })
            .collect::<Vec<_>>();
        affected.sort();
        let mut blockers = Vec::new();
        for project in &affected {
            let Some(lifecycle) = self.lifecycles.get(project) else {
                continue;
            };
            for record in lifecycle.role_attempts().filter(|record| {
                record.is_live()
                    && assignment_evidence_intersects(record.assignment().evidence(), key, impact)
            }) {
                let reference = lifecycle
                    .execution_reference(crate::lifecycle::CompatibilityExecutionIdentity::Role(
                        record.assignment().attempt(),
                    ))
                    .cloned()
                    .ok_or_else(|| corrupt("live repository owner has no execution"))?;
                blockers.push(RepositoryBlockingOwner::new(project.clone(), reference));
            }
            for record in lifecycle.effects().filter(|record| {
                record.is_live()
                    && evidence_basis_intersects(
                        record.assignment().evidence().basis(),
                        key,
                        impact,
                    )
            }) {
                let reference = lifecycle
                    .execution_reference(
                        crate::lifecycle::CompatibilityExecutionIdentity::ManagedEffect(
                            record.assignment().checkout(),
                        ),
                    )
                    .cloned()
                    .ok_or_else(|| corrupt("live repository owner has no execution"))?;
                blockers.push(RepositoryBlockingOwner::new(project.clone(), reference));
            }
        }
        blockers.sort();
        Ok((affected, blockers))
    }

    pub(super) async fn confirm_repository(
        &mut self,
        preview: RepositoryChangePreview,
        worktree: &std::path::Path,
    ) -> Result<CommandResult> {
        let worktree = match canonicalize_repository_worktree(worktree).await {
            Ok(worktree) => worktree,
            Err(error) => {
                if let Some(attachment) = self.repository_confirmation_retry(&preview, worktree)? {
                    let established_epoch = attachment.result_workspace_epoch();
                    return Ok(CommandResult::RepositoryConfirmed(
                        RepositoryConfirmed::new(established_epoch, attachment)?,
                    ));
                }
                return Err(error);
            }
        };

        if let Some(attachment) = self.repository_confirmation_retry(&preview, &worktree)? {
            let established_epoch = attachment.result_workspace_epoch();
            return Ok(CommandResult::RepositoryConfirmed(
                RepositoryConfirmed::new(established_epoch, attachment)?,
            ));
        }

        let prepared = self
            .repository_previews
            .get(&(
                preview.repository().clone(),
                preview.next_revision(),
                worktree.clone(),
            ))
            .filter(|prepared| prepared.preview == preview)
            .cloned()
            .ok_or_else(|| {
                repository_stale(
                    "repository preview is not active on this owner and must be refreshed",
                )
            })?;

        self.guard_workspace(preview.repository().workspace(), preview.guard())?;
        match (
            preview.previous_revision(),
            self.repositories.get(preview.repository()),
        ) {
            (None, None) => {}
            (Some(expected), Some(current))
                if current.attachment().current_revision() == expected => {}
            (None, Some(_)) => {
                return Err(repository_conflict(
                    "repository attachment identity already has different meaning",
                ));
            }
            (Some(_), None) | (Some(_), Some(_)) => {
                return Err(repository_stale("repository attachment revision changed"));
            }
        }

        let observation = self
            .git
            .inspect_worktree(&worktree)
            .await
            .map_err(map_git_error)?;
        let fresh = self
            .repository_preview_from_observation(preview.repository(), observation)
            .await?;
        if fresh.preview != preview
            || fresh.observation != prepared.observation
            || fresh.span_proof != prepared.span_proof
        {
            return Err(repository_stale(
                "repository observation, impact, or blocking ownership changed",
            ));
        }
        if !fresh.preview.blockers().is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "affected role or effect owners must return before repository confirmation",
            ));
        }

        let result_epoch = preview.guard().result_epoch()?;
        let expected = RepositoryBasis::new_with_span_proof(
            RepositoryBasisParts {
                repository: preview.repository().clone(),
                revision: preview.next_revision(),
                predecessor: preview.previous_revision(),
                established_workspace_epoch: result_epoch,
                kind: preview.kind(),
                observation: fresh.observation,
                impact: preview.impact().clone(),
                provenance: None,
            },
            fresh.span_proof,
        )?;

        self.persist_repository(expected).await?;
        self.repository_previews
            .retain(|(repository, _, _), _| repository != preview.repository());
        let attachment = self.repository(preview.repository())?.attachment().clone();
        let established_epoch = attachment.result_workspace_epoch();
        Ok(CommandResult::RepositoryConfirmed(
            RepositoryConfirmed::new(established_epoch, attachment)?,
        ))
    }

    pub(super) fn repository_confirmation_retry(
        &self,
        preview: &RepositoryChangePreview,
        worktree: &std::path::Path,
    ) -> Result<Option<crate::RepositoryAttachment>> {
        let Some(ledger) = self.repositories.get(preview.repository()) else {
            return Ok(None);
        };
        let Some(established) = ledger.basis(preview.next_revision()) else {
            return Ok(None);
        };
        if established.predecessor() == preview.previous_revision()
            && established.established_workspace_epoch() == preview.guard().result_epoch()?
            && established.kind() == preview.kind()
            && &established.head_identity() == preview.head()
            && established.impact() == preview.impact()
            && established.provenance().is_none()
            && !established.owner_retired()
            && established.location().native_path().ok().as_deref() == Some(worktree)
        {
            Ok(Some(crate::RepositoryAttachment::from_basis(established)))
        } else {
            Err(CoreError::message(
                ErrorKind::Conflict,
                Phase::Repository,
                "repository confirmation identity already has different meaning",
            ))
        }
    }

    pub(super) async fn observe_repository_basis(
        &self,
        basis: &RepositoryBasis,
    ) -> Result<pisct_git::RepositoryObservation> {
        let observation = self
            .git
            .inspect_worktree(basis.location().native_path()?)
            .await
            .map_err(map_git_error)?;
        if !basis.snapshot()?.matches(&observation)
            || WorktreeLocation::from_native(observation.identity().worktree_root())?
                != basis.location()
        {
            return Err(CoreError::message(
                ErrorKind::Stale,
                Phase::Repository,
                "attached repository changed and requires preview-and-adopt",
            ));
        }
        Ok(observation)
    }

    pub(super) fn repository(&self, key: &RepositoryKey) -> Result<&RepositoryLedger> {
        self.repositories
            .get(key)
            .ok_or_else(|| not_found("repository is not attached"))
    }

    pub(super) fn workspace_epoch(
        &self,
        workspace: &crate::WorkspaceName,
    ) -> Result<Option<WorkspaceEpoch>> {
        self.domain
            .workspace_epoch(workspace)
            .map(|anchor| {
                WorkspaceEpoch::new(anchor.epoch())
                    .map_err(|_| corrupt("persisted workspace epoch is out of range"))
            })
            .transpose()
    }

    pub(super) fn workspace_guard(
        &self,
        workspace: &crate::WorkspaceName,
    ) -> Result<WorkspaceGuard> {
        Ok(match self.workspace_epoch(workspace)? {
            Some(epoch) => WorkspaceGuard::Exact(epoch),
            None => WorkspaceGuard::Absent,
        })
    }

    pub(super) fn guard_workspace(
        &self,
        workspace: &crate::WorkspaceName,
        expected: WorkspaceGuard,
    ) -> Result<()> {
        if self.workspace_guard(workspace)? == expected {
            Ok(())
        } else {
            Err(repository_stale("workspace mutation epoch changed"))
        }
    }
}
