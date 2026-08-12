use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::LifecycleError;
use crate::coordination::{
    git_publication::PublicationTarget,
    path::{EntityKind, HierarchyPath},
    sequence::{FrozenSequenceCandidate, StoredSequenceDeclaration, StoredSequenceEdge},
    store::CoordinationStore,
    transaction_boundary::StoreSql as _,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination) struct PredecessorPublicationReceipt {
    pub(in crate::coordination) cycle_path: String,
    pub(in crate::coordination) cycle_generation: u64,
    pub(in crate::coordination) publication_receipt_id: String,
    pub(in crate::coordination) remote: String,
    pub(in crate::coordination) remote_main_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination) struct SequenceMaterializationBasis {
    pub(in crate::coordination) sequence_path: String,
    pub(in crate::coordination) sequence_generation: u64,
    pub(in crate::coordination) sequence_digest: String,
    pub(in crate::coordination) predecessor_publications: Vec<PredecessorPublicationReceipt>,
    pub(in crate::coordination) availability_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::coordination) struct SequenceAvailability {
    pub(in crate::coordination) declaration: StoredSequenceDeclaration,
    pub(in crate::coordination) sequence_path: String,
    pub(in crate::coordination) sequence_generation: u64,
    pub(in crate::coordination) sequence_digest: String,
    pub(in crate::coordination) predecessor_publications: Vec<PredecessorPublicationReceipt>,
    pub(in crate::coordination) availability_digest: String,
}

#[derive(Debug)]
struct DeclarationState {
    declaration: StoredSequenceDeclaration,
    status: String,
    sequence_generation: u64,
    sequence_digest: String,
    materialized_cycle_generation: Option<u64>,
    publication_basis_json: Option<String>,
}

impl CoordinationStore {
    pub(in crate::coordination) async fn sequence_availability(
        &self,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        sequence_path: &HierarchyPath,
    ) -> Result<Vec<SequenceAvailability>, LifecycleError> {
        if sequence_path.kind() != EntityKind::Sequence {
            return Err(LifecycleError::UnknownScope(sequence_path.clone()));
        }
        let connection = self.database.connect()?;
        derive_sequence_availability(&connection, workspace_id, sequence_path).await
    }
}

async fn derive_sequence_availability(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    sequence_path: &HierarchyPath,
) -> Result<Vec<SequenceAvailability>, LifecycleError> {
    let Some(candidate) =
        current_accepted_candidate(connection, workspace_id, sequence_path).await?
    else {
        return Ok(Vec::new());
    };
    let Some((generation, digest, declarations, edges)) =
        current_graph(connection, workspace_id, sequence_path).await?
    else {
        return Ok(Vec::new());
    };
    if candidate.generation != generation || candidate.sequence_digest != digest {
        return Ok(Vec::new());
    }
    if candidate.declarations != declarations || candidate.edges != edges {
        return Err(LifecycleError::Corrupt(
            "accepted sequence candidate and current graph differ".into(),
        ));
    }

    let states = declaration_states(connection, workspace_id, sequence_path).await?;
    let mut incoming = BTreeMap::<HierarchyPath, Vec<HierarchyPath>>::new();
    for edge in &candidate.edges {
        let cycle_path = HierarchyPath::parse(&edge.cycle_path)?;
        let depends_on = HierarchyPath::parse(&edge.depends_on)?;
        incoming.entry(cycle_path).or_default().push(depends_on);
    }
    for predecessors in incoming.values_mut() {
        predecessors.sort();
    }

    let mut ready = Vec::new();
    for declaration in &candidate.declarations {
        let path = HierarchyPath::parse(&declaration.path)?;
        let state = states.get(&path).ok_or_else(|| {
            LifecycleError::Corrupt("accepted sequence declaration has no status projection".into())
        })?;
        if state.declaration != *declaration {
            return Err(LifecycleError::Corrupt(
                "accepted sequence declaration and status projection differ".into(),
            ));
        }
        if state.status != "declared"
            || state.sequence_generation != generation
            || state.sequence_digest != digest
            || state.materialized_cycle_generation.is_some()
            || state.publication_basis_json.is_some()
        {
            continue;
        }

        let mut predecessor_publications = Vec::new();
        let mut available = true;
        for predecessor in incoming.get(&path).into_iter().flatten() {
            let Some(predecessor_state) = states.get(predecessor) else {
                return Err(LifecycleError::Corrupt(
                    "sequence edge predecessor has no status projection".into(),
                ));
            };
            let Some(cycle_generation) = predecessor_state.materialized_cycle_generation else {
                available = false;
                break;
            };
            if predecessor_state.status != "materialized"
                || !valid_materialization_basis(
                    connection,
                    workspace_id,
                    predecessor,
                    predecessor_state,
                )
                .await?
            {
                available = false;
                break;
            }
            let Some(receipt) = exact_publication_receipt(
                connection,
                workspace_id,
                predecessor,
                cycle_generation,
                None,
            )
            .await?
            else {
                available = false;
                break;
            };
            predecessor_publications.push(receipt);
        }
        if !available {
            continue;
        }
        let availability_digest = availability_digest(
            &path,
            sequence_path,
            generation,
            &digest,
            &predecessor_publications,
        )?;
        ready.push(SequenceAvailability {
            declaration: declaration.clone(),
            sequence_path: sequence_path.to_string(),
            sequence_generation: generation,
            sequence_digest: digest.clone(),
            predecessor_publications,
            availability_digest,
        });
    }
    ready.sort_by(|left, right| {
        let left = HierarchyPath::parse(&left.declaration.path)
            .expect("validated sequence declaration path");
        let right = HierarchyPath::parse(&right.declaration.path)
            .expect("validated sequence declaration path");
        left.cmp(&right)
    });
    Ok(ready)
}

