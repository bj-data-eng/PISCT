use super::*;

impl CoreReader {
    pub(super) fn project(&self, key: &ProjectKey) -> Result<&ProjectPlanning> {
        self.projects
            .get(key)
            .ok_or_else(|| not_found("project does not exist"))
    }

    pub(super) fn lifecycle(&self, key: &ProjectKey) -> Result<&LifecycleState> {
        self.project(key)?;
        self.lifecycles
            .get(key)
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))
    }

    pub(super) fn role_record(
        &self,
        key: &ProjectKey,
        attempt: crate::RoleAttemptPath,
    ) -> Result<Option<crate::RoleAttemptRecord>> {
        Ok(self
            .lifecycle(key)?
            .to_projection(self.domain.limits())?
            .role_attempts()
            .iter()
            .find(|record| record.assignment().attempt() == attempt)
            .cloned())
    }

    #[cfg(test)]
    pub(super) fn effect_record(
        &self,
        key: &ProjectKey,
        checkout: crate::EffectCheckout,
    ) -> Result<Option<crate::EffectRecord>> {
        Ok(self
            .lifecycle(key)?
            .to_projection(self.domain.limits())?
            .effects()
            .iter()
            .find(|record| record.assignment().checkout() == checkout)
            .cloned())
    }

    pub(super) fn finding_resolution(
        &self,
        key: &ProjectKey,
        finding: crate::FindingReference,
    ) -> Result<Option<crate::FindingResolution>> {
        Ok(self
            .lifecycle(key)?
            .to_projection(self.domain.limits())?
            .resolutions()
            .iter()
            .find(|resolution| resolution.finding() == finding)
            .cloned())
    }

    pub(super) fn lifecycle_context(&self, key: &ProjectKey) -> Result<LifecycleContext> {
        lifecycle_context_for(
            key,
            self.project(key)?,
            self.lifecycle(key)?,
            &self.repositories,
            self.domain.limits(),
        )?
        .ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Derive,
                "project has neither accepted planning nor a review candidate",
            )
        })
    }

    pub(super) fn current_epoch(&self, key: &ProjectKey) -> Result<ProjectEpoch> {
        self.project(key)?;
        self.project_epoch(key)?
            .ok_or_else(|| corrupt("project planning exists without a project epoch"))
    }

    pub(super) fn project_epoch(&self, key: &ProjectKey) -> Result<Option<ProjectEpoch>> {
        self.domain
            .project_epoch(key)
            .map(|anchor| {
                ProjectEpoch::new(anchor.epoch())
                    .map_err(|_| corrupt("persisted project epoch is out of range"))
            })
            .transpose()
    }

    pub(super) fn workspace_live_owners(
        &self,
        workspace: &crate::WorkspaceName,
    ) -> Result<Vec<crate::WorkspaceLiveOwner>> {
        let mut owners = self
            .lifecycles
            .iter()
            .filter(|(key, _)| key.workspace() == workspace)
            .map(|(key, lifecycle)| {
                lifecycle.live_execution_references().map(|references| {
                    references.into_iter().map(move |reference| {
                        crate::WorkspaceLiveOwner::new(key.project(), reference)
                    })
                })
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Result<Vec<_>>>()?;
        owners.sort_unstable();
        Ok(owners)
    }

    pub(super) fn guard_epoch(&self, key: &ProjectKey, expected: ProjectEpoch) -> Result<()> {
        if self.current_epoch(key)? == expected {
            Ok(())
        } else {
            Err(stale("project mutation epoch changed"))
        }
    }

    /// Distinguishes an ordinary mutation from one exact lost-ack retry.
    ///
    /// A command's natural identity includes its expected project epoch. The
    /// immediately following epoch is therefore the only state at which the
    /// corresponding planning retry predicate may recover a prior result.
    /// Older or future epochs are stale and must not be interpreted as a
    /// retry, even if their payload happens to match retained history.
    pub(super) fn retry_epoch(
        &self,
        key: &ProjectKey,
        expected: ProjectEpoch,
    ) -> Result<Option<ProjectEpoch>> {
        let current = self.current_epoch(key)?;
        if current == expected {
            return Ok(None);
        }
        if expected.checked_next() == Some(current) {
            return Ok(Some(current));
        }
        Err(stale("project mutation epoch changed"))
    }

    /// Returns the original result epoch for a mutation whose immutable
    /// planning history can prove an exact retry after arbitrary later work.
    /// The boolean distinguishes the immediately following epoch, where a
    /// mismatched natural identity is a conflict, from older stale input.
    pub(super) fn retained_retry_epoch(
        &self,
        key: &ProjectKey,
        expected: ProjectEpoch,
    ) -> Result<Option<(ProjectEpoch, bool)>> {
        let current = self.current_epoch(key)?;
        if current == expected {
            return Ok(None);
        }
        let result_epoch = expected.checked_next().ok_or_else(|| {
            CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "project mutation epoch is exhausted",
            )
        })?;
        if current >= result_epoch {
            return Ok(Some((result_epoch, current == result_epoch)));
        }
        Err(stale("project mutation epoch changed"))
    }

    pub(super) fn lifecycle_retry_epoch(
        &self,
        key: &ProjectKey,
        expected: ProjectEpoch,
        stored: Option<ProjectEpoch>,
        same_meaning: bool,
    ) -> Result<Option<ProjectEpoch>> {
        let current = self.current_epoch(key)?;
        if current == expected {
            return Ok(None);
        }
        let result_epoch = expected.checked_next().ok_or_else(|| {
            CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "project mutation epoch is exhausted",
            )
        })?;
        if stored == Some(result_epoch) {
            return if same_meaning {
                Ok(Some(result_epoch))
            } else {
                Err(retry_conflict())
            };
        }
        if current == result_epoch {
            Err(retry_conflict())
        } else {
            Err(stale("lifecycle mutation identity is no longer current"))
        }
    }

    pub(super) fn authoritative_live_owners(
        &self,
        key: &ProjectKey,
    ) -> Result<Vec<crate::LivePlanningOwner>> {
        let Some(lifecycle) = self.lifecycles.get(key) else {
            return Ok(Vec::new());
        };
        lifecycle
            .live_owners()
            .into_iter()
            .map(|owner| {
                let (identity, revision) = match owner {
                    crate::LiveLifecycleOwner::Role(attempt) => (
                        crate::lifecycle::CompatibilityExecutionIdentity::Role(attempt),
                        attempt.revision(),
                    ),
                    crate::LiveLifecycleOwner::Effect(checkout) => (
                        crate::lifecycle::CompatibilityExecutionIdentity::ManagedEffect(checkout),
                        checkout.target(),
                    ),
                };
                let execution = lifecycle
                    .execution_reference(identity)
                    .cloned()
                    .ok_or_else(|| corrupt("live planning owner has no execution reference"))?;
                crate::LivePlanningOwner::new(execution, revision)
            })
            .collect()
    }

    pub(super) fn ensure_candidate_has_no_live_review(
        &self,
        key: &ProjectKey,
        candidate: CandidateReference,
    ) -> Result<()> {
        if self.lifecycle(key)?.has_live_candidate_owner(candidate) {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Planning,
                "every live owner of candidate evidence must return before retirement",
            ));
        }
        Ok(())
    }

    pub(super) fn candidate_confirmable(
        &mut self,
        key: &ProjectKey,
        candidate: CandidateReference,
    ) -> Result<bool> {
        let candidate = candidate_key(key, candidate);
        let project = machine_project_key(key);
        let rows = self
            .machine
            .query::<crate::program::coordination::candidate_confirmable::Relation>(
                &crate::program::coordination::candidate_confirmable::Pattern::default(),
            )
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Derive,
                    "compiled candidate-confirmation query failed",
                    error,
                )
            })?;
        Ok(rows
            .iter()
            .any(|row| row.candidate == candidate && row.project == project))
    }
}
