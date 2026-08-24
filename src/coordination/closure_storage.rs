use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

use turso::{Connection, Value};

use super::{
    closure::{
        AcceptedPlanningReference, CleanupRootResult, ClosureEvent, ClosureLedger,
        CycleCleanupOutcome, CycleCleanupSubmission, EvidenceBasis, FinalizationEvidence,
        FinalizationVersionSource, PlanningResolutionLink, PlanningResolutionSubmission,
        ProjectFinalizationReceipt, ProjectFinalizationSubmission, ResolutionTarget,
        SprawlSubmission, SprawlVerdict, VersionClassification, classify_version_transition,
    },
    domain::{GitObjectId, WorkspaceId},
    git_span::{DerivedCommit, DerivedPathChange, validate_immutable_span},
    lifecycle::{ActionRecord, FrozenAssignmentContext, LifecycleError},
    path::{EntityKind, HierarchyPath},
    review_graph::ReviewDecisionFact,
    role::PlanningReviewReceiptView,
    role::control_contract::{
        CycleCleanupResultInput, CycleCleanupRootInput, CycleCleanupSubmissionInput,
    },
    sha256,
    store::CoordinationStore,
    transaction_boundary::{MutationClassification, MutationProcedure, StoreSql, begin_mutation},
    workflow::{LifecycleStage, active_workflow},
};

impl CoordinationStore {
    pub(super) async fn persist_planning_resolution(
        &self,
        workspace_id: &WorkspaceId,
        link_id: String,
        planning: AcceptedPlanningReference,
        source_evidence_id: String,
        source_evidence_digest: String,
        targets: Vec<ResolutionTarget>,
    ) -> Result<PlanningResolutionLink, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = begin_mutation(
            &mut connection,
            MutationProcedure::PersistClosure,
            MutationClassification::LifecycleClosureMutation,
        )
        .await?;
        let result = Box::pin(bind_planning_resolution(
            &transaction,
            workspace_id,
            link_id,
            planning,
            source_evidence_id,
            source_evidence_digest,
            targets,
        ))
        .await;
        match result {
            Ok(link) => {
                transaction.commit().await?;
                Ok(link)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct LiveSprawlSubmission {
    pub(super) verdict: SprawlVerdict,
    pub(super) normalized_result: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct LiveCycleCleanupSubmission {
    pub(super) input: CycleCleanupSubmissionInput,
}

fn live_cleanup_submission(
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    publication: &super::closure::CyclePublicationReceipt,
    cycle_generation: u64,
    live: &LiveCycleCleanupSubmission,
) -> Result<CycleCleanupSubmission, LifecycleError> {
    let input = &live.input;
    if input.attempt_generation != action.generation {
        return Err(corrupt(
            "cleanup attempt generation does not match the selected action",
        ));
    }
    if input.publication.publication_id != publication.publication_id
        || input.publication.publication_digest != publication.publication_digest
        || input.publication.remote_readback_sha != publication.remote_readback_sha
    {
        return Err(corrupt(
            "cleanup publication evidence does not match the selected cycle readback",
        ));
    }
    let worktree = fs::canonicalize(&frozen.repository_basis.worktree_root)
        .map_err(|error| corrupt(format!("cleanup worktree cannot be resolved: {error}")))?;
    let mut roots = Vec::with_capacity(input.authority_roots.len());
    let mut authority_root_names = Vec::with_capacity(input.authority_roots.len());
    for root in &input.authority_roots {
        let (authority_root, result) = match root {
            CycleCleanupRootInput::Cleaned {
                authority_root,
                cargo_invocation,
                succeeded,
                outcome_evidence,
            } => {
                if cargo_invocation != "cargo clean" {
                    return Err(corrupt(
                        "cleaned authority root requires the exact cargo clean invocation",
                    ));
                }
                let resolved = fs::canonicalize(authority_root).map_err(|error| {
                    corrupt(format!(
                        "cleanup authority root cannot be resolved: {error}"
                    ))
                })?;
                if !resolved.starts_with(&worktree) || !resolved.join("Cargo.toml").is_file() {
                    return Err(corrupt(
                        "cleaned authority root must be a Rust Cargo root inside the assigned worktree",
                    ));
                }
                let resolved = resolved.to_string_lossy().into_owned();
                let outcome_digest = digest(
                    "pisct:closure:cargo-clean-outcome:v1",
                    &(cargo_invocation, succeeded, outcome_evidence),
                )?;
                (
                    resolved.clone(),
                    CleanupRootResult::Cleaned {
                        authority_root: resolved,
                        cargo_invocation: cargo_invocation.clone(),
                        succeeded: *succeeded,
                        outcome_digest,
                    },
                )
            }
            CycleCleanupRootInput::NotApplicable {
                authority_root,
                repository_kind_evidence,
            } => {
                let resolved = fs::canonicalize(authority_root).map_err(|error| {
                    corrupt(format!(
                        "cleanup authority root cannot be resolved: {error}"
                    ))
                })?;
                if !resolved.starts_with(&worktree) || resolved.join("Cargo.toml").is_file() {
                    return Err(corrupt(
                        "not_applicable cleanup requires a non-Rust root inside the assigned worktree",
                    ));
                }
                let resolved = resolved.to_string_lossy().into_owned();
                let repository_kind_evidence_digest = digest(
                    "pisct:closure:repository-kind-evidence:v1",
                    repository_kind_evidence,
                )?;
                (
                    resolved.clone(),
                    CleanupRootResult::NotApplicable {
                        authority_root: resolved,
                        repository_kind_evidence_digest,
                    },
                )
            }
        };
        authority_root_names.push(authority_root);
        roots.push(result);
    }
    authority_root_names.sort();
    let authority_roots_digest = digest(
        "pisct:closure:cleanup-authority-roots:v1",
        &authority_root_names,
    )?;
    let process_audit_digest = digest(
        "pisct:closure:process-audit:v1",
        &(
            input.process_audit.all_owned_processes_closed,
            &input.process_audit.evidence,
        ),
    )?;
    Ok(CycleCleanupSubmission {
        attempt_id: action.action_id.clone(),
        cycle_path: action.target_path.to_string(),
        cycle_generation,
        action_generation: action.generation,
        publication_id: publication.publication_id.clone(),
        publication_digest: publication.publication_digest.clone(),
        remote_readback_sha: publication.remote_readback_sha.clone(),
        authority_roots_digest,
        process_audit_digest,
        all_owned_processes_closed: input.process_audit.all_owned_processes_closed,
        roots,
        context_digest: frozen.context_digest.as_str().to_owned(),
        failure_summary: input.failure_summary.clone(),
    })
}

fn corrupt(error: impl ToString) -> LifecycleError {
    LifecycleError::Corrupt(format!("closure authority: {}", error.to_string()))
}

fn digest<T: serde::Serialize>(domain: &str, value: &T) -> Result<String, LifecycleError> {
    let bytes = serde_json::to_vec(&(domain, value)).map_err(LifecycleError::Serialize)?;
    Ok(sha256::digest_hex(&bytes))
}

fn i64_value(value: u64) -> Result<Value, LifecycleError> {
    i64::try_from(value)
        .map(Value::Integer)
        .map_err(|_| corrupt("closure sequence exceeds SQLite range"))
}

fn basis_from_frozen(
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
) -> Result<EvidenceBasis, LifecycleError> {
    let workflow = active_workflow()
        .map_err(corrupt)?
        .contract_digest()
        .map_err(corrupt)?;
    Ok(EvidenceBasis {
        repository_digest: digest(
            "pisct:closure:repository-basis:v1",
            &frozen.repository_basis,
        )?,
        planning_digest: action
            .planning_snapshot_digest
            .as_ref()
            .map(|digest| digest.as_str().to_owned())
            .unwrap_or_else(|| frozen.snapshot_digest.as_str().to_owned()),
        workflow_digest: workflow,
        checks_digest: frozen.policy_digest.as_str().to_owned(),
        constraints_digest: digest(
            "pisct:closure:authorized-write-paths:v1",
            &frozen.repository_basis.authorized_write_paths,
        )?,
    })
}

fn version_paths(frozen: &FrozenAssignmentContext) -> Result<Vec<String>, LifecycleError> {
    let mut paths = frozen
        .repository_basis
        .authorized_write_paths
        .iter()
        .filter(|path| {
            matches!(
                path.as_str(),
                "Cargo.toml" | "Cargo.lock" | ".codex-plugin/plugin.json"
            )
        })
        .cloned()
        .collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    if paths.is_empty() {
        paths.push("Cargo.toml".to_owned());
    }
    Ok(paths)
}

async fn read_ledger(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<ClosureLedger, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_closure_events
             WHERE workspace_id = ? ORDER BY sequence",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await? {
        let event = serde_json::from_str::<ClosureEvent>(&row.get::<String>(0)?)
            .map_err(|error| corrupt(format!("event payload is invalid: {error}")))?;
        events.push(event);
    }
    ClosureLedger::replay(&events).map_err(corrupt)
}

async fn ensure_bootstrap(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    ledger: &mut ClosureLedger,
) -> Result<(), LifecycleError> {
    if !ledger.events().is_empty() {
        return Ok(());
    }
    ledger
        .declare_project(
            &action.project_path.to_string(),
            1,
            basis_from_frozen(action, frozen)?,
            version_paths(frozen)?,
        )
        .map_err(corrupt)?;

    let mut rows = connection
        .sql_query(
            "SELECT canonical_path, kind FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path LIKE ?
               AND kind IN ('initiative', 'cycle') AND archived = 0
             ORDER BY canonical_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(format!("{}/%", action.project_path)),
            ],
        )
        .await?;
    let mut initiatives = Vec::new();
    let mut cycles = Vec::new();
    while let Some(row) = rows.next().await? {
        let path = row.get::<String>(0)?;
        match row.get::<String>(1)?.as_str() {
            "initiative" => initiatives.push(path),
            "cycle" => cycles.push(path),
            _ => return Err(corrupt("entity query returned an unsupported kind")),
        }
    }
    for initiative in initiatives {
        ledger.declare_initiative(&initiative, 1).map_err(corrupt)?;
    }
    for (index, cycle) in cycles.into_iter().enumerate() {
        let ordinal = u32::try_from(index + 1).map_err(|_| corrupt("cycle ordinal overflow"))?;
        ledger.declare_cycle(&cycle, 1, ordinal).map_err(corrupt)?;
    }
    Ok(())
}

async fn snapshot_revisions(
    connection: &Connection,
    snapshot_id: &str,
) -> Result<BTreeMap<HierarchyPath, String>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_path, revision_id FROM coordination_snapshot_revisions
             WHERE snapshot_id = ? ORDER BY entity_path",
            vec![Value::Text(snapshot_id.to_owned())],
        )
        .await?;
    let mut revisions = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        let path = HierarchyPath::parse(&row.get::<String>(0)?)?;
        if revisions.insert(path, row.get::<String>(1)?).is_some() {
            return Err(corrupt("planning snapshot repeats an entity path"));
        }
    }
    if revisions.is_empty() {
        return Err(corrupt("accepted planning snapshot has no revisions"));
    }
    Ok(revisions)
}