async fn current_accepted_candidate(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    sequence_path: &HierarchyPath,
) -> Result<Option<FrozenSequenceCandidate>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT generation, sequence_digest, candidate_json
             FROM coordination_sequence_candidate_projection
             WHERE workspace_id = ? AND sequence_path = ? AND review_status = 'accepted'
             ORDER BY generation, sequence_digest LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence_path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let stored_generation = from_i64(row.get::<i64>(0)?)?;
    let stored_digest = row.get::<String>(1)?;
    let candidate = serde_json::from_str::<FrozenSequenceCandidate>(&row.get::<String>(2)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "sequence has more than one accepted candidate".into(),
        ));
    }
    if candidate.sequence_path != *sequence_path
        || candidate.generation != stored_generation
        || candidate.sequence_digest != stored_digest
    {
        return Ok(None);
    }
    let expected = crate::coordination::renderer::render_sequence_candidate_markdown(
        &candidate.sequence_path,
        candidate.generation,
        &candidate.revision_path,
        &candidate.sequence_digest,
        &candidate.declarations,
        &candidate.edges,
    );
    candidate
        .validate(&expected)
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    Ok(Some(candidate))
}

type StoredGraph = (
    u64,
    String,
    Vec<StoredSequenceDeclaration>,
    Vec<StoredSequenceEdge>,
);

async fn current_graph(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    sequence_path: &HierarchyPath,
) -> Result<Option<StoredGraph>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT generation, sequence_digest, declarations_json, edges_json
             FROM coordination_sequence_projection
             WHERE workspace_id = ? AND sequence_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence_path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let graph = (
        from_i64(row.get::<i64>(0)?)?,
        row.get::<String>(1)?,
        serde_json::from_str(&row.get::<String>(2)?)?,
        serde_json::from_str(&row.get::<String>(3)?)?,
    );
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "sequence graph projection is ambiguous".into(),
        ));
    }
    Ok(Some(graph))
}

async fn declaration_states(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    sequence_path: &HierarchyPath,
) -> Result<BTreeMap<HierarchyPath, DeclarationState>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT cycle_path, declaration_json, status, sequence_generation,
                    sequence_digest, materialized_cycle_generation, publication_basis_json
             FROM coordination_sequence_declaration_projection
             WHERE workspace_id = ? AND sequence_path = ? ORDER BY cycle_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence_path.to_string()),
            ],
        )
        .await?;
    let mut states = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        let path = HierarchyPath::parse(&row.get::<String>(0)?)?;
        let state = DeclarationState {
            declaration: serde_json::from_str(&row.get::<String>(1)?)?,
            status: row.get::<String>(2)?,
            sequence_generation: from_i64(row.get::<i64>(3)?)?,
            sequence_digest: row.get::<String>(4)?,
            materialized_cycle_generation: row.get::<Option<i64>>(5)?.map(from_i64).transpose()?,
            publication_basis_json: row.get::<Option<String>>(6)?,
        };
        if states.insert(path, state).is_some() {
            return Err(LifecycleError::Corrupt(
                "sequence declaration status projection is duplicated".into(),
            ));
        }
    }
    Ok(states)
}

