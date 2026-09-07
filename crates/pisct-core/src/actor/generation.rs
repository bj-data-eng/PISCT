use super::*;

impl CoreReader {
    pub(super) async fn execute_generation_snapshot(
        &self,
        request: crate::GenerationSnapshotQuery,
    ) -> Result<crate::GenerationSnapshot> {
        self.guard_epoch(request.project(), request.epoch())?;
        let repository = RepositoryKey::new(
            request.project().workspace().clone(),
            request.repository().clone(),
        );
        let ledger = self
            .repositories
            .get(&repository)
            .ok_or_else(|| not_found("generation destination repository is not attached"))?;
        guard_repository_revision(ledger.attachment(), request.attachment_revision())?;

        let (accepted, content) =
            self.accepted_planning_content(request.project(), request.limit().get())?;
        let planning = self.project(request.project())?;
        let scopes = content
            .selection
            .iter()
            .map(|(path, revision)| {
                let scopes = planning
                    .accepted_git_scopes_for(*path)
                    .ok_or_else(|| corrupt("accepted generation path has no scope record"))?;
                Ok((*revision, scopes.to_vec().into_boxed_slice()))
            })
            .collect::<Result<Vec<_>>>()?;
        let accepted = AcceptedPlanning::with_document_byte_limit(
            request.project().clone(),
            request.epoch(),
            accepted,
            content,
            self.domain.limits(),
            request.limit().get(),
        )?;
        let planning = crate::GenerationPlanning::new(accepted, scopes, request.limit())?;
        let relative_destination = pisct_git::RepoPath::parse(format!(
            "plans/{}/{}.md",
            request.project().workspace(),
            request.project().project(),
        ))
        .map_err(corrupt)?;
        let impact = RepositoryImpact::Paths(crate::RepositoryPaths::new(vec![
            relative_destination.clone(),
        ])?);
        let (_, blockers) = self.repository_impact(&repository, &impact)?;

        // Generation is allowed to replace dirty output and follows no source
        // transition. Only physical repository identity must still match its
        // explicit attachment; current HEAD and status are not adopted or gated.
        let basis = ledger.current_basis().native_span_basis()?;
        let observation = self
            .git
            .inspect_worktree(basis.identity().worktree_root())
            .await
            .map_err(map_git_error)?;
        if observation.identity() != basis.identity() {
            return Err(repository_stale(
                "generation destination repository identity changed",
            ));
        }
        Ok(crate::GenerationSnapshot::new(
            planning,
            crate::GenerationRepositoryContext::new(
                repository,
                request.attachment_revision(),
                observation.identity().clone(),
            ),
            relative_destination,
            blockers,
        ))
    }
}