fn ancestor_of_kind(mut path: HierarchyPath, kind: EntityKind) -> Option<HierarchyPath> {
    loop {
        if path.kind() == kind {
            return Some(path);
        }
        path = path.parent()?;
    }
}

async fn sync_planning_hierarchy(
    connection: &Connection,
    ledger: &mut ClosureLedger,
    project_path: &str,
    prior_snapshot_id: &str,
    candidate_snapshot_id: &str,
) -> Result<(), LifecycleError> {
    let prior = snapshot_revisions(connection, prior_snapshot_id).await?;
    let candidate = snapshot_revisions(connection, candidate_snapshot_id).await?;
    let mut changed_initiatives = BTreeSet::new();
    for path in prior.keys().chain(candidate.keys()) {
        if prior.get(path) != candidate.get(path)
            && let Some(initiative) = ancestor_of_kind(path.clone(), EntityKind::Initiative)
        {
            changed_initiatives.insert(initiative.to_string());
        }
    }

    let candidate_initiatives = candidate
        .keys()
        .filter_map(|path| ancestor_of_kind(path.clone(), EntityKind::Initiative))
        .map(|path| path.to_string())
        .collect::<BTreeSet<_>>();
    for initiative in &candidate_initiatives {
        if !initiative.starts_with(&format!("{project_path}/")) {
            return Err(corrupt(
                "accepted planning contains a cross-project initiative",
            ));
        }
        if ledger.initiative_exists(initiative).map_err(corrupt)? {
            if changed_initiatives.contains(initiative) {
                let from = ledger.initiative_generation(initiative).map_err(corrupt)?;
                let to = from
                    .checked_add(1)
                    .ok_or_else(|| corrupt("initiative generation overflow"))?;
                ledger
                    .revise_initiative(initiative, from, to)
                    .map_err(corrupt)?;
            }
        } else {
            ledger.declare_initiative(initiative, 1).map_err(corrupt)?;
        }
    }

    let candidate_cycles = candidate
        .keys()
        .filter_map(|path| ancestor_of_kind(path.clone(), EntityKind::Cycle))
        .map(|path| path.to_string())
        .collect::<BTreeSet<_>>();
    for cycle in candidate_cycles {
        if ledger.cycle_exists(&cycle).map_err(corrupt)? {
            continue;
        }
        let initiative = ancestor_of_kind(HierarchyPath::parse(&cycle)?, EntityKind::Initiative)
            .ok_or_else(|| corrupt("cycle has no initiative ancestor"))?
            .to_string();
        let ordinal = ledger.next_cycle_ordinal(&initiative).map_err(corrupt)?;
        ledger.declare_cycle(&cycle, 1, ordinal).map_err(corrupt)?;
    }
    Ok(())
}

