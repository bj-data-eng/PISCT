use std::collections::{BTreeMap, BTreeSet};

use turso::{Connection, Value};

use super::{
    lifecycle::LifecycleError,
    path::HierarchyPath,
    role::{
        ClosureStatusView, CycleCleanupStateInput, CycleCleanupStatusView, EvidenceBasisStatusView,
        PlanningResolutionStateInput, PlanningResolutionStatusView,
        PlanningResolutionTargetKindStatusInput, PlanningResolutionTargetStatusView,
        ProjectFinalizationStatusView, SprawlStatusView, SprawlVerdictStatusInput,
        VersionClassificationStatusInput, VersionDecisionStatusView,
    },
    transaction_boundary::StoreSql as _,
};

const STATUS_ROW_LIMIT: usize = 256;

pub(super) async fn read_current(
    connection: &Connection,
    workspace_id: &str,
    scope: &HierarchyPath,
) -> Result<ClosureStatusView, LifecycleError> {
    let scope_text = scope.to_string();
    let project_path = project_path(scope);
    let (all_sprawl, accepted_sprawl) =
        read_sprawl(connection, workspace_id, &project_path).await?;
    let resolutions =
        read_resolutions(connection, workspace_id, &project_path, &accepted_sprawl).await?;
    let cleanup = read_cleanup(connection, workspace_id, &project_path).await?;
    let finalization = read_finalization(connection, workspace_id, &project_path).await?;

    Ok(ClosureStatusView {
        sprawl: all_sprawl
            .into_iter()
            .filter(|view| related(&scope_text, &view.initiative_path))
            .collect(),
        resolutions: resolutions
            .into_iter()
            .filter(|view| related(&scope_text, &view.source_initiative_path))
            .collect(),
        cleanup: cleanup
            .into_iter()
            .filter(|view| related(&scope_text, &view.cycle_path))
            .collect(),
        finalization,
    })
}

fn project_path(path: &HierarchyPath) -> String {
    path.to_string()
        .split('/')
        .next()
        .expect("canonical hierarchy path has a project component")
        .to_owned()
}

fn related(scope: &str, candidate: &str) -> bool {
    scope == candidate
        || candidate
            .strip_prefix(scope)
            .is_some_and(|suffix| suffix.starts_with('/'))
        || scope
            .strip_prefix(candidate)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn public_u64(value: i64, field: &str) -> Result<u64, LifecycleError> {
    u64::try_from(value)
        .map_err(|_| LifecycleError::Corrupt(format!("closure status {field} is negative")))
}

fn require_bounded<T>(rows: &[T], collection: &str) -> Result<(), LifecycleError> {
    if rows.len() > STATUS_ROW_LIMIT {
        Err(LifecycleError::ObservabilityBound(format!(
            "closure status exceeds the {STATUS_ROW_LIMIT}-{collection} bound"
        )))
    } else {
        Ok(())
    }
}

fn basis(row: &turso::Row, start: usize) -> Result<EvidenceBasisStatusView, turso::Error> {
    Ok(EvidenceBasisStatusView {
        repository_digest: row.get::<String>(start)?,
        planning_digest: row.get::<String>(start + 1)?,
        workflow_digest: row.get::<String>(start + 2)?,
        checks_digest: row.get::<String>(start + 3)?,
        constraints_digest: row.get::<String>(start + 4)?,
    })
}

async fn read_sprawl(
    connection: &Connection,
    workspace_id: &str,
    project_path: &str,
) -> Result<(Vec<SprawlStatusView>, BTreeSet<(String, u64)>), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT result_id, initiative_path, initiative_generation, action_generation,
                    verdict, result_digest, correctness_receipt_id,
                    correctness_receipt_digest, repository_basis_digest,
                    planning_basis_digest, workflow_basis_digest, checks_basis_digest,
                    constraints_basis_digest, context_digest, recorded_sequence
             FROM coordination_sprawl_results
             WHERE workspace_id = ? AND current = 1
               AND (initiative_path = ? OR initiative_path LIKE ?)
             ORDER BY initiative_path, initiative_generation, action_generation
             LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_path.to_owned()),
                Value::Text(format!("{project_path}/%")),
                Value::Integer(i64::try_from(STATUS_ROW_LIMIT + 1).expect("status limit")),
            ],
        )
        .await?;
    let mut views = Vec::new();
    let mut accepted = BTreeSet::new();
    while let Some(row) = rows.next().await? {
        let path = row.get::<String>(1)?;
        HierarchyPath::parse(&path).map_err(|error| {
            LifecycleError::Corrupt(format!("closure status sprawl path is invalid: {error}"))
        })?;
        let generation = public_u64(row.get::<i64>(2)?, "sprawl generation")?;
        let verdict = match row.get::<String>(4)?.as_str() {
            "clean" => SprawlVerdictStatusInput::Clean,
            "report" => SprawlVerdictStatusInput::Report,
            "report_with_escalations" => SprawlVerdictStatusInput::ReportWithEscalations,
            "blocked" => SprawlVerdictStatusInput::Blocked,
            value => {
                return Err(LifecycleError::Corrupt(format!(
                    "closure status has unknown sprawl verdict '{value}'"
                )));
            }
        };
        if matches!(
            verdict,
            SprawlVerdictStatusInput::Clean | SprawlVerdictStatusInput::Report
        ) {
            accepted.insert((path.clone(), generation));
        }
        views.push(SprawlStatusView {
            result_id: row.get::<String>(0)?,
            initiative_path: path,
            initiative_generation: generation,
            action_generation: public_u64(row.get::<i64>(3)?, "sprawl action generation")?,
            verdict,
            result_digest: row.get::<String>(5)?,
            correctness_receipt_id: row.get::<String>(6)?,
            correctness_receipt_digest: row.get::<String>(7)?,
            basis: basis(&row, 8)?,
            context_digest: row.get::<String>(13)?,
            recorded_sequence: public_u64(row.get::<i64>(14)?, "sprawl sequence")?,
        });
    }
    require_bounded(&views, "sprawl-result")?;
    Ok((views, accepted))
}