async fn valid_materialization_basis(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    cycle_path: &HierarchyPath,
    state: &DeclarationState,
) -> Result<bool, LifecycleError> {
    let Some(json) = state.publication_basis_json.as_deref() else {
        return Ok(false);
    };
    let basis = match serde_json::from_str::<SequenceMaterializationBasis>(json) {
        Ok(basis) => basis,
        Err(_) => return Ok(false),
    };
    let Some(cycle_generation) = state.materialized_cycle_generation else {
        return Ok(false);
    };
    if basis.sequence_path
        != cycle_path
            .parent()
            .map_or_else(String::new, |path| path.to_string())
        || basis.sequence_generation != state.sequence_generation
        || basis.sequence_digest != state.sequence_digest
        || basis.availability_digest
            != availability_digest(
                cycle_path,
                &cycle_path.parent().ok_or_else(|| {
                    LifecycleError::Corrupt("materialized cycle has no sequence parent".into())
                })?,
                basis.sequence_generation,
                &basis.sequence_digest,
                &basis.predecessor_publications,
            )?
    {
        return Ok(false);
    }
    for receipt in &basis.predecessor_publications {
        let receipt_path = HierarchyPath::parse(&receipt.cycle_path)?;
        let exact = exact_publication_receipt(
            connection,
            workspace_id,
            &receipt_path,
            receipt.cycle_generation,
            Some(receipt),
        )
        .await?;
        if exact.as_ref() != Some(receipt) {
            return Ok(false);
        }
    }
    Ok(cycle_generation > 0)
}