pub(super) async fn record_planning_acceptance(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    review: &PlanningReviewReceiptView,
) -> Result<(), LifecycleError> {
    let mut ledger = read_ledger(connection, workspace_id).await?;
    let before = ledger.events().len();
    ensure_bootstrap(connection, workspace_id, action, frozen, &mut ledger).await?;
    let reference = AcceptedPlanningReference {
        project_path: action.project_path.to_string(),
        project_generation: 1,
        snapshot_id: action
            .planning_snapshot_id
            .as_ref()
            .ok_or_else(|| corrupt("accepted planning has no snapshot id"))?
            .as_str()
            .to_owned(),
        snapshot_digest: action
            .planning_snapshot_digest
            .as_ref()
            .ok_or_else(|| corrupt("accepted planning has no snapshot digest"))?
            .as_str()
            .to_owned(),
        review_receipt_id: review.evidence_id.clone(),
        review_receipt_digest: digest("pisct:closure:planning-review-receipt:v1", review)?,
    };
    let current = ledger
        .accepted_planning(&action.project_path.to_string())
        .map_err(corrupt)?
        .cloned();
    if let Some(current) = current {
        if current == reference {
            return Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await;
        }
        ledger
            .invalidate_for_source_change(
                &action.project_path.to_string(),
                vec!["plans".to_owned()],
            )
            .map_err(corrupt)?;
        Box::pin(sync_planning_hierarchy(
            connection,
            &mut ledger,
            &action.project_path.to_string(),
            &current.snapshot_id,
            &reference.snapshot_id,
        ))
        .await?;
    }
    ledger.accept_planning(reference).map_err(corrupt)?;
    Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await
}

pub(super) async fn record_boundary_acceptance(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    decision: &ReviewDecisionFact,
) -> Result<(), LifecycleError> {
    if !matches!(
        action.stage,
        LifecycleStage::HolisticCycleReview
            | LifecycleStage::InitiativeReview
            | LifecycleStage::ProjectReview
    ) {
        return Ok(());
    }
    let mut ledger = read_ledger(connection, workspace_id).await?;
    let before = ledger.events().len();
    ensure_bootstrap(connection, workspace_id, action, frozen, &mut ledger).await?;
    if ledger
        .correctness(&action.target_path.to_string())
        .map_err(corrupt)?
        .is_some_and(|receipt| receipt.receipt_id == decision.receipt_id)
    {
        return Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await;
    }
    let basis = ledger
        .project_basis(&action.project_path.to_string())
        .map_err(corrupt)?
        .clone();
    let target = action.target_path.to_string();
    let generation = match action.target_path.kind() {
        EntityKind::Cycle => ledger.cycle_generation(&target),
        EntityKind::Initiative => ledger.initiative_generation(&target),
        EntityKind::Project => ledger.project_generation(&target),
        _ => return Err(corrupt("correctness target has no closure generation")),
    }
    .map_err(corrupt)?;
    ledger
        .accept_correctness(&decision.receipt_id, &target, generation, basis)
        .map_err(corrupt)?;
    Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await
}

pub(super) async fn invalidate_for_source_change(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    changed_paths: Vec<String>,
) -> Result<(), LifecycleError> {
    let mut ledger = read_ledger(connection, workspace_id).await?;
    let before = ledger.events().len();
    ledger
        .invalidate_for_source_change(&project_path.to_string(), changed_paths)
        .map_err(corrupt)?;
    Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await
}

pub(super) async fn record_simple_acceptance(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    sprawl: Option<&LiveSprawlSubmission>,
    cleanup: Option<&LiveCycleCleanupSubmission>,
) -> Result<Option<CycleCleanupOutcome>, LifecycleError> {
    if !matches!(
        action.stage,
        LifecycleStage::CyclePublication
            | LifecycleStage::CycleCleanup
            | LifecycleStage::SprawlReview
            | LifecycleStage::ProjectFinalization
    ) {
        return Ok(None);
    }
    let mut ledger = read_ledger(connection, workspace_id).await?;
    let before = ledger.events().len();
    ensure_bootstrap(connection, workspace_id, action, frozen, &mut ledger).await?;
    let project = action.project_path.to_string();
    let cleanup_outcome = match action.stage {
        LifecycleStage::CyclePublication => {
            let cycle = action.target_path.to_string();
            let cycle_generation = ledger.cycle_generation(&cycle).map_err(corrupt)?;
            let correctness = ledger
                .correctness(&cycle)
                .map_err(corrupt)?
                .cloned()
                .ok_or_else(|| corrupt("cycle publication has no typed correctness receipt"))?;
            let (publication_id, remote_readback_sha) =
                publication_authority(connection, action).await?;
            ledger
                .publish_cycle(
                    &publication_id,
                    &cycle,
                    cycle_generation,
                    &correctness.receipt_id,
                    &correctness.receipt_digest,
                    &remote_readback_sha,
                )
                .map_err(corrupt)?;
            None
        }
        LifecycleStage::CycleCleanup => {
            let cycle = action.target_path.to_string();
            let cycle_generation = ledger.cycle_generation(&cycle).map_err(corrupt)?;
            let publication = ledger
                .cycle_publication(&cycle)
                .map_err(corrupt)?
                .cloned()
                .ok_or_else(|| corrupt("cycle cleanup has no typed publication receipt"))?;
            let cleanup = cleanup.ok_or_else(|| {
                corrupt("cycle cleanup requires typed process, root, and publication evidence")
            })?;
            let submission =
                live_cleanup_submission(action, frozen, &publication, cycle_generation, cleanup)?;
            let outcome = ledger.submit_cycle_cleanup(submission).map_err(corrupt)?;
            let outcome_matches = matches!(
                (&cleanup.input.result, &outcome),
                (
                    CycleCleanupResultInput::Accepted,
                    CycleCleanupOutcome::Accepted(_)
                ) | (
                    CycleCleanupResultInput::Blocked,
                    CycleCleanupOutcome::Blocked(_)
                )
            );
            if !outcome_matches {
                return Err(corrupt(
                    "cleanup result conflicts with its concrete evidence",
                ));
            }
            Some(outcome)
        }
        LifecycleStage::SprawlReview => {
            let initiative = action.target_path.to_string();
            let initiative_generation =
                ledger.initiative_generation(&initiative).map_err(corrupt)?;
            let correctness = ledger
                .correctness(&initiative)
                .map_err(corrupt)?
                .cloned()
                .ok_or_else(|| corrupt("sprawl review has no initiative correctness receipt"))?;
            let basis = ledger.project_basis(&project).map_err(corrupt)?.clone();
            let sprawl = sprawl.cloned().unwrap_or(LiveSprawlSubmission {
                verdict: SprawlVerdict::Clean,
                normalized_result: br#"{"verdict":"clean"}"#.to_vec(),
            });
            ledger
                .submit_sprawl(SprawlSubmission {
                    result_id: action.action_id.clone(),
                    initiative_path: initiative,
                    initiative_generation,
                    action_generation: action.generation,
                    context_digest: frozen.context_digest.as_str().to_owned(),
                    verdict: sprawl.verdict,
                    normalized_result: sprawl.normalized_result,
                    correctness_receipt_id: correctness.receipt_id,
                    correctness_receipt_digest: correctness.receipt_digest,
                    basis,
                })
                .map_err(corrupt)?;
            None
        }
        LifecycleStage::ProjectFinalization => {
            let span = finalization_span(connection, action, frozen).await?;
            let authorized_version_paths = version_paths(frozen)?;
            let unauthorized = span
                .changed_paths
                .iter()
                .find(|path| !authorized_version_paths.contains(path));
            if let Some(path) = unauthorized {
                return Err(corrupt(format!(
                    "project finalization changed unauthorized path '{path}'"
                )));
            }
            let (version_source, prior_version, result_version) =
                finalization_versions(&span).await?;
            let classification =
                classify_version_transition(&prior_version, &result_version).map_err(corrupt)?;
            let basis = ledger.project_basis(&project).map_err(corrupt)?.clone();
            let project_generation = ledger.project_generation(&project).map_err(corrupt)?;
            ledger
                .finalize_project(ProjectFinalizationSubmission {
                    finalization_id: action.action_id.clone(),
                    decision_id: format!("{}:version", action.action_id),
                    project_path: project,
                    project_generation,
                    classification,
                    prior_version,
                    result_version,
                    authorized_version_paths,
                    changed_paths: span.changed_paths,
                    git_span_id: span.span_id,
                    finalization_evidence: FinalizationEvidence::from_basis(&basis),
                    version_source,
                    basis,
                })
                .map_err(corrupt)?;
            None
        }
        _ => unreachable!(),
    };
    Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await?;
    Ok(cleanup_outcome)
}

