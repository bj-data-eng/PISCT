mod navigation;

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

use pisct_db::{
    BatchError, Database, DocumentBody, DocumentCreate, DocumentId, DocumentRevision,
    Error as DatabaseError, ErrorKind as DatabaseErrorKind, FactKey, FactTuple, InputFact,
    Preparation, RelationName, Revision, Snapshot, WriteBatch,
};
use pisct_state_machine::{SourceBasis, Value};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    ApplyLedgerBatch, CellValue, Command, CommandResult, CreateLedger, DefectCode, DefectMutation,
    DefectPath, DefectRevisionPath, DefectRow, DefectView, ErrorKind, LedgerCode, LedgerDefinition,
    LedgerError, LedgerLimits, LedgerPath, LedgerQuery, LedgerRevisionPath, LogicalRevision, Phase,
    ProgressValue, PurgeLedger, PurgePreview, PurgeTarget, Query, QueryResult, Result,
    TablePageQuery, WorkspaceGuard, WorkspaceName, WorkspaceRevision,
    model::{
        defect_view, ledger_view, progress_count, purge_preview, table_page, workspace_page,
        workspace_view,
    },
    program::ledger_projection,
};

const RELATION_PREFIX: &str = "pisct.ledger.v1.";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Relation {
    StorageContract,
    Workspace,
    LedgerCurrent,
    LedgerRevision,
    DefectCurrent,
    DefectRevision,
}

impl Relation {
    const ALL: [Self; 6] = [
        Self::StorageContract,
        Self::Workspace,
        Self::LedgerCurrent,
        Self::LedgerRevision,
        Self::DefectCurrent,
        Self::DefectRevision,
    ];

