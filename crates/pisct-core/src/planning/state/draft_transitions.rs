use crate::planning::*;

impl ProjectPlanning {
    /// Starts a new mutable draft from the exact accepted project revision.
    /// A current candidate does not prevent concurrent drafting.
    pub fn start_draft(
        &mut self,
        expected_accepted: Option<ProjectRevision>,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        if self.draft.is_some() {
            return Err(conflict("a mutable draft already exists"));
        }
        if self.accepted_revision != expected_accepted {
            return Err(stale("accepted project revision changed"));
        }
        let plan = if expected_accepted.is_some() {
            self.accepted_as_draft()?
        } else if let Some(candidate) = &self.candidate {
            self.candidate_as_draft(candidate)?
        } else if let Some(previous) = self.draft_history.last() {
            previous.draft.plan.clone()
        } else {
            return Err(transition(
                "an initial draft requires authored content or a published candidate basis",
            ));
        };
        let revision = next_optional_draft_revision(self.last_draft_revision)?;
        self.last_draft_revision = Some(revision);
        self.draft = Some(ProjectDraft {
            base: expected_accepted,
            revision,
            plan,
        });
        Ok(revision)
    }

    /// Replaces the complete authored draft and advances its exact stale guard.
    pub fn replace_draft(
        &mut self,
        expected: DraftRevision,
        replacement: DraftPlan,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        replacement.validate(&self.limits)?;
        if replacement.project != self.project {
            return Err(invalid("replacement draft belongs to another project"));
        }
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected {
            return Err(stale("draft revision changed"));
        }
        let prior = draft.clone();
        let next = next_optional_draft_revision(self.last_draft_revision)?;
        self.draft_history.push(DraftHistory {
            draft: prior,
            disposition: DraftDisposition::replaced(next),
        });
        self.last_draft_revision = Some(next);
        self.draft = Some(ProjectDraft {
            base: draft.base,
            revision: next,
            plan: replacement,
        });
        Ok(next)
    }

    /// Applies one bounded edit set and advances the draft exactly once.
    pub fn patch_draft(
        &mut self,
        expected: DraftRevision,
        edits: &[crate::DraftEdit],
    ) -> Result<DraftRevision> {
        self.require_active()?;
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected {
            return Err(stale("draft revision changed"));
        }
        let replacement = draft
            .plan
            .patched(edits, &self.locked_prefixes, &self.limits)?;
        self.replace_draft(expected, replacement)
    }

    /// Reconciles a stale concurrent draft against the exact newly accepted
    /// basis using a coordinator-supplied complete replacement. No authored
    /// content is silently merged or discarded.
    pub fn rebase_draft(
        &mut self,
        expected_draft: DraftRevision,
        expected_accepted: ProjectRevision,
        replacement: DraftPlan,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        if self.accepted_revision != Some(expected_accepted) {
            return Err(stale("accepted project revision changed"));
        }
        replacement.validate(&self.limits)?;
        if replacement.project != self.project {
            return Err(invalid("rebased draft belongs to another project"));
        }
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected_draft {
            return Err(stale("draft revision changed"));
        }
        let prior = draft.clone();
        let revision = next_optional_draft_revision(self.last_draft_revision)?;
        self.draft_history.push(DraftHistory {
            draft: prior,
            disposition: DraftDisposition::replaced(revision),
        });
        self.last_draft_revision = Some(revision);
        self.draft = Some(ProjectDraft {
            base: Some(expected_accepted),
            revision,
            plan: replacement,
        });
        Ok(revision)
    }

    /// Explicitly abandons one exact mutable draft without changing a current
    /// candidate or accepted planning.
    pub fn abandon_draft(&mut self, expected: DraftRevision) -> Result<()> {
        self.require_active()?;
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected {
            return Err(stale("draft revision changed"));
        }
        let draft = self.draft.take().expect("draft checked above");
        self.draft_history.push(DraftHistory {
            draft,
            disposition: DraftDisposition::Abandoned,
        });
        Ok(())
    }

    /// Moves a wholly unissued subtree to a compatible unused path and updates
    /// its internal dependencies, references, and lineage intentions.
    pub fn move_draft_subtree(
        &mut self,
        expected: DraftRevision,
        source: PlanningPath,
        destination: PlanningPath,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        if source.kind() == EntityKind::Project
            || source.kind() != destination.kind()
            || source.project() != self.project
            || destination.project() != self.project
        {
            return Err(invalid(
                "a movable subtree requires compatible non-project paths in one project",
            ));
        }
        if self.locked_prefixes.iter().any(|locked| {
            *locked == source
                || locked.is_descendant_of(source)
                || *locked == destination
                || locked.is_descendant_of(destination)
        }) {
            return Err(transition(
                "a subtree move cannot source from or intersect an issued identity",
            ));
        }
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected {
            return Err(stale("draft revision changed"));
        }
        let moved = move_subtree(&draft.plan, source, destination, &self.limits)?;
        let next = next_optional_draft_revision(self.last_draft_revision)?;
        self.draft_history.push(DraftHistory {
            draft: draft.clone(),
            disposition: DraftDisposition::replaced(next),
        });
        self.last_draft_revision = Some(next);
        self.draft = Some(ProjectDraft {
            base: draft.base,
            revision: next,
            plan: moved,
        });
        Ok(next)
    }
    /// Produces a deletion proof only for a never-published, never-issued draft
    /// project. The owning actor performs the actual semantic deletion.
    pub fn semantic_delete(self, expected_draft: DraftRevision) -> Result<ProjectDeletion> {
        if self.ever_published || !self.locked_prefixes.is_empty() || self.candidate.is_some() {
            return Err(transition(
                "published or issued projects cannot be semantically deleted",
            ));
        }
        let draft = self
            .draft
            .ok_or_else(|| transition("draft-only deletion requires a mutable draft"))?;
        if draft.revision != expected_draft {
            return Err(stale("draft revision changed"));
        }
        Ok(ProjectDeletion {
            project: self.project,
            draft_revision: draft.revision,
        })
    }
}