pub(super) async fn recover_cycle_cleanup(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    returned: &ActionRecord,
    retry: &ActionRecord,
) -> Result<(), LifecycleError> {
    if returned.stage != LifecycleStage::CycleCleanup
        || retry.stage != LifecycleStage::CycleCleanup
        || returned.target_path != retry.target_path
        || returned.generation.checked_add(1) != Some(retry.generation)
    {
        return Err(corrupt(
            "cleanup recovery does not bind one fresh action generation",
        ));
    }
    let mut ledger = read_ledger(connection, workspace_id).await?;
    let before = ledger.events().len();
    let generation = ledger
        .recover_cycle_cleanup(&returned.target_path.to_string())
        .map_err(corrupt)?;
    if generation != retry.generation {
        return Err(corrupt(
            "cleanup recovery generation differs from lifecycle action generation",
        ));
    }
    Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await
}

pub(super) async fn bind_planning_resolution(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    link_id: String,
    planning: AcceptedPlanningReference,
    source_evidence_id: String,
    source_evidence_digest: String,
    targets: Vec<ResolutionTarget>,
) -> Result<PlanningResolutionLink, LifecycleError> {
    let mut ledger = read_ledger(connection, workspace_id).await?;
    let before = ledger.events().len();
    let link = ledger
        .bind_planning_resolution(PlanningResolutionSubmission {
            link_id,
            source_evidence_id,
            source_evidence_digest,
            planning,
            targets,
        })
        .map_err(corrupt)?;
    Box::pin(persist_delta(connection, workspace_id, &ledger, before)).await?;
    Ok(link)
}