async fn exact_publication_receipt(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    cycle_path: &HierarchyPath,
    cycle_generation: u64,
    expected: Option<&PredecessorPublicationReceipt>,
) -> Result<Option<PredecessorPublicationReceipt>, LifecycleError> {
    let project_path = project_ancestor(cycle_path)?;
    let mut rows = connection
        .sql_query(
            "SELECT operation.operation_id, operation.project_path,
                    operation.snapshot_digest, operation.expected_head,
                    operation.resulting_commit, operation.prepared_digest,
                    operation.target_json, attestation.project_path,
                    attestation.publication_kind, attestation.target_json,
                    attestation.snapshot_digest, attestation.expected_head,
                    attestation.prepared_operation_digest, revision.revision_number
             FROM coordination_git_events event
             JOIN coordination_git_operations operation
               ON operation.operation_id = event.operation_id
              AND operation.operation_kind = 'publication'
              AND operation.state = 'recorded'
             JOIN coordination_publication_attestations attestation
               ON attestation.operation_id = operation.operation_id
              AND attestation.state = 'consumed'
             JOIN coordination_planning_snapshots snapshot
               ON snapshot.workspace_id = operation.workspace_id
              AND snapshot.content_digest = operation.snapshot_digest
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
              AND selection.entity_path = ?
             JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
              AND revision.workspace_id = operation.workspace_id
              AND revision.entity_path = selection.entity_path
             WHERE event.event_kind = 'publication_recorded'
               AND operation.workspace_id = ?
             ORDER BY event.sequence, operation.operation_id",
            vec![
                Value::Text(cycle_path.to_string()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let operation_id = row.get::<String>(0)?;
        let operation_project = row.get::<String>(1)?;
        let snapshot_digest = row.get::<String>(2)?;
        let expected_head = row.get::<String>(3)?;
        let resulting_commit = row.get::<Option<String>>(4)?;
        let prepared_digest = row.get::<String>(5)?;
        let target_json = row.get::<String>(6)?;
        let target = match serde_json::from_str::<PublicationTarget>(&target_json) {
            Ok(PublicationTarget::Push {
                remote,
                destination,
            }) if destination.as_str() == "refs/heads/main" => (remote, destination),
            _ => continue,
        };
        if operation_project != project_path.to_string()
            || row.get::<String>(7)? != operation_project
            || row.get::<String>(8)? != "push"
            || row.get::<String>(9)? != target_json
            || row.get::<String>(10)? != snapshot_digest
            || row.get::<String>(11)? != expected_head
            || row.get::<String>(12)? != prepared_digest
            || resulting_commit.as_deref() != Some(expected_head.as_str())
            || from_i64(row.get::<i64>(13)?)? != cycle_generation
        {
            continue;
        }
        let receipt = PredecessorPublicationReceipt {
            cycle_path: cycle_path.to_string(),
            cycle_generation,
            publication_receipt_id: operation_id,
            remote: target.0.as_str().to_owned(),
            remote_main_commit: expected_head,
        };
        if expected.is_none_or(|expected| expected == &receipt) {
            return Ok(Some(receipt));
        }
    }
    Ok(None)
}

fn project_ancestor(path: &HierarchyPath) -> Result<HierarchyPath, LifecycleError> {
    let mut current = path.clone();
    loop {
        if current.kind() == EntityKind::Project {
            return Ok(current);
        }
        current = current
            .parent()
            .ok_or_else(|| LifecycleError::Corrupt("cycle has no project ancestor".into()))?;
    }
}

fn availability_digest(
    cycle_path: &HierarchyPath,
    sequence_path: &HierarchyPath,
    sequence_generation: u64,
    sequence_digest: &str,
    predecessor_publications: &[PredecessorPublicationReceipt],
) -> Result<String, LifecycleError> {
    #[derive(Serialize)]
    struct Basis<'a> {
        framing: &'static str,
        cycle_path: &'a HierarchyPath,
        sequence_path: &'a HierarchyPath,
        sequence_generation: u64,
        sequence_digest: &'a str,
        predecessor_publications: &'a [PredecessorPublicationReceipt],
    }
    let bytes = serde_json::to_vec(&Basis {
        framing: "surgeist-agent:coordination:sequence-availability:v1",
        cycle_path,
        sequence_path,
        sequence_generation,
        sequence_digest,
        predecessor_publications,
    })?;
    Ok(crate::coordination::sha256::digest_hex(&bytes))
}

fn from_i64(value: i64) -> Result<u64, LifecycleError> {
    u64::try_from(value).map_err(|_| LifecycleError::Corrupt("negative sequence value".into()))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use turso::Value;

    use super::{SequenceMaterializationBasis, availability_digest};

    use crate::coordination::{
        domain::{DocumentId, DocumentRevisionId, GitOperationId, PlanningSnapshotId, WorkspaceId},
        git_publication::{PublicationTarget, RemoteName},
        path::{HierarchyPath, RevisionPath},
        renderer::render_sequence_candidate_markdown,
        sequence::{
            FrozenSequenceCandidate, StoredSequenceDeclaration, StoredSequenceEdge,
            validate_stored_graph,
        },
        store::CoordinationStore,
        transaction_boundary::StoreSql as _,
    };

    #[tokio::test]
    async fn sequence_availability_requires_exact_verified_predecessor_receipts() {
        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;

        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C01")]);

        fixture.materialize("C01", 1).await;
        assert!(fixture.ready_paths().await.is_empty());
        fixture.record_push("C01", 1).await;

        let available = fixture
            .store
            .sequence_availability(&fixture.workspace_id, &fixture.sequence)
            .await
            .unwrap();
        assert_eq!(
            available
                .iter()
                .map(|view| view.declaration.path.as_str())
                .collect::<Vec<_>>(),
            [fixture.cycle("C02")]
        );
        assert_eq!(available[0].sequence_generation, 1);
        assert_eq!(available[0].sequence_digest, fixture.digest);
        assert_eq!(available[0].predecessor_publications.len(), 1);
        assert_eq!(
            available[0].predecessor_publications[0].cycle_path,
            fixture.cycle("C01")
        );
        assert_eq!(available[0].predecessor_publications[0].remote, "authority");
        assert!(available[0].availability_digest.starts_with("sha256:"));
    }

    #[tokio::test]
    async fn sequence_availability_ignores_numeric_and_lineage_order() {
        let fixture = AvailabilityFixture::new(&[("C03", "C01")]).await;
        fixture.materialize("C02", 1).await;
        fixture.record_push("C02", 1).await;

        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C01")]);

        fixture.materialize("C01", 1).await;
        fixture.record_push("C01", 1).await;
        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C03")]);
    }

    #[tokio::test]
    async fn stale_generation_or_publication_basis_exposes_no_ready_declaration() {
        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;
        fixture.materialize("C01", 2).await;
        fixture.record_push("C01", 1).await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture.materialize("C01", 1).await;
        fixture
            .set_operation_field(
                "resulting_commit",
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            )
            .await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture
            .set_operation_field(
                "resulting_commit",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            )
            .await;
        fixture
            .set_attestation_field("snapshot_digest", &digest('9'))
            .await;
        assert!(fixture.ready_paths().await.is_empty());

        let snapshot_digest = fixture.operation_snapshot_digest().await;
        fixture
            .set_attestation_field("snapshot_digest", &snapshot_digest)
            .await;
        let foreign = serde_json::to_string(
            &PublicationTarget::push(RemoteName::new("foreign").unwrap(), "refs/heads/main")
                .unwrap(),
        )
        .unwrap();
        fixture.set_attestation_field("target_json", &foreign).await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture
            .set_attestation_field("target_json", &fixture.target_json)
            .await;
        fixture
            .set_operation_field("state", "failed_no_mutation")
            .await;
        fixture.set_attestation_field("state", "retryable").await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture.set_operation_field("state", "recorded").await;
        fixture.set_attestation_field("state", "cancelled").await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture.set_attestation_field("state", "consumed").await;
        let fsck = serde_json::to_string(&PublicationTarget::Fsck).unwrap();
        fixture.set_operation_field("target_json", &fsck).await;
        fixture.set_attestation_field("target_json", &fsck).await;
        fixture
            .set_attestation_field("publication_kind", "fsck")
            .await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture
            .set_operation_field("target_json", &fixture.target_json)
            .await;
        fixture
            .set_attestation_field("target_json", &fixture.target_json)
            .await;
        fixture
            .set_attestation_field("publication_kind", "push")
            .await;
        fixture
            .set_operation_field("workspace_id", &WorkspaceId::generate().to_string())
            .await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture
            .set_operation_field("workspace_id", &fixture.workspace_id.to_string())
            .await;
        fixture.set_materialization_basis("C01", "{}").await;
        assert!(fixture.ready_paths().await.is_empty());

        fixture.materialize("C01", 1).await;
        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C02")]);
    }

    #[tokio::test]
    async fn accepted_reauthoring_recomputes_only_future_availability() {
        let fixture = AvailabilityFixture::new(&[("C02", "C01"), ("C03", "C02")]).await;
        fixture.materialize("C01", 1).await;
        fixture.record_push("C01", 1).await;
        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C02")]);
        let immutable_basis = fixture.materialization_basis("C01").await;

        fixture.reauthor(&[("C03", "C01")]).await;

        assert_eq!(
            fixture.ready_paths().await,
            [fixture.cycle("C02"), fixture.cycle("C03")]
        );
        assert_eq!(fixture.materialization_basis("C01").await, immutable_basis);
    }

    struct AvailabilityFixture {
        store: CoordinationStore,
        workspace_id: WorkspaceId,
        sequence: HierarchyPath,
        digest: String,
        target_json: String,
        operation_id: String,
    }

    impl AvailabilityFixture {
        async fn new(edges: &[(&str, &str)]) -> Self {
            let store = CoordinationStore::open_memory_isolated().await.unwrap();
            let workspace_id = WorkspaceId::generate();
            let sequence = HierarchyPath::parse("P09/I01/S01").unwrap();
            let declaration_names = edges
                .iter()
                .flat_map(|(cycle, predecessor)| [*cycle, *predecessor])
                .chain(["C01", "C02"])
                .collect::<BTreeSet<_>>();
            let declarations = declaration_names
                .iter()
                .map(|name| declaration(&format!("{sequence}/{name}")))
                .collect::<Vec<_>>();
            let edges = edges
                .iter()
                .map(|(cycle, predecessor)| StoredSequenceEdge {
                    cycle_path: format!("{sequence}/{cycle}"),
                    depends_on: format!("{sequence}/{predecessor}"),
                })
                .collect::<Vec<_>>();
            let digest = validate_stored_graph(&sequence, declarations.clone(), edges.clone())
                .unwrap()
                .as_str()
                .to_owned();
            let revision_path = RevisionPath::parse("P09/I01/S01/V01").unwrap();
            let markdown = render_sequence_candidate_markdown(
                &sequence,
                1,
                &revision_path,
                &digest,
                &declarations,
                &edges,
            );
            let candidate = FrozenSequenceCandidate::new(
                sequence.clone(),
                1,
                revision_path,
                declarations.clone(),
                edges.clone(),
                markdown,
            )
            .unwrap();
            let connection = store.database.connect().unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_sequence_projection (
                        workspace_id, sequence_path, generation, sequence_digest,
                        declarations_json, edges_json, last_event_sequence
                     ) VALUES (?, ?, 1, ?, ?, ?, 1)",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(sequence.to_string()),
                        Value::Text(digest.clone()),
                        Value::Text(serde_json::to_string(&declarations).unwrap()),
                        Value::Text(serde_json::to_string(&edges).unwrap()),
                    ],
                )
                .await
                .unwrap();
            for declaration in &declarations {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_sequence_declaration_projection (
                            workspace_id, sequence_path, cycle_path, declaration_json,
                            status, sequence_generation, sequence_digest,
                            materialized_cycle_generation, publication_basis_json,
                            last_event_sequence
                         ) VALUES (?, ?, ?, ?, 'declared', 1, ?, NULL, NULL, 1)",
                        vec![
                            Value::Text(workspace_id.to_string()),
                            Value::Text(sequence.to_string()),
                            Value::Text(declaration.path.clone()),
                            Value::Text(serde_json::to_string(declaration).unwrap()),
                            Value::Text(digest.clone()),
                        ],
                    )
                    .await
                    .unwrap();
            }
            for edge in &edges {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_sequence_edge_projection (
                            workspace_id, sequence_path, cycle_path, depends_on,
                            sequence_generation, last_event_sequence
                         ) VALUES (?, ?, ?, ?, 1, 1)",
                        vec![
                            Value::Text(workspace_id.to_string()),
                            Value::Text(sequence.to_string()),
                            Value::Text(edge.cycle_path.clone()),
                            Value::Text(edge.depends_on.clone()),
                        ],
                    )
                    .await
                    .unwrap();
            }
            connection
                .sql_execute(
                    "INSERT INTO coordination_sequence_candidate_projection (
                        workspace_id, sequence_path, generation, revision_id,
                        sequence_digest, candidate_json, review_status, last_event_sequence
                     ) VALUES (?, ?, 1, ?, ?, ?, 'accepted', 1)",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(sequence.to_string()),
                        Value::Text(DocumentRevisionId::generate().to_string()),
                        Value::Text(digest.clone()),
                        Value::Text(serde_json::to_string(&candidate).unwrap()),
                    ],
                )
                .await
                .unwrap();
            let target_json = serde_json::to_string(
                &PublicationTarget::push(RemoteName::new("authority").unwrap(), "refs/heads/main")
                    .unwrap(),
            )
            .unwrap();
            Self {
                store,
                workspace_id,
                sequence,
                digest,
                target_json,
                operation_id: GitOperationId::generate().to_string(),
            }
        }

        fn cycle(&self, suffix: &str) -> String {
            format!("{}/{suffix}", self.sequence)
        }

        async fn ready_paths(&self) -> Vec<String> {
            self.store
                .sequence_availability(&self.workspace_id, &self.sequence)
                .await
                .unwrap()
                .into_iter()
                .map(|view| view.declaration.path)
                .collect()
        }

        async fn reauthor(&self, authored_edges: &[(&str, &str)]) {
            let connection = self.store.database.connect().unwrap();
            let mut rows = connection
                .sql_query(
                    "SELECT declarations_json FROM coordination_sequence_projection
                     WHERE workspace_id = ? AND sequence_path = ?",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.sequence.to_string()),
                    ],
                )
                .await
                .unwrap();
            let declarations = serde_json::from_str::<Vec<StoredSequenceDeclaration>>(
                &rows
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<String>(0)
                    .unwrap(),
            )
            .unwrap();
            let edges = authored_edges
                .iter()
                .map(|(cycle, predecessor)| StoredSequenceEdge {
                    cycle_path: self.cycle(cycle),
                    depends_on: self.cycle(predecessor),
                })
                .collect::<Vec<_>>();
            let digest = validate_stored_graph(&self.sequence, declarations.clone(), edges.clone())
                .unwrap()
                .as_str()
                .to_owned();
            let revision_path = RevisionPath::parse("P09/I01/S01/V02").unwrap();
            let markdown = render_sequence_candidate_markdown(
                &self.sequence,
                2,
                &revision_path,
                &digest,
                &declarations,
                &edges,
            );
            let candidate = FrozenSequenceCandidate::new(
                self.sequence.clone(),
                2,
                revision_path,
                declarations.clone(),
                edges.clone(),
                markdown,
            )
            .unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_sequence_candidate_projection
                     SET review_status = 'superseded', last_event_sequence = 2
                     WHERE workspace_id = ? AND sequence_path = ?
                       AND review_status = 'accepted'",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.sequence.to_string()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_sequence_candidate_projection (
                        workspace_id, sequence_path, generation, revision_id,
                        sequence_digest, candidate_json, review_status, last_event_sequence
                     ) VALUES (?, ?, 2, ?, ?, ?, 'accepted', 2)",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.sequence.to_string()),
                        Value::Text(DocumentRevisionId::generate().to_string()),
                        Value::Text(digest.clone()),
                        Value::Text(serde_json::to_string(&candidate).unwrap()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_sequence_projection
                     SET generation = 2, sequence_digest = ?, edges_json = ?,
                         last_event_sequence = 2
                     WHERE workspace_id = ? AND sequence_path = ?",
                    vec![
                        Value::Text(digest.clone()),
                        Value::Text(serde_json::to_string(&edges).unwrap()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.sequence.to_string()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_sequence_declaration_projection
                     SET sequence_generation = 2, sequence_digest = ?, last_event_sequence = 2
                     WHERE workspace_id = ? AND sequence_path = ? AND status = 'declared'",
                    vec![
                        Value::Text(digest),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.sequence.to_string()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "DELETE FROM coordination_sequence_edge_projection
                     WHERE workspace_id = ? AND sequence_path = ?",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.sequence.to_string()),
                    ],
                )
                .await
                .unwrap();
            for edge in &edges {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_sequence_edge_projection (
                            workspace_id, sequence_path, cycle_path, depends_on,
                            sequence_generation, last_event_sequence
                         ) VALUES (?, ?, ?, ?, 2, 2)",
                        vec![
                            Value::Text(self.workspace_id.to_string()),
                            Value::Text(self.sequence.to_string()),
                            Value::Text(edge.cycle_path.clone()),
                            Value::Text(edge.depends_on.clone()),
                        ],
                    )
                    .await
                    .unwrap();
            }
        }

        async fn materialize(&self, suffix: &str, cycle_generation: u64) {
            let cycle = HierarchyPath::parse(&self.cycle(suffix)).unwrap();
            let basis = SequenceMaterializationBasis {
                sequence_path: self.sequence.to_string(),
                sequence_generation: 1,
                sequence_digest: self.digest.clone(),
                predecessor_publications: Vec::new(),
                availability_digest: availability_digest(
                    &cycle,
                    &self.sequence,
                    1,
                    &self.digest,
                    &[],
                )
                .unwrap(),
            };
            let connection = self.store.database.connect().unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_sequence_declaration_projection
                     SET status = 'materialized', materialized_cycle_generation = ?,
                         publication_basis_json = ?
                     WHERE workspace_id = ? AND cycle_path = ?",
                    vec![
                        Value::Integer(i64::try_from(cycle_generation).unwrap()),
                        Value::Text(serde_json::to_string(&basis).unwrap()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(cycle.to_string()),
                    ],
                )
                .await
                .unwrap();
        }

        async fn record_push(&self, suffix: &str, cycle_generation: u64) {
            let connection = self.store.database.connect().unwrap();
            let cycle_path = self.cycle(suffix);
            let snapshot_id = PlanningSnapshotId::generate();
            let revision_id = DocumentRevisionId::generate();
            let mut count_rows = connection
                .sql_query(
                    "SELECT COUNT(*) FROM coordination_git_operations WHERE workspace_id = ?",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            let operation_count = count_rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<i64>(0)
                .unwrap();
            let operation_id = if operation_count == 0 {
                self.operation_id.clone()
            } else {
                GitOperationId::generate().to_string()
            };
            let snapshot_digest = crate::coordination::sha256::digest_hex(
                format!("snapshot:{operation_id}").as_bytes(),
            );
            let prepared_digest = crate::coordination::sha256::digest_hex(
                format!("prepared:{operation_id}").as_bytes(),
            );
            let attestation_digest = crate::coordination::sha256::digest_hex(
                format!("attestation:{operation_id}").as_bytes(),
            );
            connection
                .sql_execute(
                    "INSERT INTO coordination_document_revisions (
                        revision_id, workspace_id, document_id, revision_number,
                        revision_path, entity_path, title, content_digest, published_sequence
                     ) VALUES (?, ?, ?, ?, ?, ?, 'Cycle', ?, 1)",
                    vec![
                        Value::Text(revision_id.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(DocumentId::generate().to_string()),
                        Value::Integer(i64::try_from(cycle_generation).unwrap()),
                        Value::Text(format!("{cycle_path}/V{cycle_generation:02}")),
                        Value::Text(cycle_path.clone()),
                        Value::Text(digest('4')),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_planning_snapshots (
                        snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                     ) VALUES (?, ?, 'P09', ?, 1)",
                    vec![
                        Value::Text(snapshot_id.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(snapshot_digest.clone()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_snapshot_revisions (
                        snapshot_id, revision_id, entity_path
                     ) VALUES (?, ?, ?)",
                    vec![
                        Value::Text(snapshot_id.to_string()),
                        Value::Text(revision_id.to_string()),
                        Value::Text(cycle_path),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_git_operations (
                        operation_id, workspace_id, assignment_id, project_path,
                        operation_kind, state, prepared_digest, expected_head,
                        resulting_commit, worktree_root, git_directory, head_reference,
                        snapshot_digest, project_folder, target_json, external_before, failure
                     ) VALUES (?, ?, ?, 'P09', 'publication', 'recorded', ?, ?, ?,
                               '/repo', '/repo/.git', 'refs/heads/main', ?, NULL, ?, NULL, NULL)",
                    vec![
                        Value::Text(operation_id.clone()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(
                            crate::coordination::domain::AssignmentId::generate().to_string(),
                        ),
                        Value::Text(prepared_digest.clone()),
                        Value::Text("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                        Value::Text("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                        Value::Text(snapshot_digest.clone()),
                        Value::Text(self.target_json.clone()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_publication_attestations (
                        attestation_digest, operation_id, project_path, publication_kind,
                        target_json, snapshot_digest, expected_head,
                        prepared_operation_digest, state
                     ) VALUES (?, ?, 'P09', 'push', ?, ?, ?, ?, 'consumed')",
                    vec![
                        Value::Text(attestation_digest),
                        Value::Text(operation_id.clone()),
                        Value::Text(self.target_json.clone()),
                        Value::Text(snapshot_digest),
                        Value::Text("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                        Value::Text(prepared_digest),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_git_events (
                        sequence, operation_id, event_kind, envelope_json, content_json
                     ) VALUES (?, ?, 'publication_recorded', '{}', '{}')",
                    vec![
                        Value::Integer(operation_count + 1),
                        Value::Text(operation_id),
                    ],
                )
                .await
                .unwrap();
        }

        async fn set_operation_field(&self, field: &str, value: &str) {
            assert!(matches!(
                field,
                "resulting_commit" | "state" | "target_json" | "workspace_id"
            ));
            let connection = self.store.database.connect().unwrap();
            connection
                .sql_execute(
                    &format!(
                        "UPDATE coordination_git_operations SET {field} = ? WHERE operation_id = ?"
                    ),
                    vec![
                        Value::Text(value.to_owned()),
                        Value::Text(self.operation_id.clone()),
                    ],
                )
                .await
                .unwrap();
        }

        async fn set_attestation_field(&self, field: &str, value: &str) {
            assert!(matches!(
                field,
                "snapshot_digest" | "target_json" | "state" | "publication_kind"
            ));
            let connection = self.store.database.connect().unwrap();
            connection
                .sql_execute(
                    &format!("UPDATE coordination_publication_attestations SET {field} = ? WHERE operation_id = ?"),
                    vec![
                        Value::Text(value.to_owned()),
                        Value::Text(self.operation_id.clone()),
                    ],
                )
                .await
                .unwrap();
        }

        async fn set_materialization_basis(&self, suffix: &str, value: &str) {
            let connection = self.store.database.connect().unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_sequence_declaration_projection
                     SET publication_basis_json = ?
                     WHERE workspace_id = ? AND cycle_path = ?",
                    vec![
                        Value::Text(value.to_owned()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.cycle(suffix)),
                    ],
                )
                .await
                .unwrap();
        }

        async fn materialization_basis(&self, suffix: &str) -> String {
            let connection = self.store.database.connect().unwrap();
            let mut rows = connection
                .sql_query(
                    "SELECT publication_basis_json
                     FROM coordination_sequence_declaration_projection
                     WHERE workspace_id = ? AND cycle_path = ?",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.cycle(suffix)),
                    ],
                )
                .await
                .unwrap();
            rows.next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap()
        }

        async fn operation_snapshot_digest(&self) -> String {
            let connection = self.store.database.connect().unwrap();
            let mut rows = connection
                .sql_query(
                    "SELECT snapshot_digest FROM coordination_git_operations
                     WHERE operation_id = ?",
                    vec![Value::Text(self.operation_id.clone())],
                )
                .await
                .unwrap();
            rows.next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap()
        }
    }

    fn declaration(path: &str) -> StoredSequenceDeclaration {
        StoredSequenceDeclaration {
            path: path.into(),
            title: format!("Declared {path}"),
            outcome: "Outcome".into(),
            repository: "surgeist-agent".into(),
            specification_sections: vec!["P09-S09.2".into()],
            entry_conditions: vec!["Reviewed plan".into()],
            exit_evidence: vec!["Focused tests".into()],
            handoff: "Candidate".into(),
        }
    }

    fn digest(character: char) -> String {
        format!("sha256:{}", character.to_string().repeat(64))
    }
}