async fn read_resolutions(
    connection: &Connection,
    workspace_id: &str,
    project_path: &str,
    accepted_sprawl: &BTreeSet<(String, u64)>,
) -> Result<Vec<PlanningResolutionStatusView>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT link_id, source_evidence_id, source_evidence_digest,
                    source_initiative_path, source_initiative_generation,
                    planning_snapshot_id, planning_snapshot_digest,
                    planning_review_receipt_id, planning_review_receipt_digest,
                    link_digest, recorded_sequence
             FROM coordination_planning_resolution_links
             WHERE workspace_id = ? AND project_path = ? AND current = 1
             ORDER BY source_initiative_path, source_initiative_generation, link_id
             LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_path.to_owned()),
                Value::Integer(i64::try_from(STATUS_ROW_LIMIT + 1).expect("status limit")),
            ],
        )
        .await?;
    let mut views = Vec::new();
    while let Some(row) = rows.next().await? {
        let source_path = row.get::<String>(3)?;
        HierarchyPath::parse(&source_path).map_err(|error| {
            LifecycleError::Corrupt(format!(
                "closure status resolution path is invalid: {error}"
            ))
        })?;
        views.push(PlanningResolutionStatusView {
            link_id: row.get::<String>(0)?,
            source_evidence_id: row.get::<String>(1)?,
            source_evidence_digest: row.get::<String>(2)?,
            source_initiative_path: source_path,
            source_initiative_generation: public_u64(
                row.get::<i64>(4)?,
                "resolution source generation",
            )?,
            planning_snapshot_id: row.get::<String>(5)?,
            planning_snapshot_digest: row.get::<String>(6)?,
            planning_review_receipt_id: row.get::<String>(7)?,
            planning_review_receipt_digest: row.get::<String>(8)?,
            link_digest: row.get::<String>(9)?,
            state: PlanningResolutionStateInput::Open,
            targets: Vec::new(),
            recorded_sequence: public_u64(row.get::<i64>(10)?, "resolution sequence")?,
        });
    }
    require_bounded(&views, "resolution")?;
    let locations = views
        .iter()
        .enumerate()
        .map(|(index, view)| (view.link_id.clone(), index))
        .collect::<BTreeMap<_, _>>();
    if views.is_empty() {
        return Ok(views);
    }
    let mut targets = connection
        .sql_query(
            "SELECT target.link_id, target.target_path, target.target_generation,
                    target.target_kind, target.ordinal
             FROM coordination_planning_resolution_targets target
             JOIN coordination_planning_resolution_links link USING (link_id)
             WHERE link.workspace_id = ? AND link.project_path = ? AND link.current = 1
             ORDER BY target.link_id, target.ordinal
             LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_path.to_owned()),
                Value::Integer(
                    i64::try_from(STATUS_ROW_LIMIT * 64 + 1).expect("resolution target limit"),
                ),
            ],
        )
        .await?;
    let mut target_count = 0_usize;
    while let Some(row) = targets.next().await? {
        target_count += 1;
        if target_count > STATUS_ROW_LIMIT * 64 {
            return Err(LifecycleError::ObservabilityBound(
                "closure status exceeds the bounded resolution-target inventory".into(),
            ));
        }
        let link_id = row.get::<String>(0)?;
        let index = locations.get(&link_id).copied().ok_or_else(|| {
            LifecycleError::Corrupt("closure status target references an unknown link".into())
        })?;
        let path = row.get::<String>(1)?;
        HierarchyPath::parse(&path).map_err(|error| {
            LifecycleError::Corrupt(format!("closure status target path is invalid: {error}"))
        })?;
        let target_kind = match row.get::<String>(3)?.as_str() {
            "changed" => PlanningResolutionTargetKindStatusInput::Changed,
            "new" => PlanningResolutionTargetKindStatusInput::New,
            value => {
                return Err(LifecycleError::Corrupt(format!(
                    "closure status has unknown resolution target kind '{value}'"
                )));
            }
        };
        views[index]
            .targets
            .push(PlanningResolutionTargetStatusView {
                path,
                generation: public_u64(row.get::<i64>(2)?, "resolution target generation")?,
                target_kind,
            });
    }
    for view in &mut views {
        if view.targets.is_empty() {
            return Err(LifecycleError::Corrupt(
                "closure status resolution has no targets".into(),
            ));
        }
        view.state = if view
            .targets
            .iter()
            .all(|target| accepted_sprawl.contains(&(target.path.clone(), target.generation)))
        {
            PlanningResolutionStateInput::Resolved
        } else {
            PlanningResolutionStateInput::Open
        };
    }
    Ok(views)
}