async fn publication_authority(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<(String, String), LifecycleError> {
    let assignment = action
        .assignment_id
        .as_ref()
        .ok_or_else(|| corrupt("cycle publication has no assignment"))?;
    let mut rows = connection
        .sql_query(
            "SELECT operation.operation_id, attestation.expected_head
             FROM coordination_git_operations AS operation
             JOIN coordination_publication_attestations AS attestation
               ON attestation.operation_id = operation.operation_id
             WHERE operation.assignment_id = ? AND operation.operation_kind = 'publication'
               AND operation.state = 'recorded' AND attestation.state = 'consumed'
             ORDER BY operation.operation_id LIMIT 2",
            vec![Value::Text(assignment.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| corrupt("cycle publication has no consumed attestation"))?;
    let result = (row.get::<String>(0)?, row.get::<String>(1)?);
    if rows.next().await?.is_some() {
        return Err(corrupt("cycle publication has ambiguous attestations"));
    }
    Ok(result)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FinalizationSpanEvidence {
    span_id: String,
    worktree_root: String,
    prior_commit: String,
    prior_tree: String,
    result_commit: String,
    result_tree: String,
    changed_paths: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFinalizationCommitEvidence {
    subject: String,
    changes: Vec<DerivedPathChange>,
}

async fn finalization_span(
    connection: &Connection,
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
) -> Result<FinalizationSpanEvidence, LifecycleError> {
    let assignment = action
        .assignment_id
        .as_ref()
        .ok_or_else(|| corrupt("project finalization has no assignment"))?;
    let span = read_finalization_span(
        connection,
        "WHERE span.assignment_id = ?",
        assignment.to_string(),
    )
    .await?;
    if span.prior_commit != frozen.repository_basis.base_commit
        || span.prior_tree != frozen.repository_basis.base_tree
        || span.worktree_root != frozen.repository_basis.worktree_root
    {
        return Err(corrupt(
            "project finalization Git span does not match its frozen assignment basis",
        ));
    }
    Ok(span)
}

async fn finalization_span_by_id(
    connection: &Connection,
    span_id: &str,
) -> Result<FinalizationSpanEvidence, LifecycleError> {
    read_finalization_span(connection, "WHERE span.git_span_id = ?", span_id.to_owned()).await
}

async fn read_finalization_span(
    connection: &Connection,
    selector: &'static str,
    value: String,
) -> Result<FinalizationSpanEvidence, LifecycleError> {
    let query = format!(
        "SELECT span.git_span_id, span.head_commit, basis.base_commit, basis.base_tree,
                worktree.canonical_root, span_commit.ordinal, span_commit.commit_id,
                span_commit.tree_id, span_commit.parents_json, span_commit.changed_paths_json
         FROM coordination_git_spans AS span
         JOIN coordination_git_bases AS basis ON basis.git_basis_id = span.git_basis_id
         JOIN coordination_git_worktrees AS worktree ON worktree.worktree_id = basis.worktree_id
         JOIN coordination_git_span_commits AS span_commit
           ON span_commit.git_span_id = span.git_span_id
         {selector} ORDER BY span.git_span_id, span_commit.ordinal"
    );
    let mut rows = connection
        .sql_query(&query, vec![Value::Text(value)])
        .await?;
    let mut span_id = None;
    let mut head_commit = None;
    let mut prior_commit = None;
    let mut prior_tree = None;
    let mut worktree_root = None;
    let mut result_commit = None;
    let mut expected_ordinal = 1_i64;
    let mut expected_parent = None;
    let mut recorded_commits = Vec::new();
    while let Some(row) = rows.next().await? {
        let observed = row.get::<String>(0)?;
        if span_id.as_ref().is_some_and(|current| current != &observed) {
            return Err(corrupt("project finalization has ambiguous Git spans"));
        }
        span_id = Some(observed);
        let observed_head = row.get::<String>(1)?;
        let observed_prior = row.get::<String>(2)?;
        let observed_prior_tree = row.get::<String>(3)?;
        let observed_worktree = row.get::<String>(4)?;
        if head_commit
            .as_ref()
            .is_some_and(|current| current != &observed_head)
            || prior_commit
                .as_ref()
                .is_some_and(|current| current != &observed_prior)
            || prior_tree
                .as_ref()
                .is_some_and(|current| current != &observed_prior_tree)
            || worktree_root
                .as_ref()
                .is_some_and(|current| current != &observed_worktree)
        {
            return Err(corrupt(
                "project finalization has ambiguous Git-span authority",
            ));
        }
        head_commit = Some(observed_head);
        prior_commit = Some(observed_prior.clone());
        prior_tree = Some(observed_prior_tree);
        worktree_root = Some(observed_worktree);
        let ordinal = row.get::<i64>(5)?;
        if ordinal != expected_ordinal {
            return Err(corrupt(
                "project finalization Git span has non-contiguous commits",
            ));
        }
        expected_ordinal = expected_ordinal
            .checked_add(1)
            .ok_or_else(|| corrupt("project finalization Git span ordinal overflow"))?;
        let commit = row.get::<String>(6)?;
        let tree = row.get::<String>(7)?;
        let parents = serde_json::from_str::<Vec<GitObjectId>>(&row.get::<String>(8)?)
            .map_err(|error| corrupt(format!("Git span parents are invalid: {error}")))?;
        let required_parent = expected_parent.as_ref().unwrap_or(&observed_prior);
        if parents.first().map(GitObjectId::as_str) != Some(required_parent.as_str()) {
            return Err(corrupt(
                "project finalization Git span has the wrong predecessor parent",
            ));
        }
        expected_parent = Some(commit.clone());
        result_commit = Some(commit.clone());
        let evidence =
            serde_json::from_str::<StoredFinalizationCommitEvidence>(&row.get::<String>(9)?)
                .map_err(|error| corrupt(format!("Git span payload is invalid: {error}")))?;
        recorded_commits.push(DerivedCommit::from_parts(
            GitObjectId::parse(commit).map_err(corrupt)?,
            GitObjectId::parse(tree).map_err(corrupt)?,
            parents,
            evidence.subject,
            evidence.changes,
        ));
    }
    let result_commit =
        result_commit.ok_or_else(|| corrupt("project finalization has no Git span"))?;
    let head_commit = head_commit.ok_or_else(|| corrupt("project finalization has no Git head"))?;
    if result_commit != head_commit {
        return Err(corrupt(
            "project finalization Git span head differs from its final commit",
        ));
    }
    let span_id = span_id.ok_or_else(|| corrupt("project finalization has no Git span"))?;
    let worktree_root = worktree_root
        .ok_or_else(|| corrupt("project finalization has no Git worktree authority"))?;
    let prior_commit =
        prior_commit.ok_or_else(|| corrupt("project finalization has no Git predecessor"))?;
    let prior_tree =
        prior_tree.ok_or_else(|| corrupt("project finalization has no predecessor tree"))?;
    let actual_commits = validate_immutable_span(
        PathBuf::from(&worktree_root),
        GitObjectId::parse(prior_commit.clone()).map_err(corrupt)?,
        GitObjectId::parse(prior_tree.clone()).map_err(corrupt)?,
        GitObjectId::parse(head_commit).map_err(corrupt)?,
        recorded_commits,
    )
    .await
    .map_err(corrupt)?;
    let mut paths = BTreeSet::new();
    for commit in &actual_commits {
        paths.extend(
            commit
                .changes()
                .iter()
                .map(|change| change.path().as_str().to_owned()),
        );
    }
    let result_tree = actual_commits
        .last()
        .ok_or_else(|| corrupt("project finalization has no Git span"))?
        .tree_id()
        .as_str()
        .to_owned();
    Ok(FinalizationSpanEvidence {
        span_id,
        worktree_root,
        prior_commit,
        prior_tree,
        result_commit,
        result_tree,
        changed_paths: paths.into_iter().collect(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VersionAtCommit {
    version: String,
    blob: String,
    content_digest: String,
}

async fn finalization_versions(
    span: &FinalizationSpanEvidence,
) -> Result<(FinalizationVersionSource, String, String), LifecycleError> {
    let span = span.clone();
    tokio::task::spawn_blocking(move || finalization_versions_blocking(&span))
        .await
        .map_err(|error| corrupt(format!("version-source Git read failed: {error}")))?
}

fn finalization_versions_blocking(
    span: &FinalizationSpanEvidence,
) -> Result<(FinalizationVersionSource, String, String), LifecycleError> {
    let repository = gix::open_opts(
        PathBuf::from(&span.worktree_root),
        gix::open::Options::isolated()
            .strict_config(true)
            .bail_if_untrusted(true),
    )
    .map_err(|error| corrupt(format!("cannot open finalization Git repository: {error}")))?;
    let prior = version_at_commit(&repository, &span.prior_commit, &span.prior_tree)?;
    let result = version_at_commit(&repository, &span.result_commit, &span.result_tree)?;
    let source = FinalizationVersionSource {
        path: "Cargo.toml".into(),
        prior_commit: span.prior_commit.clone(),
        prior_tree: span.prior_tree.clone(),
        prior_blob: prior.blob,
        prior_content_digest: prior.content_digest,
        result_commit: span.result_commit.clone(),
        result_tree: span.result_tree.clone(),
        result_blob: result.blob,
        result_content_digest: result.content_digest,
    };
    Ok((source, prior.version, result.version))
}

fn version_at_commit(
    repository: &gix::Repository,
    commit: &str,
    expected_tree: &str,
) -> Result<VersionAtCommit, LifecycleError> {
    let object_id = gix::ObjectId::from_hex(commit.as_bytes())
        .map_err(|error| corrupt(format!("finalization commit identity is invalid: {error}")))?;
    let commit = repository
        .find_commit(object_id)
        .map_err(|error| corrupt(format!("finalization commit is unavailable: {error}")))?;
    let tree = commit
        .tree()
        .map_err(|error| corrupt(format!("finalization tree is unavailable: {error}")))?;
    if tree.id().to_string() != expected_tree {
        return Err(corrupt(
            "finalization commit does not match its recorded tree",
        ));
    }
    let entry = tree
        .lookup_entry_by_path("Cargo.toml")
        .map_err(|error| corrupt(format!("cannot inspect version source: {error}")))?
        .ok_or_else(|| corrupt("finalization version source is missing"))?;
    if !entry.mode().is_blob() {
        return Err(corrupt(
            "finalization version source is not a regular Git blob",
        ));
    }
    let blob_id = entry.object_id().to_string();
    let blob = entry
        .object()
        .map_err(|error| corrupt(format!("cannot read version-source blob: {error}")))?
        .try_into_blob()
        .map_err(|_| corrupt("finalization version source is not a Git blob"))?;
    Ok(VersionAtCommit {
        version: package_version_from_manifest(&blob.data)?,
        blob: blob_id,
        content_digest: sha256::digest_hex(&blob.data),
    })
}

fn package_version_from_manifest(bytes: &[u8]) -> Result<String, LifecycleError> {
    let manifest = std::str::from_utf8(bytes)
        .map_err(|_| corrupt("finalization version source is not UTF-8"))?;
    let mut in_package = false;
    let mut package_seen = false;
    let mut version = None;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if line == "[package]" {
                if package_seen {
                    return Err(corrupt("finalization version source is ambiguous"));
                }
                package_seen = true;
                in_package = true;
            } else {
                in_package = false;
            }
            continue;
        }
        if !in_package || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, authored)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "version" {
            continue;
        }
        if version.is_some() {
            return Err(corrupt("finalization version source is ambiguous"));
        }
        let authored = authored.trim();
        let Some(rest) = authored.strip_prefix('"') else {
            return Err(corrupt("finalization package version is malformed"));
        };
        let Some(end) = rest.find('"') else {
            return Err(corrupt("finalization package version is malformed"));
        };
        let trailing = rest[end + 1..].trim();
        if !trailing.is_empty() && !trailing.starts_with('#') {
            return Err(corrupt("finalization package version is malformed"));
        }
        let parsed = &rest[..end];
        classify_version_transition(parsed, parsed).map_err(corrupt)?;
        version = Some(parsed.to_owned());
    }
    if !package_seen {
        return Err(corrupt("finalization version source has no package table"));
    }
    version.ok_or_else(|| corrupt("finalization version source has no semantic package version"))
}

async fn persist_delta(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    ledger: &ClosureLedger,
    before: usize,
) -> Result<(), LifecycleError> {
    for event in &ledger.events()[before..] {
        let payload = serde_json::to_string(event).map_err(LifecycleError::Serialize)?;
        let command_digest = sha256::digest_hex(payload.as_bytes());
        let command_id = digest(
            "pisct:closure:command:v1",
            &(workspace_id.to_string(), &command_digest),
        )?;
        let event_id = digest(
            "pisct:closure:event:v1",
            &(
                workspace_id.to_string(),
                ledger_sequence(event),
                &command_digest,
            ),
        )?;
        let sequence = next_global_sequence(connection).await?;
        connection
            .sql_execute(
                "INSERT INTO coordination_closure_events (
                    sequence, event_id, workspace_id, project_path, command_id,
                    command_digest, kind, payload_json
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    i64_value(sequence)?,
                    Value::Text(event_id),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(event_project(event)?),
                    Value::Text(command_id),
                    Value::Text(command_digest),
                    Value::Text(event_kind(event).to_owned()),
                    Value::Text(payload),
                ],
            )
            .await?;
    }
    Box::pin(rebuild_workspace_projection(connection, workspace_id)).await
}

async fn next_global_sequence(connection: &Connection) -> Result<u64, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT COALESCE(MAX(sequence), 0) + 1 FROM coordination_closure_events",
            Vec::<Value>::new(),
        )
        .await?;
    let value = rows
        .next()
        .await?
        .ok_or_else(|| corrupt("closure sequence query returned no row"))?
        .get::<i64>(0)?;
    u64::try_from(value).map_err(|_| corrupt("closure sequence is negative"))
}

fn ledger_sequence(event: &ClosureEvent) -> u64 {
    match event {
        ClosureEvent::CorrectnessAccepted(value) => value.recorded_sequence,
        ClosureEvent::CyclePublished(value) => value.recorded_sequence,
        ClosureEvent::CycleCleanupBlocked(value) => value.recorded_sequence,
        ClosureEvent::CycleCleanupAccepted(value) => value.recorded_sequence,
        ClosureEvent::SprawlRecorded(value) => value.recorded_sequence,
        ClosureEvent::ResolutionBound(value) => value.recorded_sequence,
        ClosureEvent::ProjectFinalized(value) => value.recorded_sequence,
        ClosureEvent::WorkerGitSpanRecorded(value) => value.recorded_sequence,
        _ => 0,
    }
}

fn event_kind(event: &ClosureEvent) -> &'static str {
    match event {
        ClosureEvent::ProjectDeclared { .. } => "project_declared",
        ClosureEvent::InitiativeDeclared { .. } => "initiative_declared",
        ClosureEvent::InitiativeRevised { .. } => "initiative_revised",
        ClosureEvent::PlanningAccepted(_) => "planning_accepted",
        ClosureEvent::CycleDeclared { .. } => "cycle_declared",
        ClosureEvent::CorrectnessAccepted(_) => "correctness_accepted",
        ClosureEvent::CyclePublished(_) => "cycle_published",
        ClosureEvent::CycleCleanupBlocked(_) => "cycle_cleanup_blocked",
        ClosureEvent::CycleCleanupReset { .. } => "cycle_cleanup_reset",
        ClosureEvent::CycleCleanupAccepted(_) => "cycle_cleanup_accepted",
        ClosureEvent::SprawlRecorded(_) => "sprawl_recorded",
        ClosureEvent::ResolutionBound(_) => "resolution_bound",
        ClosureEvent::ProjectFinalized(_) => "project_finalized",
        ClosureEvent::WorkerGitSpanRecorded(_) => "worker_git_span_recorded",
        ClosureEvent::EvidenceInvalidated { .. } => "evidence_invalidated",
    }
}

fn event_project(event: &ClosureEvent) -> Result<String, LifecycleError> {
    let path = match event {
        ClosureEvent::ProjectDeclared { path, .. } => path,
        ClosureEvent::PlanningAccepted(value) => &value.project_path,
        ClosureEvent::InitiativeDeclared { path, .. }
        | ClosureEvent::InitiativeRevised { path, .. }
        | ClosureEvent::CycleDeclared { path, .. } => path,
        ClosureEvent::CorrectnessAccepted(value) => &value.path,
        ClosureEvent::CyclePublished(value) => &value.cycle_path,
        ClosureEvent::CycleCleanupBlocked(value) => &value.cycle_path,
        ClosureEvent::CycleCleanupReset { cycle_path, .. } => cycle_path,
        ClosureEvent::CycleCleanupAccepted(value) => &value.cycle_path,
        ClosureEvent::SprawlRecorded(value) => &value.initiative_path,
        ClosureEvent::ResolutionBound(value) => &value.source_initiative_path,
        ClosureEvent::ProjectFinalized(value) => &value.project_path,
        ClosureEvent::WorkerGitSpanRecorded(value) => &value.path,
        ClosureEvent::EvidenceInvalidated { project_path, .. } => project_path,
    };
    Ok(path
        .split('/')
        .next()
        .ok_or_else(|| corrupt("closure event has no project path"))?
        .to_owned())
}

async fn rebuild_workspace_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), LifecycleError> {
    let workspace = Value::Text(workspace_id.to_string());
    connection
        .sql_execute(
            "DELETE FROM coordination_planning_resolution_targets WHERE link_id IN (
                SELECT link_id FROM coordination_planning_resolution_links WHERE workspace_id = ?
             )",
            vec![workspace.clone()],
        )
        .await?;
    for table in [
        "coordination_project_finalization_receipts",
        "coordination_version_decisions",
        "coordination_planning_resolution_links",
        "coordination_sprawl_results",
        "coordination_cycle_cleanup_receipts",
        "coordination_cycle_cleanup_attempts",
        "coordination_cycle_publication_receipts",
    ] {
        connection
            .sql_execute(
                &format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![workspace.clone()],
            )
            .await?;
    }
    let ledger = read_ledger(connection, workspace_id).await?;
    for event in ledger.events() {
        Box::pin(apply_projection_event(connection, workspace_id, event)).await?;
    }
    Ok(())
}

