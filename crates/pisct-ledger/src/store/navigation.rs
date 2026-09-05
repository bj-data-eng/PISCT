use super::*;

use crate::{
    DefectQuery, LedgerDirectory, LedgerDirectoryCursor, LedgerDirectoryQuery, LedgerStatus,
    LedgerSummary, LedgerTable, LedgerTableCursor, LedgerTableQuery, NavigationQuery,
    NavigationResult, WorkspaceNamesCursor, WorkspaceNamesGuard, WorkspaceNamesNavigationPage,
    WorkspaceNamesNavigationQuery,
};

impl Authority {
    pub(crate) fn navigate(
        &self,
        query: NavigationQuery,
        limits: &LedgerLimits,
    ) -> Result<NavigationResult> {
        match query {
            NavigationQuery::Workspaces(query) => Ok(NavigationResult::Workspaces(Box::new(
                self.navigate_workspaces(&query, limits)?,
            ))),
            NavigationQuery::Directory(query) => Ok(NavigationResult::Directory(
                self.ledger_directory(&query, limits)?,
            )),
            NavigationQuery::Status(path) => {
                Ok(NavigationResult::Status(self.ledger_status(&path)?))
            }
            NavigationQuery::Definition(query) => {
                Ok(NavigationResult::Definition(self.ledger_query(&query)?))
            }
            NavigationQuery::Defect(query) => {
                Ok(NavigationResult::Defect(self.navigate_defect(&query)?))
            }
            NavigationQuery::Table(query) => Ok(NavigationResult::Table(
                self.navigate_table(&query, limits)?,
            )),
        }
    }

    fn navigate_workspaces(
        &self,
        query: &WorkspaceNamesNavigationQuery,
        limits: &LedgerLimits,
    ) -> Result<WorkspaceNamesNavigationPage> {
        // Refuse an oversized transient guard before allocating or cloning its names.
        if self.workspaces.len() > WorkspaceNamesGuard::MAX_WORKSPACES {
            return Err(LedgerError::message(
                ErrorKind::ResourceLimit,
                Phase::Query,
                "workspace name directory exceeds 4096 entries",
            ));
        }
        let guard = WorkspaceNamesGuard::new(self.workspaces.keys().cloned().collect())?;
        if query.guard().is_some_and(|expected| expected != &guard) {
            return Err(stale(
                "workspace name directory uses a stale name-set guard",
            ));
        }
        let lower = query.after().map_or(std::ops::Bound::Unbounded, |cursor| {
            std::ops::Bound::Excluded(cursor.after())
        });
        let limit = usize::from(query.limit().get()).min(limits.max_page_size());
        let mut workspaces = self
            .workspaces
            .range((lower, std::ops::Bound::Unbounded))
            .take(limit + 1)
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();
        let has_more = workspaces.len() > limit;
        workspaces.truncate(limit);
        let next = if has_more {
            Some(WorkspaceNamesCursor::new(
                guard.clone(),
                workspaces
                    .last()
                    .expect("positive complete workspace page")
                    .clone(),
            )?)
        } else {
            None
        };
        Ok(WorkspaceNamesNavigationPage::new(
            guard,
            workspaces.into_boxed_slice(),
            next,
        ))
    }

    fn ledger_directory(
        &self,
        query: &LedgerDirectoryQuery,
        limits: &LedgerLimits,
    ) -> Result<LedgerDirectory> {
        let state = self.workspaces.get(query.workspace());
        let revision = state.map_or(WorkspaceRevision::ABSENT, |state| state.revision);
        let guard = WorkspaceGuard::new(query.workspace().clone(), revision);
        if query
            .continuation()
            .is_some_and(|cursor| cursor.guard() != &guard)
        {
            return Err(stale(
                "ledger directory continuation uses a stale workspace guard",
            ));
        }
        let lower = query
            .continuation()
            .map_or(std::ops::Bound::Unbounded, |cursor| {
                std::ops::Bound::Excluded(cursor.after())
            });
        let limit = usize::from(query.limit().get()).min(limits.max_page_size());
        let mut ledgers = state
            .into_iter()
            .flat_map(|state| state.ledgers.range((lower, std::ops::Bound::Unbounded)))
            .take(limit + 1)
            .map(|(code, history)| {
                let definition = &history.revisions[&history.current].value;
                LedgerSummary::new(
                    LedgerRevisionPath::new(
                        LedgerPath::new(query.workspace().clone(), *code),
                        history.current,
                    ),
                    definition.title().clone(),
                    history.defects.len(),
                )
            })
            .collect::<Vec<_>>();
        let has_more = ledgers.len() > limit;
        ledgers.truncate(limit);
        let next = has_more.then(|| {
            LedgerDirectoryCursor::new(
                guard.clone(),
                ledgers
                    .last()
                    .expect("positive complete directory page")
                    .ledger()
                    .path()
                    .code(),
            )
        });
        Ok(LedgerDirectory::new(guard, ledgers, next))
    }

    fn ledger_status(&self, path: &LedgerPath) -> Result<LedgerStatus> {
        let workspace = self.workspace(path.workspace())?;
        let ledger = workspace
            .ledgers
            .get(&path.code())
            .ok_or_else(|| not_found("ledger does not exist"))?;
        let definition = &ledger.revisions[&ledger.current].value;
        Ok(LedgerStatus::new(
            WorkspaceGuard::new(path.workspace().clone(), workspace.revision),
            LedgerRevisionPath::new(path.clone(), ledger.current),
            ledger.defects.len(),
            derive_progress(definition, ledger),
        ))
    }

    fn navigate_defect(&self, query: &DefectQuery) -> Result<DefectView> {
        let revision = if let Some(revision) = query.revision() {
            revision
        } else {
            let workspace = self.workspace(query.path().ledger().workspace())?;
            let ledger = workspace
                .ledgers
                .get(&query.path().ledger().code())
                .ok_or_else(|| not_found("ledger does not exist"))?;
            ledger
                .defects
                .get(&query.path().code())
                .ok_or_else(|| not_found("defect does not exist"))?
                .current
        };
        self.defect_query(&DefectRevisionPath::new(query.path().clone(), revision))
    }

    fn navigate_table(
        &self,
        query: &LedgerTableQuery,
        limits: &LedgerLimits,
    ) -> Result<LedgerTable> {
        let workspace = self.workspace(query.ledger().workspace())?;
        let guard = WorkspaceGuard::new(query.ledger().workspace().clone(), workspace.revision);
        if query
            .continuation()
            .is_some_and(|cursor| cursor.guard() != &guard)
        {
            return Err(stale("table continuation uses a stale workspace guard"));
        }
        let definition = self.ledger_query(&LedgerQuery::new(query.ledger().clone(), None))?;
        if query
            .continuation()
            .is_some_and(|cursor| cursor.ledger() != definition.revision())
        {
            return Err(stale("table continuation uses a stale ledger definition"));
        }
        // Both existing projections run synchronously inside this same immutable
        // Authority borrow; no command can interleave schema and row observation.
        let page = self.table_query(
            &TablePageQuery::new(
                guard.clone(),
                query.ledger().clone(),
                query.continuation().map(LedgerTableCursor::after),
                usize::from(query.limit().get()).min(limits.max_page_size()),
            )?,
            limits,
        )?;
        page.into_navigation(definition.definition().clone())
    }
}