async fn read_cleanup(
    connection: &Connection,
    workspace_id: &str,
    project_path: &str,
) -> Result<Vec<CycleCleanupStatusView>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "WITH ranked AS (
                 SELECT attempt.attempt_id, attempt.cycle_path, attempt.cycle_generation,
                        attempt.action_generation, attempt.publication_id, attempt.outcome,
                        attempt.attempt_digest, attempt.recorded_sequence,
                        publication.publication_digest, publication.remote_readback_sha,
                        ROW_NUMBER() OVER (
                            PARTITION BY attempt.cycle_path
                            ORDER BY attempt.recorded_sequence DESC, attempt.attempt_id
                        ) AS collection_row
                 FROM coordination_cycle_cleanup_attempts attempt
                 JOIN coordination_cycle_publication_receipts publication
                   ON publication.workspace_id = attempt.workspace_id
                  AND publication.publication_id = attempt.publication_id
                  AND publication.current = 1
                 WHERE attempt.workspace_id = ?
                   AND (attempt.cycle_path = ? OR attempt.cycle_path LIKE ?)
             )
             SELECT attempt_id, cycle_path, cycle_generation, action_generation,
                    publication_id, outcome, attempt_digest, recorded_sequence,
                    publication_digest, remote_readback_sha
             FROM ranked WHERE collection_row = 1
             ORDER BY cycle_path LIMIT ?",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_path.to_owned()),
                Value::Text(format!("{project_path}/%")),
                Value::Integer(i64::try_from(STATUS_ROW_LIMIT + 1).expect("status limit")),
            ],
        )
        .await?;
    let mut views = Vec::new();
    while let Some(row) = rows.next().await? {
        let cycle_path = row.get::<String>(1)?;
        HierarchyPath::parse(&cycle_path).map_err(|error| {
            LifecycleError::Corrupt(format!("closure status cleanup path is invalid: {error}"))
        })?;
        let state = match row.get::<String>(5)?.as_str() {
            "accepted" => CycleCleanupStateInput::Accepted,
            "blocked" => CycleCleanupStateInput::Blocked,
            "invalidated" => CycleCleanupStateInput::Invalidated,
            value => {
                return Err(LifecycleError::Corrupt(format!(
                    "closure status has unknown cleanup state '{value}'"
                )));
            }
        };
        views.push(CycleCleanupStatusView {
            attempt_id: row.get::<String>(0)?,
            cycle_path,
            cycle_generation: public_u64(row.get::<i64>(2)?, "cleanup cycle generation")?,
            action_generation: public_u64(row.get::<i64>(3)?, "cleanup action generation")?,
            publication_id: row.get::<String>(4)?,
            publication_digest: row.get::<String>(8)?,
            remote_readback_sha: row.get::<String>(9)?,
            state,
            result_digest: row.get::<String>(6)?,
            recorded_sequence: public_u64(row.get::<i64>(7)?, "cleanup sequence")?,
        });
    }
    require_bounded(&views, "cleanup")?;
    Ok(views)
}