async fn apply_projection_event(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: &ClosureEvent,
) -> Result<(), LifecycleError> {
    let workspace = Value::Text(workspace_id.to_string());
    match event {
        ClosureEvent::CyclePublished(value) => {
            connection
                .sql_execute(
                    "INSERT INTO coordination_cycle_publication_receipts (
                    publication_id, workspace_id, cycle_path, cycle_generation,
                    correctness_receipt_id, correctness_receipt_digest, remote_readback_sha,
                    publication_digest, current, recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
                    vec![
                        Value::Text(value.publication_id.clone()),
                        workspace,
                        Value::Text(value.cycle_path.clone()),
                        i64_value(value.cycle_generation)?,
                        Value::Text(value.correctness_receipt_id.clone()),
                        Value::Text(value.correctness_receipt_digest.clone()),
                        Value::Text(value.remote_readback_sha.clone()),
                        Value::Text(value.publication_digest.clone()),
                        i64_value(value.recorded_sequence)?,
                    ],
                )
                .await?;
        }
        ClosureEvent::CycleCleanupBlocked(value) => {
            let result_json = serde_json::to_string(value).map_err(LifecycleError::Serialize)?;
            connection
                .sql_execute(
                    "INSERT INTO coordination_cycle_cleanup_attempts (
                    attempt_id, workspace_id, cycle_path, cycle_generation, action_generation,
                    publication_id, outcome, request_digest, attempt_digest, result_json,
                    recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, 'blocked', ?, ?, ?, ?)",
                    vec![
                        Value::Text(value.attempt_id.clone()),
                        workspace,
                        Value::Text(value.cycle_path.clone()),
                        i64_value(value.cycle_generation)?,
                        i64_value(value.action_generation)?,
                        Value::Text(value.publication_id.clone()),
                        Value::Text(value.request_digest.clone()),
                        Value::Text(value.attempt_digest.clone()),
                        Value::Text(result_json),
                        i64_value(value.recorded_sequence)?,
                    ],
                )
                .await?;
        }
        ClosureEvent::CycleCleanupAccepted(value) => {
            let result_json = serde_json::to_string(value).map_err(LifecycleError::Serialize)?;
            connection
                .sql_execute(
                    "INSERT INTO coordination_cycle_cleanup_attempts (
                    attempt_id, workspace_id, cycle_path, cycle_generation, action_generation,
                    publication_id, outcome, request_digest, attempt_digest, result_json,
                    recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, 'accepted', ?, ?, ?, ?)",
                    vec![
                        Value::Text(value.cleanup_id.clone()),
                        workspace.clone(),
                        Value::Text(value.cycle_path.clone()),
                        i64_value(value.cycle_generation)?,
                        i64_value(value.action_generation)?,
                        Value::Text(value.publication_id.clone()),
                        Value::Text(digest("pisct:closure:cleanup-request:v1", value)?),
                        Value::Text(value.cleanup_digest.clone()),
                        Value::Text(result_json),
                        i64_value(value.recorded_sequence)?,
                    ],
                )
                .await?;
            connection
                .sql_execute(
                    "INSERT INTO coordination_cycle_cleanup_receipts (
                    cleanup_id, workspace_id, cycle_path, cycle_generation, action_generation,
                    publication_id, publication_digest, remote_readback_sha,
                    authority_roots_digest, process_audit_digest, root_results_json,
                    context_digest, cleanup_digest, current, recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
                    vec![
                        Value::Text(value.cleanup_id.clone()),
                        workspace,
                        Value::Text(value.cycle_path.clone()),
                        i64_value(value.cycle_generation)?,
                        i64_value(value.action_generation)?,
                        Value::Text(value.publication_id.clone()),
                        Value::Text(value.publication_digest.clone()),
                        Value::Text(value.remote_readback_sha.clone()),
                        Value::Text(value.authority_roots_digest.clone()),
                        Value::Text(value.process_audit_digest.clone()),
                        Value::Text(
                            serde_json::to_string(&value.roots)
                                .map_err(LifecycleError::Serialize)?,
                        ),
                        Value::Text(value.context_digest.clone()),
                        Value::Text(value.cleanup_digest.clone()),
                        i64_value(value.recorded_sequence)?,
                    ],
                )
                .await?;
        }
        ClosureEvent::SprawlRecorded(value) => {
            let basis = &value.basis;
            connection
                .sql_execute(
                    "INSERT INTO coordination_sprawl_results (
                    result_id, workspace_id, initiative_path, initiative_generation, action_id,
                    action_generation, verdict, normalized_result, result_digest,
                    correctness_receipt_id, correctness_receipt_digest,
                    repository_basis_digest, planning_basis_digest, workflow_basis_digest,
                    checks_basis_digest, constraints_basis_digest, context_digest, current,
                    recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
                    vec![
                        Value::Text(value.result_id.clone()),
                        workspace,
                        Value::Text(value.initiative_path.clone()),
                        i64_value(value.initiative_generation)?,
                        Value::Text(value.result_id.clone()),
                        i64_value(value.action_generation)?,
                        Value::Text(
                            match value.verdict {
                                SprawlVerdict::Clean => "clean",
                                SprawlVerdict::Report => "report",
                                SprawlVerdict::ReportWithEscalations => "report_with_escalations",
                                SprawlVerdict::Blocked => "blocked",
                            }
                            .to_owned(),
                        ),
                        Value::Blob(value.normalized_result.clone()),
                        Value::Text(value.result_digest.clone()),
                        Value::Text(value.correctness_receipt_id.clone()),
                        Value::Text(value.correctness_receipt_digest.clone()),
                        Value::Text(basis.repository_digest.clone()),
                        Value::Text(basis.planning_digest.clone()),
                        Value::Text(basis.workflow_digest.clone()),
                        Value::Text(basis.checks_digest.clone()),
                        Value::Text(basis.constraints_digest.clone()),
                        Value::Text(value.context_digest.clone()),
                        i64_value(value.recorded_sequence)?,
                    ],
                )
                .await?;
        }
        ClosureEvent::ResolutionBound(value) => {
            connection.sql_execute(
                "INSERT INTO coordination_planning_resolution_links (
                    link_id, workspace_id, project_path, source_evidence_id, source_evidence_digest,
                    source_initiative_path, source_initiative_generation, planning_project_generation,
                    planning_snapshot_id, planning_snapshot_digest, planning_review_receipt_id,
                    planning_review_receipt_digest, link_digest, current, recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
                vec![
                    Value::Text(value.link_id.clone()), workspace,
                    Value::Text(event_project(event)?), Value::Text(value.source_evidence_id.clone()),
                    Value::Text(value.source_evidence_digest.clone()), Value::Text(value.source_initiative_path.clone()),
                    i64_value(value.source_initiative_generation)?, i64_value(value.planning.project_generation)?,
                    Value::Text(value.planning.snapshot_id.clone()), Value::Text(value.planning.snapshot_digest.clone()),
                    Value::Text(value.planning.review_receipt_id.clone()), Value::Text(value.planning.review_receipt_digest.clone()),
                    Value::Text(value.link_digest.clone()), i64_value(value.recorded_sequence)?,
                ],
            ).await?;
            for (index, target) in value.targets.iter().enumerate() {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_planning_resolution_targets (
                        link_id, target_path, target_generation, target_kind, ordinal
                     ) VALUES (?, ?, ?, ?, ?)",
                        vec![
                            Value::Text(value.link_id.clone()),
                            Value::Text(target.path.clone()),
                            i64_value(target.generation)?,
                            Value::Text(
                                match target.target_kind {
                                    super::closure::ResolutionTargetKind::Changed => "changed",
                                    super::closure::ResolutionTargetKind::New => "new",
                                }
                                .to_owned(),
                            ),
                            i64_value(
                                u64::try_from(index + 1)
                                    .map_err(|_| corrupt("resolution ordinal overflow"))?,
                            )?,
                        ],
                    )
                    .await?;
            }
        }
        ClosureEvent::ProjectFinalized(value) => {
            let decision = &value.version_decision;
            let basis = &decision.basis;
            connection
                .sql_execute(
                    "INSERT INTO coordination_version_decisions (
                    decision_id, workspace_id, project_path, project_generation, classification,
                    prior_version, result_version, included_evidence_json,
                    repository_basis_digest, planning_basis_digest, workflow_basis_digest,
                    checks_basis_digest, constraints_basis_digest, decision_digest, current,
                    recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
                    vec![
                        Value::Text(decision.decision_id.clone()),
                        workspace.clone(),
                        Value::Text(decision.project_path.clone()),
                        i64_value(decision.project_generation)?,
                        Value::Text(
                            match decision.classification {
                                VersionClassification::Major => "major",
                                VersionClassification::Minor => "minor",
                                VersionClassification::Patch => "patch",
                                VersionClassification::None => "none",
                            }
                            .to_owned(),
                        ),
                        Value::Text(decision.prior_version.clone()),
                        Value::Text(decision.result_version.clone()),
                        Value::Text(
                            serde_json::to_string(&decision.included_initiative_evidence)
                                .map_err(LifecycleError::Serialize)?,
                        ),
                        Value::Text(basis.repository_digest.clone()),
                        Value::Text(basis.planning_digest.clone()),
                        Value::Text(basis.workflow_digest.clone()),
                        Value::Text(basis.checks_digest.clone()),
                        Value::Text(basis.constraints_digest.clone()),
                        Value::Text(decision.decision_digest.clone()),
                        i64_value(decision.recorded_sequence)?,
                    ],
                )
                .await?;
            let evidence = &value.finalization_evidence;
            connection
                .sql_execute(
                    "INSERT INTO coordination_project_finalization_receipts (
                    finalization_id, workspace_id, project_path, project_generation, decision_id,
                    git_span_id, version_path, prior_version_commit, prior_version_tree,
                    prior_version_blob, prior_version_content_digest, result_version_commit,
                    result_version_tree, result_version_blob, result_version_content_digest,
                    changed_paths_json, closure_evidence_json,
                    repository_basis_digest, planning_basis_digest, workflow_basis_digest,
                    checks_basis_digest, constraints_basis_digest, version_files_digest,
                    lockfile_digest, plugin_manifest_digest, generated_plan_digest,
                    git_integrity_digest, finalization_digest, current, recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
                    vec![
                        Value::Text(value.finalization_id.clone()),
                        workspace,
                        Value::Text(value.project_path.clone()),
                        i64_value(value.project_generation)?,
                        Value::Text(decision.decision_id.clone()),
                        Value::Text(value.git_span_id.clone()),
                        Value::Text(value.version_source.path.clone()),
                        Value::Text(value.version_source.prior_commit.clone()),
                        Value::Text(value.version_source.prior_tree.clone()),
                        Value::Text(value.version_source.prior_blob.clone()),
                        Value::Text(value.version_source.prior_content_digest.clone()),
                        Value::Text(value.version_source.result_commit.clone()),
                        Value::Text(value.version_source.result_tree.clone()),
                        Value::Text(value.version_source.result_blob.clone()),
                        Value::Text(value.version_source.result_content_digest.clone()),
                        Value::Text(
                            serde_json::to_string(&value.changed_paths)
                                .map_err(LifecycleError::Serialize)?,
                        ),
                        Value::Text(
                            serde_json::to_string(&decision.included_initiative_evidence)
                                .map_err(LifecycleError::Serialize)?,
                        ),
                        Value::Text(basis.repository_digest.clone()),
                        Value::Text(basis.planning_digest.clone()),
                        Value::Text(basis.workflow_digest.clone()),
                        Value::Text(basis.checks_digest.clone()),
                        Value::Text(basis.constraints_digest.clone()),
                        Value::Text(evidence.version_files_digest.clone()),
                        Value::Text(evidence.lockfile_digest.clone()),
                        Value::Text(evidence.plugin_manifest_digest.clone()),
                        Value::Text(evidence.generated_plan_digest.clone()),
                        Value::Text(evidence.git_integrity_digest.clone()),
                        Value::Text(value.finalization_digest.clone()),
                        i64_value(value.recorded_sequence)?,
                    ],
                )
                .await?;
        }
        ClosureEvent::EvidenceInvalidated { .. } => {
            for table in [
                "coordination_cycle_publication_receipts",
                "coordination_cycle_cleanup_receipts",
                "coordination_sprawl_results",
                "coordination_planning_resolution_links",
                "coordination_project_finalization_receipts",
                "coordination_version_decisions",
            ] {
                connection
                    .sql_execute(
                        &format!("UPDATE {table} SET current = 0 WHERE workspace_id = ?"),
                        vec![workspace.clone()],
                    )
                    .await?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) async fn validate_read_only(connection: &Connection) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT DISTINCT workspace_id FROM coordination_closure_events ORDER BY workspace_id",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let workspace = WorkspaceId::parse(row.get::<String>(0)?).map_err(corrupt)?;
        let ledger = read_ledger(connection, &workspace).await?;
        validate_finalization_sources(connection, &ledger).await?;
    }
    Ok(())
}