    const fn suffix(self) -> &'static str {
        match self {
            Self::StorageContract => "storage_contract",
            Self::Workspace => "workspace",
            Self::LedgerCurrent => "ledger_current",
            Self::LedgerRevision => "ledger_revision",
            Self::DefectCurrent => "defect_current",
            Self::DefectRevision => "defect_revision",
        }
    }

    fn name(self) -> RelationName {
        RelationName::new(format!("{RELATION_PREFIX}{}", self.suffix()))
            .expect("ledger relation names are nonempty")
    }

    fn parse(value: &str) -> Result<Option<Self>> {
        let Some(suffix) = value.strip_prefix(RELATION_PREFIX) else {
            return if value.starts_with("pisct.ledger.") {
                Err(corrupt(format!("unsupported ledger relation `{value}`")))
            } else {
                Ok(None)
            };
        };
        Self::ALL
            .into_iter()
            .find(|relation| relation.suffix() == suffix)
            .map(Some)
            .ok_or_else(|| corrupt(format!("unknown ledger relation `{value}`")))
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct DocumentReference {
    document_id: DocumentId,
    revision: Revision,
}

impl DocumentReference {
    const fn new(document_id: DocumentId, revision: Revision) -> Self {
        Self {
            document_id,
            revision,
        }
    }

    fn encode(self) -> Value {
        Value::Tuple(vec![
            Value::U64(u64::try_from(self.document_id.get()).expect("document IDs are positive")),
            Value::U64(
                u64::try_from(self.revision.get()).expect("document revisions are positive"),
            ),
        ])
    }

    fn decode(value: &Value, label: &str) -> Result<Self> {
        let Value::Tuple(fields) = value else {
            return Err(corrupt(format!(
                "{label} document reference is not a tuple"
            )));
        };
        let [Value::U64(document), Value::U64(revision)] = fields.as_slice() else {
            return Err(corrupt(format!(
                "{label} document reference has the wrong shape"
            )));
        };
        let document = i64::try_from(*document)
            .ok()
            .and_then(DocumentId::new)
            .ok_or_else(|| corrupt(format!("{label} document identity is invalid")))?;
        let revision = i64::try_from(*revision)
            .ok()
            .and_then(Revision::new)
            .ok_or_else(|| corrupt(format!("{label} document revision is invalid")))?;
        Ok(Self::new(document, revision))
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct StoredFact {
    relation: Relation,
    value: Value,
}

impl StoredFact {
    const fn new(relation: Relation, value: Value) -> Self {
        Self { relation, value }
    }
    fn input(&self) -> InputFact {
        InputFact::new(
            FactKey::new(self.relation.name(), FactTuple::new(self.value.encode())),
            None,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StoredRevision<T> {
    document: DocumentReference,
    value: T,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DefectHistory {
    current: LogicalRevision,
    revisions: BTreeMap<LogicalRevision, StoredRevision<DefectRow>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LedgerHistory {
    current: LogicalRevision,
    revisions: BTreeMap<LogicalRevision, StoredRevision<LedgerDefinition>>,
    defects: BTreeMap<DefectCode, DefectHistory>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LastPurge {
    expected_revision: WorkspaceRevision,
    target: PurgeTarget,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnchorPayload {
    workspace: WorkspaceName,
    revision: WorkspaceRevision,
    last_purge: Option<LastPurge>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct WorkspaceState {
    revision: WorkspaceRevision,
    anchor: Option<DocumentReference>,
    last_purge: Option<LastPurge>,
    ledgers: BTreeMap<LedgerCode, LedgerHistory>,
}

impl WorkspaceState {
    fn empty() -> Self {
        Self {
            revision: WorkspaceRevision::ABSENT,
            anchor: None,
            last_purge: None,
            ledgers: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Authority {
    contract: DocumentReference,
    workspaces: BTreeMap<WorkspaceName, WorkspaceState>,
}

#[derive(Clone)]
pub(crate) struct PreparedDocument {
    create: DocumentCreate,
    reference: DocumentReference,
}

pub(crate) enum PreparedCommand {
    Replay(CommandResult),
    Transition {
        proposed: Authority,
        documents: Vec<PreparedDocument>,
        workspace: WorkspaceName,
        result: CommandResult,
    },
}

pub(crate) struct Persistence {
    database: Database,
    preparation: Preparation,
    limits: LedgerLimits,
}

struct SnapshotDecoder<'a> {
    snapshot: &'a Snapshot,
    limits: &'a LedgerLimits,
}

pub(crate) enum CommitResult {
    Applied(Authority),
    Diverged(Authority, LedgerError),
}

impl Authority {
    pub(crate) fn from_snapshot(snapshot: &Snapshot, limits: &LedgerLimits) -> Result<Self> {
        validate_limits(limits)?;
        SnapshotDecoder { snapshot, limits }
            .load_optional()?
            .ok_or_else(|| not_found("ledger storage contract is not initialized"))
    }

    pub(crate) fn prepare(
        &self,
        persistence: &Persistence,
        command: Command,
    ) -> Result<PreparedCommand> {
        let guard = command.guard();
        let current = self.workspaces.get(guard.workspace());
        let current_revision =
            current.map_or(WorkspaceRevision::ABSENT, |workspace| workspace.revision);
        if guard.revision() != current_revision {
            if let Command::Purge(purge) = &command
                && let Some(last) = current.and_then(|workspace| workspace.last_purge.as_ref())
                && last.expected_revision == purge.guard().revision()
                && last.target == *purge.target()
            {
                return Ok(PreparedCommand::Replay(CommandResult::Purged {
                    target: last.target.clone(),
                    guard: WorkspaceGuard::new(guard.workspace().clone(), current_revision),
                }));
            }
            return Err(stale(format!(
                "workspace `{}` is at revision {}, not expected revision {}",
                guard.workspace(),
                current_revision.get(),
                guard.revision().get()
            )));
        }

        let workspace_name = guard.workspace().clone();
        let mut proposed = self.clone();
        let workspace = proposed
            .workspaces
            .entry(workspace_name.clone())
            .or_insert_with(WorkspaceState::empty);
        let mut documents = Vec::new();
        let next_workspace_revision = workspace.revision.checked_next().ok_or_else(exhausted)?;

        let result = match &command {
            Command::CreateLedger(input) => create_ledger(
                workspace,
                &workspace_name,
                input,
                persistence,
                &mut documents,
                &persistence.limits,
                next_workspace_revision,
            )?,
            Command::ApplyLedgerBatch(input) => apply_batch(
                workspace,
                input,
                persistence,
                &mut documents,
                &persistence.limits,
                next_workspace_revision,
            )?,
            Command::Purge(input) => purge(workspace, input, next_workspace_revision)?,
        };
        workspace.revision = next_workspace_revision;
        workspace.last_purge = match command {
            Command::Purge(purge) => Some(LastPurge {
                expected_revision: purge.guard().revision(),
                target: purge.target().clone(),
            }),
            Command::CreateLedger(_) | Command::ApplyLedgerBatch(_) => None,
        };
        Ok(PreparedCommand::Transition {
            proposed,
            documents,
            workspace: workspace_name,
            result,
        })
    }

    pub(crate) fn query(&self, query: Query, limits: &LedgerLimits) -> Result<QueryResult> {
        match query {
            Query::WorkspacePage(query) => {
                let lower = query
                    .after()
                    .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Excluded);
                let limit = usize::from(query.limit().get());
                let mut workspaces = self
                    .workspaces
                    .range((lower, std::ops::Bound::Unbounded))
                    .map(|(workspace, _)| workspace.clone())
                    .take(limit + 1)
                    .collect::<Vec<_>>();
                let has_more = workspaces.len() > limit;
                workspaces.truncate(limit);
                let next_after = has_more.then(|| {
                    workspaces
                        .last()
                        .expect("a positive full page has a last workspace")
                        .clone()
                });
                Ok(QueryResult::WorkspacePage(workspace_page(
                    workspaces, next_after,
                )?))
            }
            Query::Workspace(workspace) => {
                let state = self.workspaces.get(&workspace);
                let guard = WorkspaceGuard::new(
                    workspace.clone(),
                    state.map_or(WorkspaceRevision::ABSENT, |value| value.revision),
                );
                let ledgers = state
                    .into_iter()
                    .flat_map(|state| state.ledgers.iter())
                    .map(|(code, history)| {
                        LedgerRevisionPath::new(
                            LedgerPath::new(workspace.clone(), *code),
                            history.current,
                        )
                    })
                    .collect();
                Ok(QueryResult::Workspace(workspace_view(guard, ledgers)))
            }
            Query::Ledger(query) => Ok(QueryResult::Ledger(self.ledger_query(&query)?)),
            Query::Defect(path) => Ok(QueryResult::Defect(self.defect_query(&path)?)),
            Query::TablePage(query) => {
                Ok(QueryResult::TablePage(self.table_query(&query, limits)?))
            }
            Query::PurgePreview(target) => {
                Ok(QueryResult::PurgePreview(self.purge_preview(target)?))
            }
        }
    }

    fn ledger_query(&self, query: &LedgerQuery) -> Result<crate::LedgerView> {
        let workspace = self.workspace(query.path().workspace())?;
        let history = workspace
            .ledgers
            .get(&query.path().code())
            .ok_or_else(|| not_found(format!("ledger `{}` does not exist", query.path())))?;
        let revision = query.revision().unwrap_or(history.current);
        let stored = history.revisions.get(&revision).ok_or_else(|| {
            not_found(format!(
                "ledger revision `{}/V{:02}` does not exist",
                query.path(),
                revision.get()
            ))
        })?;
        Ok(ledger_view(
            LedgerRevisionPath::new(query.path().clone(), revision),
            stored.value.clone(),
        ))
    }

    fn defect_query(&self, path: &DefectRevisionPath) -> Result<DefectView> {
        let workspace = self.workspace(path.path().ledger().workspace())?;
        let ledger = workspace
            .ledgers
            .get(&path.path().ledger().code())
            .ok_or_else(|| not_found("ledger does not exist"))?;
        let defect = ledger
            .defects
            .get(&path.path().code())
            .ok_or_else(|| not_found("defect does not exist"))?;
        let stored = defect
            .revisions
            .get(&path.revision())
            .ok_or_else(|| not_found("defect revision does not exist"))?;
        Ok(defect_view(path.clone(), stored.value.clone()))
    }

    fn table_query(
        &self,
        query: &TablePageQuery,
        limits: &LedgerLimits,
    ) -> Result<crate::TablePage> {
        if query.guard().workspace() != query.ledger().workspace() {
            return Err(invalid(
                "table query guard and ledger belong to different workspaces",
            ));
        }
        let workspace = self.workspace(query.ledger().workspace())?;
        if query.guard().revision() != workspace.revision {
            return Err(stale("table query uses a stale workspace guard"));
        }
        if query.limit() > limits.max_page_size() {
            return Err(resource("table page exceeds the configured page limit"));
        }
        let ledger = workspace
            .ledgers
            .get(&query.ledger().code())
            .ok_or_else(|| not_found("ledger does not exist"))?;
        let definition = &ledger
            .revisions
            .get(&ledger.current)
            .expect("validated current revision")
            .value;
        let lower = query
            .after()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Excluded);
        let all = ledger.defects.range((lower, std::ops::Bound::Unbounded));
        let mut rows = Vec::new();
        let mut has_more = false;
        for (code, history) in all {
            if rows.len() == query.limit() {
                has_more = true;
                break;
            }
            let row = history
                .revisions
                .get(&history.current)
                .expect("validated current revision")
                .value
                .clone();
            rows.push(defect_view(
                DefectRevisionPath::new(
                    DefectPath::new(query.ledger().clone(), *code),
                    history.current,
                ),
                row,
            ));
        }
        let next_after = has_more.then(|| {
            rows.last()
                .expect("a full positive page has a last row")
                .revision()
                .path()
                .code()
        });
        let progress = derive_progress(definition, ledger);
        Ok(table_page(
            WorkspaceGuard::new(query.ledger().workspace().clone(), workspace.revision),
            LedgerRevisionPath::new(query.ledger().clone(), ledger.current),
            rows,
            next_after,
            progress,
        ))
    }

    fn purge_preview(&self, target: PurgeTarget) -> Result<PurgePreview> {
        let workspace = self.workspace(target.workspace())?;
        let guard = WorkspaceGuard::new(target.workspace().clone(), workspace.revision);
        match &target {
            PurgeTarget::Ledger(path) => {
                let ledger = workspace
                    .ledgers
                    .get(&path.code())
                    .ok_or_else(|| not_found("ledger does not exist"))?;
                let defect_revisions = ledger
                    .defects
                    .values()
                    .map(|history| history.revisions.len())
                    .sum::<usize>();
                Ok(purge_preview(
                    guard,
                    target,
                    ledger.revisions.len(),
                    ledger.defects.len(),
                    defect_revisions,
                    ledger.revisions.len() + defect_revisions,
                ))
            }
            PurgeTarget::Defect(path) => {
                let ledger = workspace
                    .ledgers
                    .get(&path.ledger().code())
                    .ok_or_else(|| not_found("ledger does not exist"))?;
                let defect = ledger
                    .defects
                    .get(&path.code())
                    .ok_or_else(|| not_found("defect does not exist"))?;
                Ok(purge_preview(
                    guard,
                    target,
                    0,
                    1,
                    defect.revisions.len(),
                    defect.revisions.len(),
                ))
            }
        }
    }

    fn workspace(&self, name: &WorkspaceName) -> Result<&WorkspaceState> {
        self.workspaces
            .get(name)
            .ok_or_else(|| not_found(format!("workspace `{name}` does not exist")))
    }

    fn facts(&self) -> BTreeSet<StoredFact> {
        let mut facts = BTreeSet::from([StoredFact::new(
            Relation::StorageContract,
            Value::Tuple(vec![self.contract.encode()]),
        )]);
        for (workspace_name, workspace) in &self.workspaces {
            let anchor = workspace.anchor.expect("validated workspace has an anchor");
            facts.insert(StoredFact::new(
                Relation::Workspace,
                Value::Tuple(vec![
                    Value::Text(workspace_name.as_str().to_owned()),
                    Value::U64(workspace.revision.get()),
                    anchor.encode(),
                ]),
            ));
            for (ledger_code, ledger) in &workspace.ledgers {
                facts.insert(StoredFact::new(
                    Relation::LedgerCurrent,
                    Value::Tuple(vec![
                        Value::Text(workspace_name.as_str().to_owned()),
                        Value::U64(u64::from(ledger_code.get())),
                        Value::U64(ledger.current.get()),
                    ]),
                ));
                for (revision, stored) in &ledger.revisions {
                    facts.insert(StoredFact::new(
                        Relation::LedgerRevision,
                        Value::Tuple(vec![
                            Value::Text(workspace_name.as_str().to_owned()),
                            Value::U64(u64::from(ledger_code.get())),
                            Value::U64(revision.get()),
                            stored.document.encode(),
                        ]),
                    ));
                }
                for (defect_code, defect) in &ledger.defects {
                    facts.insert(StoredFact::new(
                        Relation::DefectCurrent,
                        Value::Tuple(vec![
                            Value::Text(workspace_name.as_str().to_owned()),
                            Value::U64(u64::from(ledger_code.get())),
                            Value::U64(u64::from(defect_code.get())),
                            Value::U64(defect.current.get()),
                        ]),
                    ));
                    for (revision, stored) in &defect.revisions {
                        facts.insert(StoredFact::new(
                            Relation::DefectRevision,
                            Value::Tuple(vec![
                                Value::Text(workspace_name.as_str().to_owned()),
                                Value::U64(u64::from(ledger_code.get())),
                                Value::U64(u64::from(defect_code.get())),
                                Value::U64(revision.get()),
                                stored.document.encode(),
                            ]),
                        ));
                    }
                }
            }
        }
        facts
    }

    fn validate(&self, limits: &LedgerLimits) -> Result<()> {
        for (workspace_name, workspace) in &self.workspaces {
            if workspace.revision == WorkspaceRevision::ABSENT || workspace.anchor.is_none() {
                return Err(corrupt(
                    "materialized workspace has an invalid anchor or revision",
                ));
            }
            validate_last_purge(workspace_name, workspace)?;
            if workspace.ledgers.len() > limits.max_ledgers_per_workspace() {
                return Err(resource("workspace exceeds the configured ledger limit"));
            }
            for (ledger_code, ledger) in &workspace.ledgers {
                validate_revision_sequence(&ledger.revisions, ledger.current, "ledger")?;
                let current = ledger
                    .revisions
                    .get(&ledger.current)
                    .ok_or_else(|| corrupt("ledger current revision is missing"))?;
                current.value.schema().validate_limits(limits)?;
                if ledger.defects.len() > limits.max_defects_per_ledger() {
                    return Err(resource("ledger exceeds the configured defect limit"));
                }
                for defect in ledger.defects.values() {
                    validate_revision_sequence(&defect.revisions, defect.current, "defect")?;
                    let row = &defect
                        .revisions
                        .get(&defect.current)
                        .ok_or_else(|| corrupt("defect current revision is missing"))?
                        .value;
                    row.validate_against(current.value.schema())
                        .map_err(|error| {
                            LedgerError::with_source(
                                ErrorKind::CorruptState,
                                Phase::Validate,
                                "stored defect does not conform to current schema",
                                error,
                            )
                        })?;
                }
                let _ = LedgerPath::new(workspace_name.clone(), *ledger_code);
            }
        }
        self.validate_machine()
    }

    fn validate_machine(&self) -> Result<()> {
        let mut snapshot =
            ledger_projection::Snapshot::new(SourceBasis::from_bytes(b"pisct-ledger-authority"));
        let mut expected_ledgers = BTreeSet::new();
        let mut expected_defects = BTreeSet::new();
        for (workspace, state) in &self.workspaces {
            for (ledger, history) in &state.ledgers {
                let row = ledger_projection::selected_ledger::Row {
                    workspace: workspace.as_str().to_owned(),
                    ledger: u64::from(ledger.get()),
                    revision: history.current.get(),
                };
                snapshot.insert::<ledger_projection::selected_ledger::Relation>(row.clone());
                expected_ledgers.insert(ledger_projection::active_ledger::Row {
                    workspace: row.workspace,
                    ledger: row.ledger,
                    revision: row.revision,
                });
                for (defect, defect_history) in &history.defects {
                    let row = ledger_projection::selected_defect::Row {
                        workspace: workspace.as_str().to_owned(),
                        ledger: u64::from(ledger.get()),
                        defect: u64::from(defect.get()),
                        revision: defect_history.current.get(),
                    };
                    snapshot.insert::<ledger_projection::selected_defect::Relation>(row.clone());
                    expected_defects.insert(ledger_projection::active_defect::Row {
                        workspace: row.workspace,
                        ledger: row.ledger,
                        defect: row.defect,
                        revision: row.revision,
                    });
                }
            }
        }
        let machine = ledger_projection::Machine::from_snapshot(snapshot).map_err(machine_error)?;
        let ledgers = machine
            .query::<ledger_projection::active_ledger::Relation>(
                &ledger_projection::active_ledger::Pattern {
                    workspace: None,
                    ledger: None,
                    revision: None,
                },
            )
            .map_err(machine_query_error)?
            .into_iter()
            .collect::<BTreeSet<_>>();
        let defects = machine
            .query::<ledger_projection::active_defect::Relation>(
                &ledger_projection::active_defect::Pattern {
                    workspace: None,
                    ledger: None,
                    defect: None,
                    revision: None,
                },
            )
            .map_err(machine_query_error)?
            .into_iter()
            .collect::<BTreeSet<_>>();
        if ledgers != expected_ledgers || defects != expected_defects {
            return Err(corrupt(
                "compiled ledger projection disagrees with authoritative selections",
            ));
        }
        Ok(())
    }
}

fn validate_revision_sequence<T>(
    revisions: &BTreeMap<LogicalRevision, StoredRevision<T>>,
    current: LogicalRevision,
    label: &str,
) -> Result<()> {
    let mut expected = LogicalRevision::INITIAL;
    for revision in revisions.keys() {
        if *revision != expected {
            return Err(corrupt(format!(
                "{label} revision history is not contiguous from V01"
            )));
        }
        expected = expected.checked_next().ok_or_else(exhausted)?;
    }
    if revisions.last_key_value().map(|(revision, _)| *revision) != Some(current) {
        return Err(corrupt(format!(
            "{label} current revision is not the newest immutable revision"
        )));
    }
    Ok(())
}

fn validate_last_purge(workspace_name: &WorkspaceName, workspace: &WorkspaceState) -> Result<()> {
    let Some(last) = &workspace.last_purge else {
        return Ok(());
    };
    if last.target.workspace() != workspace_name
        || last.expected_revision.checked_next() != Some(workspace.revision)
    {
        return Err(corrupt(
            "workspace purge retry identity does not precede its current revision",
        ));
    }
    let still_exists = match &last.target {
        PurgeTarget::Ledger(path) => workspace.ledgers.contains_key(&path.code()),
        PurgeTarget::Defect(path) => workspace
            .ledgers
            .get(&path.ledger().code())
            .is_some_and(|ledger| ledger.defects.contains_key(&path.code())),
    };
    if still_exists {
        return Err(corrupt("workspace purge retry target still exists"));
    }
    Ok(())
}

fn create_ledger(
    workspace: &mut WorkspaceState,
    workspace_name: &WorkspaceName,
    input: &CreateLedger,
    persistence: &Persistence,
    documents: &mut Vec<PreparedDocument>,
    limits: &LedgerLimits,
    next_guard: WorkspaceRevision,
) -> Result<CommandResult> {
    input.definition().schema().validate_limits(limits)?;
    if workspace.ledgers.len() >= limits.max_ledgers_per_workspace() {
        return Err(resource(
            "workspace has reached the configured ledger limit",
        ));
    }
    let code = lowest_ledger_code(&workspace.ledgers)?;
    let prepared = persistence.prepare_payload("pisct.ledger.definition.v1", input.definition())?;
    let document = prepared.reference;
    documents.push(prepared);
    workspace.ledgers.insert(
        code,
        LedgerHistory {
            current: LogicalRevision::INITIAL,
            revisions: BTreeMap::from([(
                LogicalRevision::INITIAL,
                StoredRevision {
                    document,
                    value: input.definition().clone(),
                },
            )]),
            defects: BTreeMap::new(),
        },
    );
    let ledger = LedgerRevisionPath::new(
        LedgerPath::new(workspace_name.clone(), code),
        LogicalRevision::INITIAL,
    );
    Ok(CommandResult::LedgerCreated {
        ledger,
        guard: WorkspaceGuard::new(workspace_name.clone(), next_guard),
    })
}

fn apply_batch(
    workspace: &mut WorkspaceState,
    input: &ApplyLedgerBatch,
    persistence: &Persistence,
    documents: &mut Vec<PreparedDocument>,
    limits: &LedgerLimits,
    next_guard: WorkspaceRevision,
) -> Result<CommandResult> {
    if input.ledger().path().workspace() != input.guard().workspace() {
        return Err(invalid(
            "ledger batch guard and ledger belong to different workspaces",
        ));
    }
    if input.mutations().len() > limits.max_batch_mutations() {
        return Err(resource(
            "ledger batch exceeds the configured mutation limit",
        ));
    }
    let ledger = workspace
        .ledgers
        .get_mut(&input.ledger().path().code())
        .ok_or_else(|| not_found("ledger does not exist"))?;
    if ledger.current != input.ledger().revision() {
        return Err(stale("ledger definition revision is stale"));
    }
    let mut changed = false;
    let mut changed_defects = Vec::new();
    let mut replaced = BTreeSet::new();
    let workspace_name = input.guard().workspace().clone();
    let ledger_path = input.ledger().path().clone();

    let final_definition = input.definition().cloned().unwrap_or_else(|| {
        ledger
            .revisions
            .get(&ledger.current)
            .expect("validated current revision")
            .value
            .clone()
    });
    final_definition.schema().validate_limits(limits)?;

    for mutation in input.mutations() {
        match mutation {
            DefectMutation::Create { row } => {
                row.validate_against(final_definition.schema())?;
                if ledger.defects.len() >= limits.max_defects_per_ledger() {
                    return Err(resource("ledger has reached the configured defect limit"));
                }
                let code = lowest_defect_code(&ledger.defects)?;
                let prepared = persistence.prepare_payload("pisct.ledger.defect.v1", row)?;
                let document = prepared.reference;
                documents.push(prepared);
                ledger.defects.insert(
                    code,
                    DefectHistory {
                        current: LogicalRevision::INITIAL,
                        revisions: BTreeMap::from([(
                            LogicalRevision::INITIAL,
                            StoredRevision {
                                document,
                                value: row.clone(),
                            },
                        )]),
                    },
                );
                changed_defects.push(DefectRevisionPath::new(
                    DefectPath::new(ledger_path.clone(), code),
                    LogicalRevision::INITIAL,
                ));
                changed = true;
            }
            DefectMutation::Replace { target, row } => {
                if target.path().ledger() != &ledger_path {
                    return Err(invalid("replacement target belongs to a different ledger"));
                }
                if !replaced.insert(target.path().code()) {
                    return Err(invalid("one batch cannot replace the same defect twice"));
                }
                row.validate_against(final_definition.schema())?;
                let history = ledger
                    .defects
                    .get_mut(&target.path().code())
                    .ok_or_else(|| not_found("replacement defect does not exist"))?;
                if history.current != target.revision() {
                    return Err(stale("replacement defect revision is stale"));
                }
                let current = &history
                    .revisions
                    .get(&history.current)
                    .expect("validated current revision")
                    .value;
                if current == row {
                    continue;
                }
                let revision = history.current.checked_next().ok_or_else(exhausted)?;
                let prepared = persistence.prepare_payload("pisct.ledger.defect.v1", row)?;
                let document = prepared.reference;
                documents.push(prepared);
                history.revisions.insert(
                    revision,
                    StoredRevision {
                        document,
                        value: row.clone(),
                    },
                );
                history.current = revision;
                changed_defects.push(DefectRevisionPath::new(target.path().clone(), revision));
                changed = true;
            }
        }
    }

    let current_definition = &ledger
        .revisions
        .get(&ledger.current)
        .expect("validated current revision")
        .value;
    if &final_definition != current_definition {
        let revision = ledger.current.checked_next().ok_or_else(exhausted)?;
        let prepared =
            persistence.prepare_payload("pisct.ledger.definition.v1", &final_definition)?;
        let document = prepared.reference;
        documents.push(prepared);
        ledger.revisions.insert(
            revision,
            StoredRevision {
                document,
                value: final_definition.clone(),
            },
        );
        ledger.current = revision;
        changed = true;
    }
    for defect in ledger.defects.values() {
        defect
            .revisions
            .get(&defect.current)
            .expect("validated current revision")
            .value
            .validate_against(final_definition.schema())?;
    }
    if !changed {
        return Err(LedgerError::message(
            ErrorKind::InvalidTransition,
            Phase::Validate,
            "ledger batch makes no semantic change",
        ));
    }
    Ok(CommandResult::BatchApplied {
        ledger: LedgerRevisionPath::new(ledger_path, ledger.current),
        defects: changed_defects,
        guard: WorkspaceGuard::new(workspace_name, next_guard),
    })
}

fn purge(
    workspace: &mut WorkspaceState,
    input: &PurgeLedger,
    next_guard: WorkspaceRevision,
) -> Result<CommandResult> {
    if input.target().workspace() != input.guard().workspace() {
        return Err(invalid(
            "purge guard and target belong to different workspaces",
        ));
    }
    match input.target() {
        PurgeTarget::Ledger(path) => {
            workspace
                .ledgers
                .remove(&path.code())
                .ok_or_else(|| not_found("ledger does not exist"))?;
        }
        PurgeTarget::Defect(path) => {
            let ledger = workspace
                .ledgers
                .get_mut(&path.ledger().code())
                .ok_or_else(|| not_found("ledger does not exist"))?;
            ledger
                .defects
                .remove(&path.code())
                .ok_or_else(|| not_found("defect does not exist"))?;
        }
    }
    Ok(CommandResult::Purged {
        target: input.target().clone(),
        guard: WorkspaceGuard::new(input.guard().workspace().clone(), next_guard),
    })
}

fn derive_progress(
    definition: &LedgerDefinition,
    ledger: &LedgerHistory,
) -> Vec<crate::ProgressCount> {
    let mut counts: BTreeMap<(crate::ColumnKey, ProgressValue), usize> = BTreeMap::new();
    for column in definition.schema().columns() {
        if !matches!(
            column.column_type(),
            crate::ColumnType::Boolean | crate::ColumnType::Choice(_)
        ) {
            continue;
        }
        for defect in ledger.defects.values() {
            let row = &defect
                .revisions
                .get(&defect.current)
                .expect("validated current revision")
                .value;
            let value = row
                .cells()
                .iter()
                .find(|cell| cell.key() == column.key())
                .map_or(ProgressValue::Unset, |cell| match cell.value() {
                    CellValue::Boolean(value) => ProgressValue::Boolean(*value),
                    CellValue::Choice(value) => ProgressValue::Choice(value.clone()),
                    _ => unreachable!("validated progress cell has matching type"),
                });
            *counts.entry((column.key().clone(), value)).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|((column, value), count)| progress_count(column, value, count))
        .collect()
}

fn lowest_ledger_code<T>(values: &BTreeMap<LedgerCode, T>) -> Result<LedgerCode> {
    for value in 1..=u16::MAX {
        let code = LedgerCode::new(value).expect("range begins at one");
        if !values.contains_key(&code) {
            return Ok(code);
        }
    }
    Err(exhausted())
}

fn lowest_defect_code<T>(values: &BTreeMap<DefectCode, T>) -> Result<DefectCode> {
    for value in 1..=u16::MAX {
        let code = DefectCode::new(value).expect("range begins at one");
        if !values.contains_key(&code) {
            return Ok(code);
        }
    }
    Err(exhausted())
}

impl Persistence {
    pub(crate) async fn open(
        database: Database,
        limits: LedgerLimits,
    ) -> Result<(Self, Authority)> {
        validate_limits(&limits)?;
        let preparation = database.prepare().await.map_err(map_database_error)?;
        let mut persistence = Self {
            database,
            preparation,
            limits,
        };
        let authority = match (SnapshotDecoder {
            snapshot: persistence.preparation.snapshot(),
            limits: &persistence.limits,
        })
        .load_optional()?
        {
            Some(authority) => authority,
            None => persistence.initialize().await?,
        };
        Ok((persistence, authority))
    }

    pub(crate) fn open_prepared(
        database: Database,
        preparation: Preparation,
        limits: LedgerLimits,
    ) -> Result<(Self, Authority)> {
        let authority = Authority::from_snapshot(preparation.snapshot(), &limits)?;
        Ok((
            Self {
                database,
                preparation,
                limits,
            },
            authority,
        ))
    }

    pub(crate) const fn limits(&self) -> &LedgerLimits {
        &self.limits
    }

    fn prepare_payload<T: Serialize>(
        &self,
        type_name: &'static str,
        value: &T,
    ) -> Result<PreparedDocument> {
        let body = canonical_body(type_name, value)?;
        if body.as_bytes().len() > self.limits.max_document_bytes() {
            return Err(resource(
                "immutable ledger document exceeds the configured byte limit",
            ));
        }
        let create = self
            .preparation
            .prepare_document(body)
            .map_err(map_database_error)?;
        Ok(PreparedDocument {
            reference: DocumentReference::new(create.document_id(), Revision::INITIAL),
            create,
        })
    }

    pub(crate) async fn commit(
        &mut self,
        current: &Authority,
        prepared: PreparedCommand,
    ) -> Result<(CommandResult, CommitResult)> {
        match prepared {
            PreparedCommand::Replay(result) => {
                let batch = self.preparation.write_batch();
                let outcome = match self.database.apply(&batch).await {
                    Ok(_) => CommitResult::Applied(current.clone()),
                    Err(error) => {
                        let (_, stored) = self.reload().await?;
                        CommitResult::Diverged(stored, map_database_error(error))
                    }
                };
                Ok((result, self.refresh_outcome(outcome).await?))
            }
            PreparedCommand::Transition {
                mut proposed,
                documents,
                workspace,
                result,
            } => {
                let current_workspace = current.workspaces.get(&workspace);
                let proposed_workspace = proposed
                    .workspaces
                    .get_mut(&workspace)
                    .expect("prepared transition creates its workspace");
                let anchor_payload = AnchorPayload {
                    workspace: workspace.clone(),
                    revision: proposed_workspace.revision,
                    last_purge: proposed_workspace.last_purge.clone(),
                };
                let mut batch = self.preparation.write_batch();
                match current_workspace.and_then(|state| state.anchor) {
                    Some(anchor) => {
                        let revision = anchor.revision.checked_next().ok_or_else(exhausted)?;
                        let body = canonical_body("pisct.ledger.workspace.v1", &anchor_payload)?;
                        if body.as_bytes().len() > self.limits.max_document_bytes() {
                            return Err(resource(
                                "workspace recovery anchor exceeds the configured document limit",
                            ));
                        }
                        batch
                            .revise_document(DocumentRevision::new(
                                anchor.document_id,
                                anchor.revision,
                                body,
                            ))
                            .map_err(map_batch_error)?;
                        proposed_workspace.anchor =
                            Some(DocumentReference::new(anchor.document_id, revision));
                    }
                    None => {
                        let prepared_anchor =
                            self.prepare_payload("pisct.ledger.workspace.v1", &anchor_payload)?;
                        proposed_workspace.anchor = Some(prepared_anchor.reference);
                        batch
                            .create_document(prepared_anchor.create)
                            .map_err(map_batch_error)?;
                    }
                }
                proposed.validate(&self.limits)?;
                let old_facts = current.facts();
                let new_facts = proposed.facts();
                for fact in old_facts.difference(&new_facts) {
                    batch
                        .retract_fact(fact.input().key().clone())
                        .map_err(map_batch_error)?;
                }
                for fact in new_facts.difference(&old_facts) {
                    batch.assert_fact(fact.input()).map_err(map_batch_error)?;
                }
                for document in documents {
                    batch
                        .create_document(document.create)
                        .map_err(map_batch_error)?;
                }
                let outcome = match self.database.apply(&batch).await {
                    Ok(_) => CommitResult::Applied(proposed),
                    Err(error) => self.reconcile(current, proposed, &batch, error).await?,
                };
                Ok((result, self.refresh_outcome(outcome).await?))
            }
        }
    }

    async fn initialize(&mut self) -> Result<Authority> {
        let prepared = self.prepare_payload("pisct.ledger.storage-contract.v1", &self.limits)?;
        let authority = Authority {
            contract: prepared.reference,
            workspaces: BTreeMap::new(),
        };
        let mut batch = self.preparation.write_batch();
        batch
            .create_document(prepared.create)
            .map_err(map_batch_error)?;
        batch
            .assert_fact(
                authority
                    .facts()
                    .into_iter()
                    .next()
                    .expect("storage contract fact")
                    .input(),
            )
            .map_err(map_batch_error)?;
        let result = self.database.apply(&batch).await;
        let (preparation, stored) = match result {
            Ok(_) => self.reload().await.map_err(|error| {
                reconciliation_readback_error(ErrorKind::CommitOutcomeUnknown, error)
            })?,
            Err(error) => match self.reload().await {
                Ok((preparation, stored)) if stored == authority => (preparation, stored),
                _ => return Err(map_database_error(error)),
            },
        };
        self.preparation = preparation;
        Ok(stored)
    }

    async fn reconcile(
        &self,
        current: &Authority,
        proposed: Authority,
        batch: &WriteBatch,
        error: DatabaseError,
    ) -> Result<CommitResult> {
        if matches!(error, DatabaseError::StaleSnapshot { .. }) {
            let (_, stored) = self.reload().await?;
            return Ok(CommitResult::Diverged(stored, map_database_error(error)));
        }
        reconcile_after_commit_error(
            current,
            proposed,
            map_database_error(error),
            || async { self.reload().await.map(|(_, authority)| authority) },
            || async {
                self.database
                    .apply(batch)
                    .await
                    .map(|_| ())
                    .map_err(map_database_error)
            },
        )
        .await
    }

    async fn reload(&self) -> Result<(Preparation, Authority)> {
        let preparation = self
            .database
            .prepare()
            .await
            .map_err(|error| map_database_error_at(error, Phase::Load))?;
        let authority = Authority::from_snapshot(preparation.snapshot(), &self.limits)?;
        Ok((preparation, authority))
    }

    async fn refresh_outcome(&mut self, outcome: CommitResult) -> Result<CommitResult> {
        let (preparation, authority) = self.reload().await.map_err(|error| match &outcome {
            CommitResult::Applied(_) => {
                reconciliation_readback_error(ErrorKind::CommitOutcomeUnknown, error)
            }
            CommitResult::Diverged(_, _) => error,
        })?;
        self.preparation = preparation;
        Ok(match outcome {
            CommitResult::Applied(_) => CommitResult::Applied(authority),
            CommitResult::Diverged(_, error) => CommitResult::Diverged(authority, error),
        })
    }
}

impl SnapshotDecoder<'_> {
    fn load_optional(&self) -> Result<Option<Authority>> {
        let all = self.snapshot.input_facts();
        let mut facts = BTreeSet::new();
        for input in all {
            let Some(relation) = Relation::parse(input.key().relation().as_str())? else {
                continue;
            };
            if input.provenance().is_some() {
                return Err(corrupt("ledger facts cannot carry provenance"));
            }
            let value = Value::decode(input.key().tuple().as_bytes()).map_err(|error| {
                LedgerError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Load,
                    "ledger fact tuple is malformed",
                    error,
                )
            })?;
            facts.insert(StoredFact::new(relation, value));
        }
        if facts.is_empty() {
            return Ok(None);
        }
        let authority = self.decode_authority(&facts)?;
        if authority.facts() != facts {
            return Err(corrupt("ledger fact set is incomplete or contradictory"));
        }
        authority.validate(self.limits)?;
        Ok(Some(authority))
    }

    fn decode_authority(&self, facts: &BTreeSet<StoredFact>) -> Result<Authority> {
        let contract_facts = facts
            .iter()
            .filter(|fact| fact.relation == Relation::StorageContract)
            .collect::<Vec<_>>();
        let [contract_fact] = contract_facts.as_slice() else {
            return Err(corrupt(
                "ledger family requires exactly one storage contract",
            ));
        };
        let [contract_value] = tuple_fields(&contract_fact.value, "storage contract", 1)? else {
            unreachable!()
        };
        let contract = DocumentReference::decode(contract_value, "storage contract")?;
        let stored_limits: LedgerLimits =
            self.load_document(contract, "pisct.ledger.storage-contract.v1")?;
        if &stored_limits != self.limits {
            return Err(LedgerError::message(
                ErrorKind::InvalidConfiguration,
                Phase::Load,
                "configured limits differ from the persisted ledger storage contract",
            ));
        }

        let mut workspaces = BTreeMap::new();
        for fact in facts
            .iter()
            .filter(|fact| fact.relation == Relation::Workspace)
        {
            let fields = tuple_fields(&fact.value, "workspace", 3)?;
            let workspace = decode_workspace(&fields[0])?;
            let revision = WorkspaceRevision::new(expect_u64(&fields[1], "workspace revision")?);
            if revision == WorkspaceRevision::ABSENT {
                return Err(corrupt("stored workspace revision cannot be zero"));
            }
            let anchor = DocumentReference::decode(&fields[2], "workspace")?;
            let payload: AnchorPayload = self.load_document(anchor, "pisct.ledger.workspace.v1")?;
            if payload.workspace != workspace || payload.revision != revision {
                return Err(corrupt("workspace fact and anchor document disagree"));
            }
            let current = self
                .snapshot
                .document(anchor.document_id)
                .ok_or_else(|| corrupt("workspace anchor document is missing"))?;
            if current.revision() != anchor.revision {
                return Err(corrupt("workspace anchor fact is not current"));
            }
            if workspaces
                .insert(
                    workspace,
                    WorkspaceState {
                        revision,
                        anchor: Some(anchor),
                        last_purge: payload.last_purge,
                        ledgers: BTreeMap::new(),
                    },
                )
                .is_some()
            {
                return Err(corrupt("duplicate workspace fact"));
            }
        }

        for fact in facts
            .iter()
            .filter(|fact| fact.relation == Relation::LedgerRevision)
        {
            let fields = tuple_fields(&fact.value, "ledger revision", 4)?;
            let workspace = decode_workspace(&fields[0])?;
            let ledger = decode_ledger_code(&fields[1])?;
            let revision = decode_logical_revision(&fields[2])?;
            let reference = DocumentReference::decode(&fields[3], "ledger revision")?;
            let definition: LedgerDefinition =
                self.load_document(reference, "pisct.ledger.definition.v1")?;
            let workspace = workspaces
                .get_mut(&workspace)
                .ok_or_else(|| corrupt("ledger revision has no workspace"))?;
            let history = workspace
                .ledgers
                .entry(ledger)
                .or_insert_with(|| LedgerHistory {
                    current: LogicalRevision::INITIAL,
                    revisions: BTreeMap::new(),
                    defects: BTreeMap::new(),
                });
            if history
                .revisions
                .insert(
                    revision,
                    StoredRevision {
                        document: reference,
                        value: definition,
                    },
                )
                .is_some()
            {
                return Err(corrupt("duplicate ledger revision"));
            }
        }
        for fact in facts
            .iter()
            .filter(|fact| fact.relation == Relation::LedgerCurrent)
        {
            let fields = tuple_fields(&fact.value, "ledger current", 3)?;
            let workspace = decode_workspace(&fields[0])?;
            let ledger = decode_ledger_code(&fields[1])?;
            let revision = decode_logical_revision(&fields[2])?;
            let history = workspaces
                .get_mut(&workspace)
                .and_then(|value| value.ledgers.get_mut(&ledger))
                .ok_or_else(|| corrupt("ledger selection has no revision history"))?;
            if history.current != LogicalRevision::INITIAL && history.current != revision {
                return Err(corrupt("duplicate ledger current selection"));
            }
            history.current = revision;
        }
        for fact in facts
            .iter()
            .filter(|fact| fact.relation == Relation::DefectRevision)
        {
            let fields = tuple_fields(&fact.value, "defect revision", 5)?;
            let workspace_name = decode_workspace(&fields[0])?;
            let ledger_code = decode_ledger_code(&fields[1])?;
            let defect_code = decode_defect_code(&fields[2])?;
            let revision = decode_logical_revision(&fields[3])?;
            let reference = DocumentReference::decode(&fields[4], "defect revision")?;
            let row: DefectRow = self.load_document(reference, "pisct.ledger.defect.v1")?;
            let ledger = workspaces
                .get_mut(&workspace_name)
                .and_then(|value| value.ledgers.get_mut(&ledger_code))
                .ok_or_else(|| corrupt("defect revision has no ledger"))?;
            let history = ledger
                .defects
                .entry(defect_code)
                .or_insert_with(|| DefectHistory {
                    current: LogicalRevision::INITIAL,
                    revisions: BTreeMap::new(),
                });
            if history
                .revisions
                .insert(
                    revision,
                    StoredRevision {
                        document: reference,
                        value: row,
                    },
                )
                .is_some()
            {
                return Err(corrupt("duplicate defect revision"));
            }
        }
        for fact in facts
            .iter()
            .filter(|fact| fact.relation == Relation::DefectCurrent)
        {
            let fields = tuple_fields(&fact.value, "defect current", 4)?;
            let workspace = decode_workspace(&fields[0])?;
            let ledger = decode_ledger_code(&fields[1])?;
            let defect = decode_defect_code(&fields[2])?;
            let revision = decode_logical_revision(&fields[3])?;
            let history = workspaces
                .get_mut(&workspace)
                .and_then(|value| value.ledgers.get_mut(&ledger))
                .and_then(|value| value.defects.get_mut(&defect))
                .ok_or_else(|| corrupt("defect selection has no revision history"))?;
            if history.current != LogicalRevision::INITIAL && history.current != revision {
                return Err(corrupt("duplicate defect current selection"));
            }
            history.current = revision;
        }
        Ok(Authority {
            contract,
            workspaces,
        })
    }

    fn load_document<T: DeserializeOwned + Serialize>(
        &self,
        reference: DocumentReference,
        type_name: &'static str,
    ) -> Result<T> {
        let record = self
            .snapshot
            .document_revision(reference.document_id, reference.revision)
            .ok_or_else(|| corrupt(format!("referenced {type_name} document is missing")))?;
        decode_body(record.body(), type_name)
    }
}

fn validate_limits(limits: &LedgerLimits) -> Result<()> {
    limits.validate().map_err(|error| {
        LedgerError::with_source(
            ErrorKind::InvalidConfiguration,
            Phase::Construction,
            "ledger limits are invalid",
            error,
        )
    })
}

async fn reconcile_after_commit_error<Reload, ReloadFuture, Retry, RetryFuture>(
    current: &Authority,
    proposed: Authority,
    error: LedgerError,
    mut reload: Reload,
    mut retry: Retry,
) -> Result<CommitResult>
where
    Reload: FnMut() -> ReloadFuture,
    ReloadFuture: Future<Output = Result<Authority>>,
    Retry: FnMut() -> RetryFuture,
    RetryFuture: Future<Output = Result<()>>,
{
    let kind = error.kind();
    if !matches!(
        kind,
        ErrorKind::CommitOutcomeUnknown | ErrorKind::Stale | ErrorKind::Conflict
    ) {
        return Err(error);
    }
    let stored = reload()
        .await
        .map_err(|load_error| reconciliation_readback_error(kind, load_error))?;
    if stored == proposed {
        return Ok(CommitResult::Applied(stored));
    }
    if kind == ErrorKind::CommitOutcomeUnknown && stored == *current {
        match retry().await {
            Ok(()) => return Ok(CommitResult::Applied(proposed)),
            Err(retry)
                if matches!(
                    retry.kind(),
                    ErrorKind::CommitOutcomeUnknown | ErrorKind::Stale | ErrorKind::Conflict
                ) =>
            {
                let reloaded = reload()
                    .await
                    .map_err(|load_error| reconciliation_readback_error(kind, load_error))?;
                if reloaded == proposed {
                    return Ok(CommitResult::Applied(reloaded));
                }
                return Ok(CommitResult::Diverged(
                    reloaded,
                    stale("ledger authority diverged while reconciling an unknown commit"),
                ));
            }
            Err(retry) => return Err(retry),
        }
    }
    Ok(CommitResult::Diverged(
        stored,
        stale("ledger authority changed concurrently"),
    ))
}

fn reconciliation_readback_error(kind: ErrorKind, load_error: LedgerError) -> LedgerError {
    if kind == ErrorKind::CommitOutcomeUnknown {
        LedgerError::with_source(
            ErrorKind::CommitOutcomeUnknown,
            Phase::Persist,
            "ledger authority could not be reloaded after an unknown commit outcome",
            load_error,
        )
    } else {
        load_error
    }
}

fn canonical_body<T: Serialize>(type_name: &'static str, value: &T) -> Result<DocumentBody> {
    let bytes = serde_json::to_vec(value).map_err(|error| {
        LedgerError::with_source(
            ErrorKind::InvalidInput,
            Phase::Normalize,
            format!("cannot encode {type_name}"),
            error,
        )
    })?;
    Ok(DocumentBody::new(
        Value::Record {
            type_name: type_name.to_owned(),
            fields: vec![Value::Bytes(bytes)],
        }
        .encode(),
    ))
}

fn decode_body<T: DeserializeOwned + Serialize>(
    body: &DocumentBody,
    type_name: &'static str,
) -> Result<T> {
    let value = Value::decode(body.as_bytes()).map_err(|error| {
        LedgerError::with_source(
            ErrorKind::CorruptState,
            Phase::Load,
            format!("{type_name} document is malformed"),
            error,
        )
    })?;
    let Value::Record {
        type_name: actual,
        fields,
    } = value
    else {
        return Err(corrupt(format!("document is not {type_name}")));
    };
    let [Value::Bytes(bytes)] = fields.as_slice() else {
        return Err(corrupt(format!("{type_name} document has the wrong shape")));
    };
    if actual != type_name {
        return Err(corrupt(format!(
            "document type `{actual}` is not `{type_name}`"
        )));
    }
    let decoded = serde_json::from_slice::<T>(bytes).map_err(|error| {
        LedgerError::with_source(
            ErrorKind::CorruptState,
            Phase::Load,
            format!("{type_name} JSON is invalid"),
            error,
        )
    })?;
    let canonical = serde_json::to_vec(&decoded).map_err(|error| {
        LedgerError::with_source(
            ErrorKind::CorruptState,
            Phase::Load,
            format!("{type_name} cannot be re-encoded"),
            error,
        )
    })?;
    if canonical != *bytes {
        return Err(corrupt(format!("{type_name} JSON is noncanonical")));
    }
    Ok(decoded)
}

fn tuple_fields<'a>(value: &'a Value, label: &str, expected: usize) -> Result<&'a [Value]> {
    let Value::Tuple(fields) = value else {
        return Err(corrupt(format!("{label} fact is not a tuple")));
    };
    if fields.len() != expected {
        return Err(corrupt(format!(
            "{label} fact has {} fields, expected {expected}",
            fields.len()
        )));
    }
    Ok(fields)
}

fn expect_u64(value: &Value, label: &str) -> Result<u64> {
    if let Value::U64(value) = value {
        Ok(*value)
    } else {
        Err(corrupt(format!("{label} is not an unsigned integer")))
    }
}
fn decode_workspace(value: &Value) -> Result<WorkspaceName> {
    if let Value::Text(value) = value {
        WorkspaceName::new(value.clone()).map_err(|error| {
            LedgerError::with_source(
                ErrorKind::CorruptState,
                Phase::Load,
                "stored workspace name is invalid",
                error,
            )
        })
    } else {
        Err(corrupt("workspace is not text"))
    }
}
fn decode_ledger_code(value: &Value) -> Result<LedgerCode> {
    u16::try_from(expect_u64(value, "ledger code")?)
        .ok()
        .and_then(LedgerCode::new)
        .ok_or_else(|| corrupt("stored ledger code is invalid"))
}
fn decode_defect_code(value: &Value) -> Result<DefectCode> {
    u16::try_from(expect_u64(value, "defect code")?)
        .ok()
        .and_then(DefectCode::new)
        .ok_or_else(|| corrupt("stored defect code is invalid"))
}
fn decode_logical_revision(value: &Value) -> Result<LogicalRevision> {
    expect_u64(value, "logical revision")
        .ok()
        .and_then(LogicalRevision::new)
        .ok_or_else(|| corrupt("stored logical revision is invalid"))
}

fn machine_error(error: pisct_state_machine::StateError) -> LedgerError {
    LedgerError::with_source(
        ErrorKind::CorruptState,
        Phase::Validate,
        "compiled ledger projection rejected authority",
        error,
    )
}
fn machine_query_error(error: pisct_state_machine::QueryError) -> LedgerError {
    LedgerError::with_source(
        ErrorKind::CorruptState,
        Phase::Validate,
        "compiled ledger projection query failed",
        error,
    )
}
fn map_batch_error(error: BatchError) -> LedgerError {
    LedgerError::with_source(
        ErrorKind::InvalidTransition,
        Phase::Validate,
        "normalized ledger write batch is contradictory",
        error,
    )
}
fn map_database_error(error: DatabaseError) -> LedgerError {
    map_database_error_at(error, Phase::Persist)
}
fn map_database_error_at(error: DatabaseError, phase: Phase) -> LedgerError {
    let kind = match error.kind() {
        DatabaseErrorKind::InvalidPath | DatabaseErrorKind::Filesystem => {
            ErrorKind::InvalidConfiguration
        }
        DatabaseErrorKind::ForeignDatabase
        | DatabaseErrorKind::UnsupportedVersion
        | DatabaseErrorKind::InvalidSchema
        | DatabaseErrorKind::NotFound => ErrorKind::CorruptState,
        DatabaseErrorKind::Stale => ErrorKind::Stale,
        DatabaseErrorKind::Conflict => ErrorKind::Conflict,
        DatabaseErrorKind::Exhausted => ErrorKind::ResourceLimit,
        DatabaseErrorKind::CommitOutcomeUnknown => ErrorKind::CommitOutcomeUnknown,
        DatabaseErrorKind::Contention => ErrorKind::Contention,
        DatabaseErrorKind::Backend | DatabaseErrorKind::Cleanup => ErrorKind::Persistence,
        _ => ErrorKind::Persistence,
    };
    LedgerError::with_source(kind, phase, "ledger database operation failed", error)
}
fn invalid(message: impl Into<String>) -> LedgerError {
    LedgerError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}
fn stale(message: impl Into<String>) -> LedgerError {
    LedgerError::message(ErrorKind::Stale, Phase::Validate, message)
}
fn not_found(message: impl Into<String>) -> LedgerError {
    LedgerError::message(ErrorKind::NotFound, Phase::Query, message)
}
fn resource(message: impl Into<String>) -> LedgerError {
    LedgerError::message(ErrorKind::ResourceLimit, Phase::Validate, message)
}
fn corrupt(message: impl Into<String>) -> LedgerError {
    LedgerError::message(ErrorKind::CorruptState, Phase::Load, message)
}
fn exhausted() -> LedgerError {
    resource("ledger identity or revision space is exhausted")
}

#[cfg(test)]
mod reconciliation_tests {
    use std::{cell::Cell, collections::VecDeque, error::Error as _, future::ready};

    use super::*;

    fn authority(document_id: i64) -> Authority {
        Authority {
            contract: DocumentReference::new(
                DocumentId::new(document_id).expect("positive document identity"),
                Revision::INITIAL,
            ),
            workspaces: BTreeMap::new(),
        }
    }

    fn error(kind: ErrorKind, phase: Phase, message: &'static str) -> LedgerError {
        LedgerError::message(kind, phase, message)
    }

    #[tokio::test]
    async fn unknown_commit_failed_initial_readback_preserves_uncertainty() {
        let current = authority(1);
        let proposed = authority(2);
        let mut reloads = VecDeque::from([Err(error(
            ErrorKind::Persistence,
            Phase::Load,
            "initial readback failed",
        ))]);
        let retries = Cell::new(0);

        let failure = match reconcile_after_commit_error(
            &current,
            proposed,
            error(
                ErrorKind::CommitOutcomeUnknown,
                Phase::Persist,
                "apply acknowledgement was unknown",
            ),
            || ready(reloads.pop_front().expect("scripted readback")),
            || {
                retries.set(retries.get() + 1);
                ready(Ok(()))
            },
        )
        .await
        {
            Ok(_) => panic!("failed readback must retain commit uncertainty"),
            Err(failure) => failure,
        };

        assert_eq!(failure.kind(), ErrorKind::CommitOutcomeUnknown);
        assert_eq!(failure.phase(), Phase::Persist);
        assert_eq!(
            failure.source().expect("readback diagnosis").to_string(),
            "initial readback failed"
        );
        assert_eq!(retries.get(), 0);
    }

    #[tokio::test]
    async fn unknown_commit_failed_post_retry_readback_preserves_uncertainty() {
        let current = authority(1);
        let proposed = authority(2);
        let mut reloads = VecDeque::from([
            Ok(current.clone()),
            Err(error(
                ErrorKind::Persistence,
                Phase::Load,
                "post-retry readback failed",
            )),
        ]);
        let retries = Cell::new(0);
        let mut retry = Some(Err(error(
            ErrorKind::CommitOutcomeUnknown,
            Phase::Persist,
            "retry acknowledgement was unknown",
        )));

        let failure = match reconcile_after_commit_error(
            &current,
            proposed,
            error(
                ErrorKind::CommitOutcomeUnknown,
                Phase::Persist,
                "apply acknowledgement was unknown",
            ),
            || ready(reloads.pop_front().expect("scripted readback")),
            || {
                retries.set(retries.get() + 1);
                ready(retry.take().expect("single scripted retry"))
            },
        )
        .await
        {
            Ok(_) => panic!("failed post-retry readback must retain commit uncertainty"),
            Err(failure) => failure,
        };

        assert_eq!(failure.kind(), ErrorKind::CommitOutcomeUnknown);
        assert_eq!(failure.phase(), Phase::Persist);
        assert_eq!(
            failure.source().expect("readback diagnosis").to_string(),
            "post-retry readback failed"
        );
        assert_eq!(retries.get(), 1);
    }

    #[tokio::test]
    async fn unknown_commit_with_committed_proposal_reconciles_without_retry() {
        let current = authority(1);
        let proposed = authority(2);
        let mut reloads = VecDeque::from([Ok(proposed.clone())]);
        let retries = Cell::new(0);

        let outcome = reconcile_after_commit_error(
            &current,
            proposed.clone(),
            error(
                ErrorKind::CommitOutcomeUnknown,
                Phase::Persist,
                "apply acknowledgement was unknown",
            ),
            || ready(reloads.pop_front().expect("scripted readback")),
            || {
                retries.set(retries.get() + 1);
                ready(Ok(()))
            },
        )
        .await
        .expect("committed proposal reconciles");

        let CommitResult::Applied(stored) = outcome else {
            panic!("committed proposal must be applied");
        };
        assert_eq!(stored, proposed);
        assert_eq!(retries.get(), 0);
    }

    #[tokio::test]
    async fn unknown_commit_with_exact_pre_state_retries_once() {
        let current = authority(1);
        let proposed = authority(2);
        let mut reloads = VecDeque::from([Ok(current.clone())]);
        let retries = Cell::new(0);

        let outcome = reconcile_after_commit_error(
            &current,
            proposed.clone(),
            error(
                ErrorKind::CommitOutcomeUnknown,
                Phase::Persist,
                "apply acknowledgement was unknown",
            ),
            || ready(reloads.pop_front().expect("scripted readback")),
            || {
                retries.set(retries.get() + 1);
                ready(Ok(()))
            },
        )
        .await
        .expect("exact pre-state permits one exact retry");

        let CommitResult::Applied(stored) = outcome else {
            panic!("successful exact retry must apply the proposal");
        };
        assert_eq!(stored, proposed);
        assert_eq!(retries.get(), 1);
    }

    #[tokio::test]
    async fn unknown_commit_with_divergent_state_does_not_retry() {
        let current = authority(1);
        let proposed = authority(2);
        let divergent = authority(3);
        let mut reloads = VecDeque::from([Ok(divergent.clone())]);
        let retries = Cell::new(0);

        let outcome = reconcile_after_commit_error(
            &current,
            proposed,
            error(
                ErrorKind::CommitOutcomeUnknown,
                Phase::Persist,
                "apply acknowledgement was unknown",
            ),
            || ready(reloads.pop_front().expect("scripted readback")),
            || {
                retries.set(retries.get() + 1);
                ready(Ok(()))
            },
        )
        .await
        .expect("divergent authority is an observed result");

        let CommitResult::Diverged(stored, failure) = outcome else {
            panic!("divergent authority must not be applied");
        };
        assert_eq!(stored, divergent);
        assert_eq!(failure.kind(), ErrorKind::Stale);
        assert_eq!(retries.get(), 0);
    }

    #[tokio::test]
    async fn stale_and_conflict_apply_failures_never_retry() {
        for kind in [ErrorKind::Stale, ErrorKind::Conflict] {
            let current = authority(1);
            let proposed = authority(2);
            let mut reloads = VecDeque::from([Ok(current.clone())]);
            let retries = Cell::new(0);

            let outcome = reconcile_after_commit_error(
                &current,
                proposed,
                error(kind, Phase::Persist, "known apply failure"),
                || ready(reloads.pop_front().expect("scripted readback")),
                || {
                    retries.set(retries.get() + 1);
                    ready(Ok(()))
                },
            )
            .await
            .expect("authoritative state resolves known apply failure");

            let CommitResult::Diverged(stored, failure) = outcome else {
                panic!("known apply failure must not trigger a blind retry");
            };
            assert_eq!(stored, current);
            assert_eq!(failure.kind(), ErrorKind::Stale);
            assert_eq!(retries.get(), 0);
        }
    }

    #[tokio::test]
    async fn unknown_retry_with_committed_proposal_reconciles_after_readback() {
        let current = authority(1);
        let proposed = authority(2);
        let mut reloads = VecDeque::from([Ok(current.clone()), Ok(proposed.clone())]);
        let retries = Cell::new(0);
        let mut retry = Some(Err(error(
            ErrorKind::Conflict,
            Phase::Persist,
            "retry conflicted after committing",
        )));

        let outcome = reconcile_after_commit_error(
            &current,
            proposed.clone(),
            error(
                ErrorKind::CommitOutcomeUnknown,
                Phase::Persist,
                "apply acknowledgement was unknown",
            ),
            || ready(reloads.pop_front().expect("scripted readback")),
            || {
                retries.set(retries.get() + 1);
                ready(retry.take().expect("single scripted retry"))
            },
        )
        .await
        .expect("post-retry proposal readback reconciles");

        let CommitResult::Applied(stored) = outcome else {
            panic!("post-retry proposal must be applied");
        };
        assert_eq!(stored, proposed);
        assert_eq!(retries.get(), 1);
    }
}