async fn read_finalization(
    connection: &Connection,
    workspace_id: &str,
    project_path: &str,
) -> Result<Option<ProjectFinalizationStatusView>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT finalization.finalization_id, finalization.project_path,
                    finalization.project_generation, finalization.git_span_id,
                    finalization.version_path, finalization.changed_paths_json,
                    finalization.closure_evidence_json, decision.decision_id,
                    decision.classification, decision.prior_version, decision.result_version,
                    decision.decision_digest, decision.repository_basis_digest,
                    decision.planning_basis_digest, decision.workflow_basis_digest,
                    decision.checks_basis_digest, decision.constraints_basis_digest,
                    finalization.version_files_digest, finalization.lockfile_digest,
                    finalization.plugin_manifest_digest, finalization.generated_plan_digest,
                    finalization.git_integrity_digest, finalization.finalization_digest,
                    finalization.recorded_sequence
             FROM coordination_project_finalization_receipts finalization
             JOIN coordination_version_decisions decision
               ON decision.workspace_id = finalization.workspace_id
              AND decision.decision_id = finalization.decision_id
              AND decision.current = 1
             WHERE finalization.workspace_id = ? AND finalization.project_path = ?
               AND finalization.current = 1
             ORDER BY finalization.recorded_sequence DESC LIMIT 2",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(project_path.to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let classification = match row.get::<String>(8)?.as_str() {
        "major" => VersionClassificationStatusInput::Major,
        "minor" => VersionClassificationStatusInput::Minor,
        "patch" => VersionClassificationStatusInput::Patch,
        "none" => VersionClassificationStatusInput::None,
        value => {
            return Err(LifecycleError::Corrupt(format!(
                "closure status has unknown version classification '{value}'"
            )));
        }
    };
    let view = ProjectFinalizationStatusView {
        finalization_id: row.get::<String>(0)?,
        project_path: row.get::<String>(1)?,
        project_generation: public_u64(row.get::<i64>(2)?, "finalization generation")?,
        git_span_id: row.get::<String>(3)?,
        version_path: row.get::<String>(4)?,
        changed_paths: serde_json::from_str(&row.get::<String>(5)?)?,
        closure_evidence: serde_json::from_str(&row.get::<String>(6)?)?,
        version_decision: VersionDecisionStatusView {
            decision_id: row.get::<String>(7)?,
            classification,
            prior_version: row.get::<String>(9)?,
            result_version: row.get::<String>(10)?,
            decision_digest: row.get::<String>(11)?,
            basis: basis(&row, 12)?,
        },
        version_files_digest: row.get::<String>(17)?,
        lockfile_digest: row.get::<String>(18)?,
        plugin_manifest_digest: row.get::<String>(19)?,
        generated_plan_digest: row.get::<String>(20)?,
        git_integrity_digest: row.get::<String>(21)?,
        finalization_digest: row.get::<String>(22)?,
        recorded_sequence: public_u64(row.get::<i64>(23)?, "finalization sequence")?,
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "closure status has more than one current finalization".into(),
        ));
    }
    Ok(Some(view))
}