async fn validate_finalization_sources(
    connection: &Connection,
    ledger: &ClosureLedger,
) -> Result<(), LifecycleError> {
    for event in ledger.events() {
        let ClosureEvent::ProjectFinalized(receipt) = event else {
            continue;
        };
        validate_finalization_source(connection, receipt).await?;
    }
    Ok(())
}

async fn validate_finalization_source(
    connection: &Connection,
    receipt: &ProjectFinalizationReceipt,
) -> Result<(), LifecycleError> {
    let span = finalization_span_by_id(connection, &receipt.git_span_id).await?;
    if span.prior_commit != receipt.version_source.prior_commit
        || span.prior_tree != receipt.version_source.prior_tree
        || span.result_commit != receipt.version_source.result_commit
        || span.result_tree != receipt.version_source.result_tree
        || span.changed_paths != receipt.changed_paths
    {
        return Err(corrupt(
            "project finalization version source differs from its immutable Git span",
        ));
    }
    let (source, prior_version, result_version) = finalization_versions(&span).await?;
    if source != receipt.version_source
        || prior_version != receipt.version_decision.prior_version
        || result_version != receipt.version_decision.result_version
        || classify_version_transition(&prior_version, &result_version).map_err(corrupt)?
            != receipt.version_decision.classification
    {
        return Err(corrupt(
            "project finalization version source does not reproduce its decision",
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn rebuild_all(connection: &Connection) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT DISTINCT workspace_id FROM coordination_closure_events ORDER BY workspace_id",
            Vec::<Value>::new(),
        )
        .await?;
    let mut workspaces = Vec::new();
    while let Some(row) = rows.next().await? {
        workspaces.push(WorkspaceId::parse(row.get::<String>(0)?).map_err(corrupt)?);
    }
    for workspace in workspaces {
        Box::pin(rebuild_workspace_projection(connection, &workspace)).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::package_version_from_manifest;

    #[test]
    fn finalization_version_source_requires_one_exact_semantic_package_version() {
        assert_eq!(
            package_version_from_manifest(
                b"# manifest\n[package]\nname = \"fixture\"\nversion = \"1.5.0\" # release\n",
            )
            .expect("exact package version"),
            "1.5.0"
        );
        for malformed in [
            b"[workspace]\nmembers = []\n".as_slice(),
            b"[package]\nname = \"fixture\"\n".as_slice(),
            b"[package]\nversion = 1.5\n".as_slice(),
            b"[package]\nversion = \"01.5.0\"\n".as_slice(),
            b"[package]\nversion = \"1.5.0\"\nversion = \"1.6.0\"\n".as_slice(),
            b"[package]\nversion = \"1.5.0\"\n[package]\nversion = \"1.6.0\"\n".as_slice(),
        ] {
            assert!(
                package_version_from_manifest(malformed).is_err(),
                "malformed, missing, or ambiguous source must fail closed"
            );
        }
    }
}
