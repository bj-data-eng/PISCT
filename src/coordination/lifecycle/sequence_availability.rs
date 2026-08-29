use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::LifecycleError;
use crate::coordination::{
    git_publication::PublicationTarget,
    path::{EntityKind, HierarchyPath},
    sequence::{
        FrozenSequenceCandidate, MAX_ACTIVE_DECLARATIONS, MAX_SEQUENCE_EDGES,
        StoredSequenceDeclaration, StoredSequenceEdge,
    },
    store::CoordinationStore,
    transaction_boundary::{StoreSql as _, begin_deferred_read},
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

type PublicationEvidenceKey = (HierarchyPath, u64);
type PublicationEvidence = BTreeMap<PublicationEvidenceKey, PredecessorPublicationReceipt>;

impl CoordinationStore {
    pub(in crate::coordination) async fn sequence_availability(
        &self,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        sequence_path: &HierarchyPath,
    ) -> Result<Vec<SequenceAvailability>, LifecycleError> {
        if sequence_path.kind() != EntityKind::Sequence {
            return Err(LifecycleError::UnknownScope(sequence_path.clone()));
        }
        let mut connection = self.database.connect()?;
        let transaction = begin_deferred_read(&mut connection).await?;
        let result = derive_sequence_availability(&transaction, workspace_id, sequence_path).await;
        super::finish_deferred_role_read(transaction, result).await
    }

    pub(in crate::coordination) async fn sequence_availability_for_scope(
        &self,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<Vec<SequenceAvailability>, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = begin_deferred_read(&mut connection).await?;
        let result =
            derive_sequence_availability_for_scope(&transaction, workspace_id, scope).await;
        super::finish_deferred_role_read(transaction, result).await
    }
}

pub(super) async fn derive_sequence_availability_for_scope(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    scope: &HierarchyPath,
) -> Result<Vec<SequenceAvailability>, LifecycleError> {
    let (sequence_paths, exact_cycle) = match scope.kind() {
        EntityKind::Sequence => (vec![scope.clone()], None),
        EntityKind::Project | EntityKind::Initiative => {
            let mut rows = connection
                .sql_query(
                    "SELECT canonical_path
                         FROM coordination_entity_projection
                         WHERE workspace_id = ? AND kind = 'sequence' AND archived = 0
                           AND canonical_path LIKE ?
                         ORDER BY canonical_path",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(format!("{scope}/%")),
                    ],
                )
                .await?;
            let mut paths = Vec::new();
            while let Some(row) = rows.next().await? {
                paths.push(HierarchyPath::parse(&row.get::<String>(0)?)?);
            }
            paths.sort();
            (paths, None)
        }
        EntityKind::Cycle => (
            vec![scope.parent().ok_or_else(|| {
                LifecycleError::Corrupt(format!("cycle '{scope}' has no sequence parent"))
            })?],
            Some(scope),
        ),
        EntityKind::Task => (Vec::new(), None),
    };
    let mut available = Vec::new();
    for sequence in sequence_paths {
        available.extend(derive_sequence_availability(connection, workspace_id, &sequence).await?);
    }
    available.sort_by(|left, right| {
        let left =
            HierarchyPath::parse(&left.declaration.path).expect("validated available-cycle path");
        let right =
            HierarchyPath::parse(&right.declaration.path).expect("validated available-cycle path");
        left.cmp(&right)
    });
    if let Some(exact_cycle) = exact_cycle {
        available.retain(|cycle| cycle.declaration.path == exact_cycle.to_string());
    }
    Ok(available)
}

pub(in crate::coordination) async fn derive_sequence_availability(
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

    let states = declaration_states(
        connection,
        workspace_id,
        sequence_path,
        &candidate.declarations,
    )
    .await?;
    let accepted_paths = candidate
        .declarations
        .iter()
        .map(|declaration| HierarchyPath::parse(&declaration.path))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incoming = BTreeMap::<HierarchyPath, Vec<HierarchyPath>>::new();
    for edge in &candidate.edges {
        let cycle_path = HierarchyPath::parse(&edge.cycle_path)?;
        let depends_on = HierarchyPath::parse(&edge.depends_on)?;
        incoming.entry(cycle_path).or_default().push(depends_on);
    }
    for predecessors in incoming.values_mut() {
        predecessors.sort();
    }

    let predecessor_paths = incoming
        .values()
        .flatten()
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut materialization_bases = BTreeMap::new();
    let mut evidence_keys = BTreeSet::new();
    for predecessor in predecessor_paths {
        let state = states.get(&predecessor).ok_or_else(|| {
            LifecycleError::Corrupt("sequence edge predecessor has no status projection".into())
        })?;
        let basis = valid_materialization_basis(&predecessor, state, &accepted_paths)?;
        if state.status == "materialized" {
            let cycle_generation = state.materialized_cycle_generation.ok_or_else(|| {
                LifecycleError::Corrupt("materialized predecessor has no cycle generation".into())
            })?;
            let basis = basis.as_ref().ok_or_else(|| {
                LifecycleError::Corrupt(
                    "materialized predecessor has no canonical materialization basis".into(),
                )
            })?;
            super::sequence_materialization::validate_historical_materialization_authority(
                connection,
                workspace_id,
                &predecessor,
                cycle_generation,
                basis,
            )
            .await?;
            evidence_keys.insert((predecessor.clone(), cycle_generation));
            for receipt in &basis.predecessor_publications {
                evidence_keys.insert((
                    HierarchyPath::parse(&receipt.cycle_path)?,
                    receipt.cycle_generation,
                ));
            }
        }
        materialization_bases.insert(predecessor, basis);
    }
    let publication_evidence =
        load_publication_evidence(connection, workspace_id, &evidence_keys).await?;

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
            let Some(basis) = materialization_bases
                .get(predecessor)
                .and_then(Option::as_ref)
            else {
                available = false;
                break;
            };
            if predecessor_state.status != "materialized"
                || !basis.predecessor_publications.iter().all(|expected| {
                    HierarchyPath::parse(&expected.cycle_path).is_ok_and(|path| {
                        publication_evidence.get(&(path, expected.cycle_generation))
                            == Some(expected)
                    })
                })
            {
                available = false;
                break;
            }
            let Some(receipt) = publication_evidence
                .get(&(predecessor.clone(), cycle_generation))
                .cloned()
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
    declarations: &[StoredSequenceDeclaration],
) -> Result<BTreeMap<HierarchyPath, DeclarationState>, LifecycleError> {
    if declarations.len() > MAX_ACTIVE_DECLARATIONS {
        return Err(LifecycleError::Corrupt(
            "accepted sequence declaration bound exceeded".into(),
        ));
    }
    if declarations.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut sql = String::from(
        "SELECT cycle_path, declaration_json, status, sequence_generation, \
                sequence_digest, materialized_cycle_generation, publication_basis_json \
         FROM coordination_sequence_declaration_projection \
         WHERE workspace_id = ? AND sequence_path = ? AND cycle_path IN (",
    );
    sql.push_str(&vec!["?"; declarations.len()].join(", "));
    sql.push_str(") ORDER BY cycle_path LIMIT ?");
    let mut parameters = Vec::with_capacity(declarations.len() + 3);
    parameters.push(Value::Text(workspace_id.to_string()));
    parameters.push(Value::Text(sequence_path.to_string()));
    parameters.extend(
        declarations
            .iter()
            .map(|declaration| Value::Text(declaration.path.clone())),
    );
    parameters.push(Value::Integer(
        i64::try_from(declarations.len() + 1)
            .map_err(|_| LifecycleError::Corrupt("declaration row bound overflow".into()))?,
    ));
    let mut rows = connection.sql_query(&sql, parameters).await?;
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
    if states.len() != declarations.len() {
        return Err(LifecycleError::Corrupt(
            "accepted sequence declaration status projection is incomplete or ambiguous".into(),
        ));
    }
    Ok(states)
}

fn valid_materialization_basis(
    cycle_path: &HierarchyPath,
    state: &DeclarationState,
    accepted_paths: &BTreeSet<HierarchyPath>,
) -> Result<Option<SequenceMaterializationBasis>, LifecycleError> {
    let Some(json) = state.publication_basis_json.as_deref() else {
        return Ok(None);
    };
    let basis = match serde_json::from_str::<SequenceMaterializationBasis>(json) {
        Ok(basis) => basis,
        Err(_) => return Ok(None),
    };
    let Some(cycle_generation) = state.materialized_cycle_generation else {
        return Ok(None);
    };
    if basis.predecessor_publications.len() > MAX_SEQUENCE_EDGES {
        return Err(LifecycleError::Corrupt(
            "materialization publication evidence bound exceeded".into(),
        ));
    }
    let mut receipt_keys = BTreeSet::new();
    for receipt in &basis.predecessor_publications {
        let receipt_path = match HierarchyPath::parse(&receipt.cycle_path) {
            Ok(path) if accepted_paths.contains(&path) => path,
            _ => return Ok(None),
        };
        if !receipt_keys.insert((receipt_path, receipt.cycle_generation)) {
            return Ok(None);
        }
    }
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
        return Ok(None);
    }
    Ok((cycle_generation > 0).then_some(basis))
}

async fn load_publication_evidence(
    connection: &Connection,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    keys: &BTreeSet<PublicationEvidenceKey>,
) -> Result<PublicationEvidence, LifecycleError> {
    if keys.len() > MAX_SEQUENCE_EDGES {
        return Err(LifecycleError::Corrupt(
            "publication evidence key bound exceeded".into(),
        ));
    }
    if keys.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut sql =
        String::from("WITH requested(cycle_path, cycle_generation, project_path) AS (VALUES ");
    sql.push_str(&vec!["(?, ?, ?)"; keys.len()].join(", "));
    sql.push_str(
        ") \
         SELECT requested.cycle_path, requested.cycle_generation, \
                operation.operation_id, operation.project_path, \
                operation.snapshot_digest, operation.expected_head, \
                operation.resulting_commit, operation.prepared_digest, \
                operation.target_json, attestation.project_path, \
                attestation.publication_kind, attestation.target_json, \
                attestation.snapshot_digest, attestation.expected_head, \
                attestation.prepared_operation_digest \
         FROM requested \
         JOIN coordination_document_revisions AS revision \
           ON revision.workspace_id = ? \
          AND revision.entity_path = requested.cycle_path \
          AND revision.revision_number = requested.cycle_generation \
         JOIN coordination_snapshot_revisions AS selection \
           ON selection.revision_id = revision.revision_id \
          AND selection.entity_path = requested.cycle_path \
         JOIN coordination_planning_snapshots AS snapshot \
           ON snapshot.snapshot_id = selection.snapshot_id \
          AND snapshot.workspace_id = revision.workspace_id \
         JOIN coordination_git_operations AS operation \
           ON operation.workspace_id = revision.workspace_id \
          AND operation.project_path = requested.project_path \
          AND operation.snapshot_digest = snapshot.content_digest \
          AND operation.operation_kind = 'publication' \
          AND operation.state = 'recorded' \
         JOIN coordination_publication_attestations AS attestation \
           ON attestation.operation_id = operation.operation_id \
          AND attestation.state = 'consumed' \
         JOIN coordination_git_events AS event \
           ON event.operation_id = operation.operation_id \
          AND event.event_kind = 'publication_recorded' \
         ORDER BY requested.cycle_path, requested.cycle_generation, \
                  event.sequence, operation.operation_id \
         LIMIT ?",
    );
    let mut parameters = Vec::with_capacity(keys.len() * 3 + 2);
    for (cycle_path, cycle_generation) in keys {
        parameters.push(Value::Text(cycle_path.to_string()));
        parameters.push(Value::Integer(i64::try_from(*cycle_generation).map_err(
            |_| LifecycleError::Corrupt("publication generation exceeds storage range".into()),
        )?));
        parameters.push(Value::Text(project_ancestor(cycle_path)?.to_string()));
    }
    parameters.push(Value::Text(workspace_id.to_string()));
    parameters.push(Value::Integer(i64::try_from(keys.len() + 1).map_err(
        |_| LifecycleError::Corrupt("publication row bound overflow".into()),
    )?));
    let mut rows = connection.sql_query(&sql, parameters).await?;
    let mut evidence = BTreeMap::new();
    let mut corrupt_keys = BTreeSet::new();
    let mut row_count = 0_usize;
    while let Some(row) = rows.next().await? {
        row_count += 1;
        let cycle_path = HierarchyPath::parse(&row.get::<String>(0)?)?;
        let cycle_generation = from_i64(row.get::<i64>(1)?)?;
        let key = (cycle_path.clone(), cycle_generation);
        if !keys.contains(&key) {
            return Err(LifecycleError::Corrupt(
                "publication evidence escaped requested keys".into(),
            ));
        }
        let operation_id = row.get::<String>(2)?;
        let operation_project = row.get::<String>(3)?;
        let snapshot_digest = row.get::<String>(4)?;
        let expected_head = row.get::<String>(5)?;
        let resulting_commit = row.get::<Option<String>>(6)?;
        let prepared_digest = row.get::<String>(7)?;
        let target_json = row.get::<String>(8)?;
        let target = match serde_json::from_str::<PublicationTarget>(&target_json) {
            Ok(PublicationTarget::Push {
                remote,
                destination,
            }) if destination.as_str() == "refs/heads/main" => (remote, destination),
            Ok(_) => continue,
            Err(_) => {
                corrupt_keys.insert(key);
                continue;
            }
        };
        if operation_project != project_ancestor(&cycle_path)?.to_string()
            || row.get::<String>(9)? != operation_project
            || row.get::<String>(10)? != "push"
            || row.get::<String>(11)? != target_json
            || row.get::<String>(12)? != snapshot_digest
            || row.get::<String>(13)? != expected_head
            || row.get::<String>(14)? != prepared_digest
        {
            corrupt_keys.insert(key);
            continue;
        }
        if resulting_commit.as_deref() != Some(expected_head.as_str()) {
            continue;
        }
        let receipt = PredecessorPublicationReceipt {
            cycle_path: cycle_path.to_string(),
            cycle_generation,
            publication_receipt_id: operation_id,
            remote: target.0.as_str().to_owned(),
            remote_main_commit: expected_head,
        };
        if evidence.insert(key, receipt).is_some() {
            return Err(LifecycleError::Corrupt(
                "publication evidence is ambiguous".into(),
            ));
        }
    }
    if corrupt_keys.iter().any(|key| evidence.contains_key(key)) {
        return Err(LifecycleError::Corrupt(
            "publication evidence is corrupt".into(),
        ));
    }
    if row_count > keys.len() {
        return Err(LifecycleError::Corrupt(
            "publication evidence row bound exceeded".into(),
        ));
    }
    Ok(evidence)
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
        framing: "pisct:coordination:sequence-availability:v1",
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
pub(in crate::coordination) mod tests {
    use std::collections::BTreeSet;
    use turso::Value;

    use super::{SequenceMaterializationBasis, availability_digest};

    use crate::coordination::{
        domain::{
            CanonicalRepositoryRoot, DocumentId, DocumentRevisionId, EntityId, EventId,
            FrozenWorkspaceAuthority, GitOperationId, PlanningSnapshotId, RepositoryId,
            WorkspaceId, WorkspaceIncarnationId, WorkspaceProvenanceKey,
        },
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

    use crate::coordination::{
        lifecycle::sequence_materialization::AuthoredCycleMaterialization,
        role::{
            CoordinatorCreateReference, FrozenSpecificationSectionTarget,
            control_contract::{CycleMaterializedOperation, PredecessorPublicationInput},
        },
    };

    pub(in crate::coordination) async fn verify_cycle_materialization_consumes_exact_reviewed_availability()
     {
        let fixture = AvailabilityFixture::new(&[]).await;
        let (actor, cursor) = fixture.install_materialization_authority().await;
        let available = fixture
            .store
            .sequence_availability(&fixture.workspace_id, &fixture.sequence)
            .await
            .unwrap()
            .into_iter()
            .next()
            .expect("ready cycle");
        let command = AuthoredCycleMaterialization {
            actor_workspace: actor.provenance_key.clone(),
            path: HierarchyPath::parse(&available.declaration.path).unwrap(),
            expected_workspace_cursor: cursor,
            authorization: CoordinatorCreateReference {
                session_id: uuid::Uuid::now_v7().to_string(),
                project_path: fixture.sequence.to_string(),
                generation: available.sequence_generation,
                context_digest: available.sequence_digest.clone(),
            },
            sequence_path: fixture.sequence.clone(),
            sequence_generation: available.sequence_generation,
            sequence_digest: available.sequence_digest,
            predecessor_publications: available
                .predecessor_publications
                .into_iter()
                .map(|receipt| PredecessorPublicationInput {
                    cycle_path: receipt.cycle_path,
                    cycle_generation: receipt.cycle_generation,
                    publication_receipt_id: receipt.publication_receipt_id,
                    remote: receipt.remote,
                    remote_main_commit: receipt.remote_main_commit,
                })
                .collect(),
            availability_digest: available.availability_digest,
        };
        fixture
            .reserve_materialization_identity(&actor, &command.path.to_string(), cursor)
            .await;
        let receipt = fixture
            .store
            .materialize_cycle(command.clone(), actor.clone(), actor.clone())
            .await
            .expect("materialize reviewed cycle");
        assert_eq!(
            receipt.operation,
            CycleMaterializedOperation::CycleMaterialized
        );
        assert_eq!(receipt.workspace_cursor, cursor.get() + 1);
        assert!(!fixture.ready_paths().await.contains(&receipt.path));
        let second_path = fixture
            .ready_paths()
            .await
            .into_iter()
            .next()
            .expect("independent reviewed cycle remains ready");
        let second_cursor =
            crate::coordination::domain::WorkspaceAllocationCursor::new(receipt.workspace_cursor)
                .unwrap();
        fixture
            .reserve_materialization_identity(&actor, &second_path, second_cursor)
            .await;
        let second = fixture.materialization_command(&actor, second_cursor).await;
        assert_eq!(second.path.to_string(), second_path);
        fixture
            .store
            .materialize_cycle(second, actor.clone(), actor.clone())
            .await
            .expect("later independent materialization progress");

        let retry = fixture
            .store
            .materialize_cycle(command, actor.clone(), actor)
            .await
            .expect("exact historical materialization retry after later progress");
        assert_eq!(
            serde_json::to_vec(&retry).unwrap(),
            serde_json::to_vec(&receipt).unwrap()
        );
    }

    pub(in crate::coordination) async fn verify_materialization_retry_rollback_and_stale_basis_are_atomic()
     {
        use crate::coordination::transaction_boundary::{
            InterruptionPoint, MutationClassification, with_interruption,
        };

        let fixture = AvailabilityFixture::new(&[]).await;
        let (actor, cursor) = fixture.install_materialization_authority().await;
        let command = fixture.materialization_command(&actor, cursor).await;
        let interrupted = with_interruption(
            MutationClassification::LifecycleCycleMaterialized,
            InterruptionPoint::BeforeCommit,
            fixture
                .store
                .materialize_cycle(command.clone(), actor.clone(), actor.clone()),
        )
        .await;
        assert!(interrupted.is_err());
        assert!(
            fixture
                .ready_paths()
                .await
                .contains(&command.path.to_string())
        );
        assert_eq!(fixture.workspace_cursor().await, cursor.get());
        assert_eq!(fixture.entity_count(&command.path).await, 0);

        let mut stale = command.clone();
        stale.availability_digest = digest('8');
        assert!(
            fixture
                .store
                .materialize_cycle(stale, actor.clone(), actor.clone())
                .await
                .is_err()
        );
        assert_eq!(fixture.workspace_cursor().await, cursor.get());
        assert_eq!(fixture.entity_count(&command.path).await, 0);

        let lost_ack = with_interruption(
            MutationClassification::LifecycleCycleMaterialized,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
            fixture
                .store
                .materialize_cycle(command.clone(), actor.clone(), actor.clone()),
        )
        .await;
        assert!(lost_ack.is_err());
        let recovered = fixture
            .store
            .materialize_cycle(command, actor.clone(), actor)
            .await
            .expect("recover commit before acknowledgement");
        assert_eq!(recovered.workspace_cursor, cursor.get() + 1);
    }

    pub(in crate::coordination) async fn verify_live_retry_rejects_corrupt_materialization_authority_without_mutation()
     {
        for corruption in [
            "result",
            "payload",
            "command",
            "entity_identity",
            "declaration_projection",
            "graph_receipt",
            "graph_projection",
            "workspace_incarnation",
        ] {
            let fixture = AvailabilityFixture::new(&[]).await;
            let (actor, cursor) = fixture.install_materialization_authority().await;
            let command = fixture.materialization_command(&actor, cursor).await;
            fixture
                .store
                .materialize_cycle(command.clone(), actor.clone(), actor.clone())
                .await
                .expect("initial materialization");
            fixture.corrupt_retry_authority(corruption).await;
            let before = fixture.materialization_state(&command.path).await;
            let error = fixture
                .store
                .materialize_cycle(command.clone(), actor.clone(), actor.clone())
                .await
                .expect_err("corrupt live materialization retry must fail closed");
            assert!(
                error.to_string().contains("corrupt"),
                "{corruption} returned the wrong error: {error}"
            );
            assert_eq!(
                fixture.materialization_state(&command.path).await,
                before,
                "{corruption} retry changed materialization state"
            );
        }
    }

    pub(in crate::coordination) async fn verify_dependent_materialization_requires_immutable_predecessor_authority()
     {
        for corruption in [
            "missing_event",
            "duplicate_event",
            "event_command",
            "event_payload",
            "allocation",
            "entity_identity",
            "document_identity",
            "declaration_projection",
            "graph_receipt",
            "graph_projection",
        ] {
            let (fixture, actor, dependent) = dependent_materialization_fixture().await;
            fixture.corrupt_historical_authority(corruption).await;

            let error = fixture
                .store
                .sequence_availability(&fixture.workspace_id, &fixture.sequence)
                .await
                .expect_err("corrupt predecessor authority must expose no dependent");
            assert!(
                error.to_string().contains("corrupt"),
                "{corruption} returned the wrong inspection error: {error}"
            );
            let before = fixture.materialization_write_census(&dependent.path).await;
            let error = fixture
                .store
                .materialize_cycle(dependent.clone(), actor.clone(), actor)
                .await
                .expect_err("corrupt predecessor authority must block materialization");
            assert!(
                error.to_string().contains("corrupt"),
                "{corruption} returned the wrong materialization error: {error}"
            );
            assert_eq!(
                fixture.materialization_write_census(&dependent.path).await,
                before,
                "{corruption} changed dependent materialization state"
            );
        }

        let (fixture, actor, dependent) = dependent_materialization_fixture().await;
        fixture.retarget_project_execution().await;
        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C02")]);
        fixture
            .store
            .materialize_cycle(dependent, actor.clone(), actor)
            .await
            .expect_err("current dependent actor binding is independently enforced");
    }

    pub(in crate::coordination) async fn verify_predecessor_authority_survives_workspace_incarnation_refresh()
     {
        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;
        let (old_actor, cursor) = fixture.install_materialization_authority().await;
        let predecessor = fixture.materialization_command(&old_actor, cursor).await;
        let predecessor_receipt = fixture
            .store
            .materialize_cycle(predecessor.clone(), old_actor.clone(), old_actor.clone())
            .await
            .expect("authoritative predecessor materialization");
        fixture.record_push("C01", 1).await;

        let predecessor_before = fixture
            .materialization_write_census(&predecessor.path)
            .await;
        let (current_actor, current_cursor) = fixture.refresh_workspace_incarnation().await;
        assert_eq!(current_cursor.get(), predecessor_receipt.workspace_cursor);

        let retry_error = fixture
            .store
            .materialize_cycle(predecessor, old_actor.clone(), old_actor)
            .await
            .expect_err("old-incarnation receipt retry must remain stale");
        assert!(
            retry_error.to_string().contains("stale")
                || retry_error.to_string().contains("authorized"),
            "old-incarnation retry returned the wrong error: {retry_error}"
        );
        assert_eq!(
            fixture
                .materialization_write_census(&HierarchyPath::parse(&fixture.cycle("C01")).unwrap())
                .await,
            predecessor_before,
            "old-incarnation retry changed predecessor materialization state"
        );

        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C02")]);
        fixture
            .reserve_materialization_identity(&current_actor, &fixture.cycle("C02"), current_cursor)
            .await;
        let dependent = fixture
            .materialization_command_for(&current_actor, current_cursor, &fixture.cycle("C02"))
            .await;
        fixture
            .store
            .materialize_cycle(dependent, current_actor.clone(), current_actor)
            .await
            .expect("successor materialization after workspace incarnation refresh");
    }

    pub(in crate::coordination) async fn verify_published_predecessor_role_replay_uses_restored_git_basis()
     {
        use crate::coordination::transaction_boundary::{
            MutationClassification, MutationProcedure, begin_mutation,
        };

        let (fixture, actor, dependent) = dependent_materialization_fixture().await;
        let receipt = fixture
            .store
            .materialize_cycle(dependent.clone(), actor.clone(), actor.clone())
            .await
            .expect("dependent materialization with published predecessor");
        let exact_role = fixture.store.role_projection_bytes().await.unwrap();
        let exact_sequence = crate::coordination::sequence_storage::projection_snapshot_bytes(
            &fixture.store.database.connect().unwrap(),
        )
        .await
        .unwrap();
        let exact_review =
            crate::coordination::review_graph_storage::projection_bytes(&fixture.store.database)
                .await
                .unwrap();
        let git_projection = crate::coordination::git_journal::projection_snapshot(
            &fixture.store.database.connect().unwrap(),
        )
        .await
        .unwrap();
        let exact_git = git_projection.canonical_bytes().unwrap();
        let role_events = super::super::read_role_events(&fixture.store.database)
            .await
            .unwrap();

        let mut connection = fixture.store.database.connect().unwrap();
        let transaction = begin_mutation(
            &mut connection,
            MutationProcedure::RebuildProjections,
            MutationClassification::RebuildProjections,
        )
        .await
        .unwrap();
        crate::coordination::transaction_boundary::enter_projection_rebuild_guard(&transaction)
            .await
            .unwrap();
        crate::coordination::review_graph_storage::clear_for_rebuild(&transaction)
            .await
            .unwrap();
        transaction
            .sql_execute_batch(
                "DELETE FROM coordination_document_projection
                   WHERE entity_id IN (
                       SELECT entity_id FROM coordination_entity_projection
                       WHERE canonical_path IN ('P09/I01/S01/C01', 'P09/I01/S01/C02')
                   );
                 DELETE FROM coordination_entity_projection
                   WHERE canonical_path IN ('P09/I01/S01/C01', 'P09/I01/S01/C02');
                 UPDATE coordination_sequence_declaration_projection
                    SET status = 'declared', materialized_cycle_generation = NULL,
                        publication_basis_json = NULL, last_event_sequence = 1;
                 UPDATE coordination_workspace_cursor SET cursor = 4;
                 DELETE FROM coordination_role_projection_metadata;
                 DELETE FROM coordination_publication_attestations;
                 DELETE FROM coordination_git_operation_files;
                 DELETE FROM coordination_git_operations;
                 DELETE FROM coordination_git_span_commits;
                 DELETE FROM coordination_git_spans;
                 DELETE FROM coordination_assignments;
                 DELETE FROM coordination_git_bases;
                 DELETE FROM coordination_git_worktrees;",
            )
            .await
            .unwrap();
        crate::coordination::review_graph_storage::rebuild_all(&transaction)
            .await
            .unwrap();
        crate::coordination::git_journal::apply_snapshot(&transaction, git_projection)
            .await
            .unwrap();
        super::super::apply_role_events(&transaction, role_events)
            .await
            .expect("role replay sees restored predecessor publication");
        super::super::apply_role_assignment_digests(&transaction)
            .await
            .unwrap();
        crate::coordination::transaction_boundary::leave_projection_rebuild_guard(&transaction)
            .await
            .unwrap();
        transaction.commit().await.unwrap();

        assert_eq!(
            fixture.store.role_projection_bytes().await.unwrap(),
            exact_role
        );
        assert_eq!(
            crate::coordination::sequence_storage::projection_snapshot_bytes(
                &fixture.store.database.connect().unwrap(),
            )
            .await
            .unwrap(),
            exact_sequence
        );
        assert_eq!(
            crate::coordination::review_graph_storage::projection_bytes(&fixture.store.database)
                .await
                .unwrap(),
            exact_review
        );
        assert_eq!(
            crate::coordination::git_journal::projection_snapshot(
                &fixture.store.database.connect().unwrap(),
            )
            .await
            .unwrap()
            .canonical_bytes()
            .unwrap(),
            exact_git
        );
        assert_eq!(
            fixture
                .store
                .materialize_cycle(dependent, actor.clone(), actor)
                .await
                .expect("exact dependent retry after role replay"),
            receipt
        );
    }

    async fn dependent_materialization_fixture() -> (
        AvailabilityFixture,
        FrozenWorkspaceAuthority,
        AuthoredCycleMaterialization,
    ) {
        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;
        let (actor, cursor) = fixture.install_materialization_authority().await;
        let predecessor = fixture.materialization_command(&actor, cursor).await;
        let predecessor_receipt = fixture
            .store
            .materialize_cycle(predecessor, actor.clone(), actor.clone())
            .await
            .expect("authoritative predecessor materialization");
        fixture.record_push("C01", 1).await;
        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C02")]);
        let dependent_cursor = crate::coordination::domain::WorkspaceAllocationCursor::new(
            predecessor_receipt.workspace_cursor,
        )
        .unwrap();
        fixture
            .reserve_materialization_identity(&actor, &fixture.cycle("C02"), dependent_cursor)
            .await;
        let dependent = fixture
            .materialization_command(&actor, dependent_cursor)
            .await;
        (fixture, actor, dependent)
    }

    pub(in crate::coordination) async fn verify_materialization_receipt_requires_current_incarnation_and_project_binding()
     {
        let fixture = AvailabilityFixture::new(&[]).await;
        let (actor, cursor) = fixture.install_materialization_authority().await;
        let command = fixture.materialization_command(&actor, cursor).await;
        let receipt = fixture
            .store
            .materialize_cycle(command.clone(), actor.clone(), actor.clone())
            .await
            .expect("initial materialization");
        let current_retry = fixture
            .store
            .materialize_cycle(command.clone(), actor.clone(), actor.clone())
            .await
            .expect("current-incarnation exact retry");
        assert_eq!(
            serde_json::to_vec(&current_retry).unwrap(),
            serde_json::to_vec(&receipt).unwrap()
        );

        fixture.retarget_project_execution().await;
        let before = fixture.materialization_state(&command.path).await;
        let error = fixture
            .store
            .materialize_cycle(command, actor.clone(), actor)
            .await
            .expect_err("receipt from revoked project binding must not return");
        assert!(
            error.to_string().contains("authorized") || error.to_string().contains("stale"),
            "revoked binding returned the wrong error: {error}"
        );
        assert_eq!(
            fixture
                .materialization_state(&HierarchyPath::parse("P09/I01/S01/C01").unwrap())
                .await,
            before
        );
    }

    pub(in crate::coordination) async fn verify_materialization_preflight_enforces_exact_one_mib_boundaries_before_mutation()
     {
        use crate::coordination::{
            lifecycle::{LifecycleError, sequence_materialization as materialization},
            role::control_contract::MAX_PUBLIC_PAYLOAD_BYTES,
        };

        let fixture = AvailabilityFixture::new(&[]).await;
        let (actor, cursor) = fixture.install_materialization_authority().await;
        let base = fixture.materialization_command(&actor, cursor).await;

        for size in [
            MAX_PUBLIC_PAYLOAD_BYTES - 1,
            MAX_PUBLIC_PAYLOAD_BYTES,
            MAX_PUBLIC_PAYLOAD_BYTES + 1,
        ] {
            let command = materialization_command_with_request_bytes(base.clone(), size);
            assert_eq!(
                materialization::canonical_request_bytes(&command).unwrap(),
                size
            );
            let result = materialization::preflight_request(&command);
            if size <= MAX_PUBLIC_PAYLOAD_BYTES {
                result.expect("at-or-below-limit request preflight");
            } else {
                assert!(matches!(
                    result,
                    Err(LifecycleError::MaterializationRequestTooLarge {
                        maximum: MAX_PUBLIC_PAYLOAD_BYTES,
                        observed
                    }) if observed == size
                ));
            }
        }
        for size in [
            MAX_PUBLIC_PAYLOAD_BYTES - 1,
            MAX_PUBLIC_PAYLOAD_BYTES,
            MAX_PUBLIC_PAYLOAD_BYTES + 1,
        ] {
            let command = materialization_command_with_result_bytes(base.clone(), &actor, size);
            let result =
                materialization::materialization_result_for_test(&command, &actor, &actor).unwrap();
            let preflight = materialization::preflight_result(&result);
            if size <= MAX_PUBLIC_PAYLOAD_BYTES {
                preflight.expect("at-or-below-limit result preflight");
            } else {
                assert!(matches!(
                    preflight,
                    Err(LifecycleError::MaterializationResponseTooLarge {
                        maximum: MAX_PUBLIC_PAYLOAD_BYTES,
                        observed
                    }) if observed == size
                ));
            }
        }

        let oversized =
            materialization_command_with_request_bytes(base.clone(), MAX_PUBLIC_PAYLOAD_BYTES + 1);
        let before = fixture.unmaterialized_state(&base.path).await;
        let error = fixture
            .store
            .materialize_cycle(oversized, actor.clone(), actor.clone())
            .await
            .expect_err("oversized request");
        assert!(matches!(
            error,
            LifecycleError::MaterializationRequestTooLarge { .. }
        ));
        assert_eq!(fixture.unmaterialized_state(&base.path).await, before);

        let response_oversized = materialization_command_with_result_bytes(
            base.clone(),
            &actor,
            MAX_PUBLIC_PAYLOAD_BYTES + 1,
        );
        assert!(
            materialization::canonical_request_bytes(&response_oversized).unwrap()
                <= MAX_PUBLIC_PAYLOAD_BYTES,
            "response-overflow fixture must retain an admissible request"
        );
        let error = fixture
            .store
            .materialize_cycle(response_oversized, actor.clone(), actor.clone())
            .await
            .expect_err("oversized response");
        assert!(matches!(
            error,
            LifecycleError::MaterializationResponseTooLarge { .. }
        ));
        assert_eq!(fixture.unmaterialized_state(&base.path).await, before);

        let receipt = fixture
            .store
            .materialize_cycle(base.clone(), actor.clone(), actor.clone())
            .await
            .expect("valid retry after oversized attempts");
        let retry = fixture
            .store
            .materialize_cycle(base, actor.clone(), actor)
            .await
            .expect("exact current-incarnation retry");
        assert_eq!(
            serde_json::to_vec(&retry).unwrap(),
            serde_json::to_vec(&receipt).unwrap()
        );
    }

    fn materialization_command_with_request_bytes(
        mut command: AuthoredCycleMaterialization,
        target: usize,
    ) -> AuthoredCycleMaterialization {
        command.predecessor_publications = vec![PredecessorPublicationInput {
            cycle_path: "P09/I01/S01/C99".into(),
            cycle_generation: 1,
            publication_receipt_id: EventId::generate().to_string(),
            remote: "x".into(),
            remote_main_commit: "a".repeat(40),
        }];
        let current =
            crate::coordination::lifecycle::sequence_materialization::canonical_request_bytes(
                &command,
            )
            .unwrap();
        assert!(current <= target);
        command.predecessor_publications[0]
            .remote
            .push_str(&"x".repeat(target - current));
        command
    }

    fn materialization_command_with_result_bytes(
        mut command: AuthoredCycleMaterialization,
        actor: &FrozenWorkspaceAuthority,
        target: usize,
    ) -> AuthoredCycleMaterialization {
        command.predecessor_publications = vec![PredecessorPublicationInput {
            cycle_path: "P09/I01/S01/C99".into(),
            cycle_generation: 1,
            publication_receipt_id: EventId::generate().to_string(),
            remote: "x".into(),
            remote_main_commit: "a".repeat(40),
        }];
        let current =
            crate::coordination::lifecycle::sequence_materialization::canonical_result_bytes(
                &command, actor, actor,
            )
            .unwrap();
        assert!(current <= target);
        command.predecessor_publications[0]
            .remote
            .push_str(&"x".repeat(target - current));
        assert_eq!(
            crate::coordination::lifecycle::sequence_materialization::canonical_result_bytes(
                &command, actor, actor
            )
            .unwrap(),
            target
        );
        command
    }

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
        fixture.corrupt_projection_materialization("C01", 2).await;
        fixture.record_push("C01", 1).await;
        assert!(fixture.availability_error().await.contains("corrupt"));

        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;
        fixture.materialize("C01", 1).await;
        fixture.record_push("C01", 1).await;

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
        let canonical_basis = fixture.materialization_basis("C01").await;
        fixture.set_materialization_basis("C01", "{}").await;
        assert!(fixture.availability_error().await.contains("corrupt"));

        fixture
            .set_materialization_basis("C01", &canonical_basis)
            .await;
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

    #[tokio::test]
    async fn availability_bounds_history_to_the_accepted_graph() {
        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;
        fixture.insert_removed_declaration_history(300).await;
        fixture.insert_unrelated_publication_attempts(300).await;
        fixture.materialize("C01", 1).await;
        fixture.record_push("C01", 1).await;

        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C02")]);
        assert_eq!(fixture.ready_paths().await, [fixture.cycle("C02")]);
    }

    #[tokio::test]
    async fn availability_rejects_ambiguous_exact_publication_receipts() {
        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;
        fixture.materialize("C01", 1).await;
        fixture.record_push("C01", 1).await;
        fixture.record_push("C01", 1).await;

        let error = fixture
            .store
            .sequence_availability(&fixture.workspace_id, &fixture.sequence)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("publication evidence is ambiguous")
        );
    }

    #[tokio::test]
    async fn availability_rejects_corrupt_matching_publication_evidence() {
        let fixture = AvailabilityFixture::new(&[("C02", "C01")]).await;
        fixture.materialize("C01", 1).await;
        fixture.record_push("C01", 1).await;
        let corrupt_operation = fixture.record_push("C01", 1).await;
        fixture
            .set_attestation_field_for(
                &corrupt_operation,
                "prepared_operation_digest",
                &digest('8'),
            )
            .await;

        let error = fixture
            .store
            .sequence_availability(&fixture.workspace_id, &fixture.sequence)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("publication evidence is corrupt")
        );
    }

    struct AvailabilityFixture {
        store: CoordinationStore,
        workspace_id: WorkspaceId,
        sequence: HierarchyPath,
        digest: String,
        target_json: String,
        operation_id: String,
    }

    struct SpecificationDocumentFixture {
        path: String,
        document_id: String,
        section_id: String,
        generation: u64,
        basis_digest: String,
        section_digest: String,
        revision_path: String,
    }

    impl SpecificationDocumentFixture {
        fn new() -> Self {
            Self {
                path: "P09".to_owned(),
                document_id: "01991f29-7c00-7000-8000-000000000002".to_owned(),
                section_id: "01991f29-7c00-7000-8000-000000000001".to_owned(),
                generation: 1,
                basis_digest: crate::coordination::sha256::digest_hex(
                    b"availability specification document fixture",
                ),
                section_digest: crate::coordination::sha256::digest_hex(
                    b"availability specification section fixture",
                ),
                revision_path: "P09/V01".to_owned(),
            }
        }

        fn bound_target(&self) -> FrozenSpecificationSectionTarget {
            FrozenSpecificationSectionTarget {
                revision_path: self.revision_path.clone(),
                section_id: self.section_id.clone(),
                path: Some(self.path.clone()),
                document_id: Some(self.document_id.clone()),
                generation: Some(self.generation),
                basis_digest: Some(self.basis_digest.clone()),
                section_digest: Some(self.section_digest.clone()),
            }
        }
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
            let specification_document = SpecificationDocumentFixture::new();
            let declarations = declaration_names
                .iter()
                .map(|name| {
                    declaration(
                        &format!("{sequence}/{name}"),
                        specification_document.bound_target(),
                    )
                })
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

        async fn availability_error(&self) -> String {
            self.store
                .sequence_availability(&self.workspace_id, &self.sequence)
                .await
                .expect_err("corrupt availability authority")
                .to_string()
        }

        async fn install_materialization_authority(
            &self,
        ) -> (
            FrozenWorkspaceAuthority,
            crate::coordination::domain::WorkspaceAllocationCursor,
        ) {
            let connection = self.store.database.connect().unwrap();
            let mut existing = connection
                .sql_query(
                    "SELECT runtime.incarnation, runtime.provenance_key,
                            runtime.canonical_repository, cursor.cursor
                     FROM coordination_workspace_runtime runtime
                     JOIN coordination_workspace_cursor cursor
                       ON cursor.workspace_id = runtime.workspace_id
                      AND cursor.incarnation = runtime.incarnation
                     WHERE runtime.workspace_id = ? LIMIT 2",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            if let Some(row) = existing.next().await.unwrap() {
                let authority = FrozenWorkspaceAuthority {
                    workspace_id: self.workspace_id.clone(),
                    incarnation: WorkspaceIncarnationId::parse(row.get::<String>(0).unwrap())
                        .unwrap(),
                    provenance_key: WorkspaceProvenanceKey::parse(row.get::<String>(1).unwrap())
                        .unwrap(),
                    canonical_repository: CanonicalRepositoryRoot::normalize(
                        row.get::<String>(2).unwrap(),
                    )
                    .unwrap(),
                };
                let cursor = crate::coordination::domain::WorkspaceAllocationCursor::new(
                    u64::try_from(row.get::<i64>(3).unwrap()).unwrap(),
                )
                .unwrap();
                assert!(existing.next().await.unwrap().is_none());
                return (authority, cursor);
            }
            let incarnation = WorkspaceIncarnationId::generate();
            let repository =
                CanonicalRepositoryRoot::normalize("/tmp/pisct-materialization").unwrap();
            let provenance = WorkspaceProvenanceKey::for_repository(&repository);
            let cursor = crate::coordination::domain::WorkspaceAllocationCursor::new(4).unwrap();
            let allocation_event_id = EventId::generate();
            connection
                .sql_execute(
                    "INSERT INTO coordination_workspace_runtime (
                        workspace_id, provenance_key, incarnation, canonical_repository, display_label
                     ) VALUES (?, ?, ?, ?, 'materialization-test')",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(provenance.to_string()),
                        Value::Text(incarnation.to_string()),
                        Value::Text(repository.as_str().to_owned()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_events (
                        sequence, event_id, workspace_sequence, workspace_id, incarnation,
                        allocation_cursor, command_id, kind, subject_path,
                        command_json, payload_json
                     ) VALUES (
                        (SELECT COALESCE(MAX(sequence), 0) + 1 FROM coordination_events),
                        ?, 1, ?, ?, ?, ?, 'bootstrap_imported', NULL, '{}', '{}'
                     )",
                    vec![
                        Value::Text(allocation_event_id.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(incarnation.to_string()),
                        Value::Integer(cursor.as_sql()),
                        Value::Text(EventId::generate().to_string()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_workspace_cursor (
                        workspace_id, incarnation, cursor, last_event_id
                     ) VALUES (?, ?, ?, ?)",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(incarnation.to_string()),
                        Value::Integer(cursor.as_sql()),
                        Value::Text(allocation_event_id.to_string()),
                    ],
                )
                .await
                .unwrap();
            let project = EntityId::generate();
            let initiative = EntityId::generate();
            let sequence = EntityId::generate();
            for (entity, parent, kind, owner, path) in [
                (&project, None, "project", "workspace".to_owned(), "P09"),
                (
                    &initiative,
                    Some(&project),
                    "initiative",
                    project.to_string(),
                    "P09/I01",
                ),
                (
                    &sequence,
                    Some(&initiative),
                    "sequence",
                    initiative.to_string(),
                    "P09/I01/S01",
                ),
            ] {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_entity_projection (
                        entity_id, workspace_id, kind, parent_entity_id, owner_key,
                        canonical_path, numeric_code, title, archived, last_sequence
                     ) VALUES (?, ?, ?, ?, ?, ?, 1, 'Test', 0, 1)",
                        vec![
                            Value::Text(entity.to_string()),
                            Value::Text(self.workspace_id.to_string()),
                            Value::Text(kind.to_owned()),
                            parent.map_or(Value::Null, |value| Value::Text(value.to_string())),
                            Value::Text(owner),
                            Value::Text(path.to_owned()),
                        ],
                    )
                    .await
                    .unwrap();
            }
            connection
                .sql_execute(
                    "INSERT INTO coordination_allocation_history (
                        workspace_id, incarnation, owner_key, owner_entity_id, entity_id,
                        kind, numeric_code, canonical_path, disposition, event_id, cursor
                     ) VALUES (?, ?, 'workspace', NULL, ?, 'project', 9, 'P09',
                        'active', ?, ?)",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(incarnation.to_string()),
                        Value::Text(project.to_string()),
                        Value::Text(allocation_event_id.to_string()),
                        Value::Integer(cursor.as_sql()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_project_repository_projection (
                        project_entity_id, repository_id, execution_workspace_id,
                        execution_incarnation, execution_provenance_key
                     ) VALUES (?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(project.to_string()),
                        Value::Text(RepositoryId::generate().to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(incarnation.to_string()),
                        Value::Text(provenance.to_string()),
                    ],
                )
                .await
                .unwrap();
            let authority = FrozenWorkspaceAuthority {
                workspace_id: self.workspace_id.clone(),
                incarnation,
                provenance_key: provenance,
                canonical_repository: repository,
            };
            (authority, cursor)
        }

        async fn materialization_command(
            &self,
            actor: &FrozenWorkspaceAuthority,
            cursor: crate::coordination::domain::WorkspaceAllocationCursor,
        ) -> AuthoredCycleMaterialization {
            let path = self
                .store
                .sequence_availability(&self.workspace_id, &self.sequence)
                .await
                .unwrap()
                .into_iter()
                .next()
                .unwrap()
                .declaration
                .path;
            self.reserve_materialization_identity(actor, &path, cursor)
                .await;
            self.materialization_command_for(actor, cursor, &path).await
        }

        async fn materialization_command_for(
            &self,
            actor: &FrozenWorkspaceAuthority,
            cursor: crate::coordination::domain::WorkspaceAllocationCursor,
            path: &str,
        ) -> AuthoredCycleMaterialization {
            let available = self
                .store
                .sequence_availability(&self.workspace_id, &self.sequence)
                .await
                .unwrap()
                .into_iter()
                .find(|candidate| candidate.declaration.path == path)
                .expect("requested cycle availability");
            AuthoredCycleMaterialization {
                actor_workspace: actor.provenance_key.clone(),
                path: HierarchyPath::parse(&available.declaration.path).unwrap(),
                expected_workspace_cursor: cursor,
                authorization: CoordinatorCreateReference {
                    session_id: uuid::Uuid::now_v7().to_string(),
                    project_path: self.sequence.to_string(),
                    generation: available.sequence_generation,
                    context_digest: available.sequence_digest.clone(),
                },
                sequence_path: self.sequence.clone(),
                sequence_generation: available.sequence_generation,
                sequence_digest: available.sequence_digest,
                predecessor_publications: available
                    .predecessor_publications
                    .into_iter()
                    .map(|receipt| PredecessorPublicationInput {
                        cycle_path: receipt.cycle_path,
                        cycle_generation: receipt.cycle_generation,
                        publication_receipt_id: receipt.publication_receipt_id,
                        remote: receipt.remote,
                        remote_main_commit: receipt.remote_main_commit,
                    })
                    .collect(),
                availability_digest: available.availability_digest,
            }
        }

        async fn reserve_materialization_identity(
            &self,
            actor: &FrozenWorkspaceAuthority,
            path: &str,
            cursor: crate::coordination::domain::WorkspaceAllocationCursor,
        ) {
            let connection = self.store.database.connect().unwrap();
            let mut existing = connection
                .sql_query(
                    "SELECT COUNT(*) FROM coordination_allocation_history
                     WHERE workspace_id = ? AND incarnation = ? AND canonical_path = ?",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(actor.incarnation.to_string()),
                        Value::Text(path.to_owned()),
                    ],
                )
                .await
                .unwrap();
            if existing
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<i64>(0)
                .unwrap()
                == 1
            {
                return;
            }
            let mut parent_rows = connection
                .sql_query(
                    "SELECT entity_id FROM coordination_entity_projection
                     WHERE workspace_id = ? AND canonical_path = ? AND kind = 'sequence'",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.sequence.to_string()),
                    ],
                )
                .await
                .unwrap();
            let parent = parent_rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap();
            assert!(parent_rows.next().await.unwrap().is_none());
            let numeric_code = path
                .rsplit_once('C')
                .and_then(|(_, code)| code.parse::<i64>().ok())
                .expect("canonical cycle numeric code");
            connection
                .sql_execute(
                    "INSERT INTO coordination_allocation_history (
                        workspace_id, incarnation, owner_key, owner_entity_id, entity_id,
                        kind, numeric_code, canonical_path, disposition, event_id, cursor
                     ) VALUES (?, ?, ?, ?, ?, 'cycle', ?, ?, 'active', ?, ?)",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(actor.incarnation.to_string()),
                        Value::Text(parent.clone()),
                        Value::Text(parent),
                        Value::Text(EntityId::generate().to_string()),
                        Value::Integer(numeric_code),
                        Value::Text(path.to_owned()),
                        Value::Text(EventId::generate().to_string()),
                        Value::Integer(cursor.as_sql()),
                    ],
                )
                .await
                .unwrap();
        }

        async fn workspace_cursor(&self) -> u64 {
            let connection = self.store.database.connect().unwrap();
            let mut rows = connection
                .sql_query(
                    "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
        }

        async fn entity_count(&self, path: &HierarchyPath) -> u64 {
            let connection = self.store.database.connect().unwrap();
            let mut rows = connection
                .sql_query(
                    "SELECT COUNT(*) FROM coordination_entity_projection
                     WHERE workspace_id = ? AND canonical_path = ?",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(path.to_string()),
                    ],
                )
                .await
                .unwrap();
            u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
        }

        async fn materialization_state(&self, path: &HierarchyPath) -> (u64, u64, String, String) {
            let connection = self.store.database.connect().unwrap();
            let mut role_rows = connection
                .sql_query(
                    "SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            let role_count = u64::try_from(
                role_rows
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<i64>(0)
                    .unwrap(),
            )
            .unwrap();
            let mut declaration_rows = connection
                .sql_query(
                    "SELECT status || ':' || COALESCE(publication_basis_json, '')
                     FROM coordination_sequence_declaration_projection
                     WHERE workspace_id = ? AND cycle_path = ?",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(path.to_string()),
                    ],
                )
                .await
                .unwrap();
            let declaration = declaration_rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap();
            let mut graph_rows = connection
                .sql_query(
                    "SELECT result_json FROM coordination_cycle_materialization_projection
                     WHERE workspace_id = ? AND cycle_path = ?",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(path.to_string()),
                    ],
                )
                .await
                .unwrap();
            let graph = graph_rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap();
            (
                self.workspace_cursor().await,
                role_count,
                declaration,
                graph,
            )
        }

        async fn unmaterialized_state(&self, path: &HierarchyPath) -> (u64, u64, u64, u64, String) {
            let connection = self.store.database.connect().unwrap();
            let mut event_rows = connection
                .sql_query(
                    "SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            let events = u64::try_from(
                event_rows
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<i64>(0)
                    .unwrap(),
            )
            .unwrap();
            let mut receipt_rows = connection
                .sql_query(
                    "SELECT COUNT(*) FROM coordination_review_graph_operation_receipts
                     WHERE workspace_id = ?",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            let receipts = u64::try_from(
                receipt_rows
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<i64>(0)
                    .unwrap(),
            )
            .unwrap();
            let mut allocation_rows = connection
                .sql_query(
                    "SELECT COUNT(*) FROM coordination_allocation_history
                     WHERE workspace_id = ?",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            let allocations = u64::try_from(
                allocation_rows
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<i64>(0)
                    .unwrap(),
            )
            .unwrap();
            let entities = self.entity_count(path).await;
            let ready = self.ready_paths().await.join(",");
            (
                events,
                receipts,
                allocations,
                entities,
                format!("{}:{ready}", self.workspace_cursor().await),
            )
        }

        async fn materialization_write_census(
            &self,
            path: &HierarchyPath,
        ) -> (u64, u64, u64, u64, String) {
            let connection = self.store.database.connect().unwrap();
            let mut rows = connection
                .sql_query(
                    "SELECT
                        (SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?),
                        (SELECT COUNT(*) FROM coordination_review_graph_operation_receipts WHERE workspace_id = ?),
                        (SELECT COUNT(*) FROM coordination_cycle_materialization_projection WHERE workspace_id = ?),
                        (SELECT COUNT(*) FROM coordination_entity_projection WHERE workspace_id = ? AND canonical_path = ?),
                        (SELECT status || ':' || COALESCE(publication_basis_json, '')
                           FROM coordination_sequence_declaration_projection
                          WHERE workspace_id = ? AND cycle_path = ?)",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(path.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(path.to_string()),
                    ],
                )
                .await
                .unwrap();
            let row = rows.next().await.unwrap().unwrap();
            assert!(rows.next().await.unwrap().is_none());
            (
                u64::try_from(row.get::<i64>(0).unwrap()).unwrap(),
                u64::try_from(row.get::<i64>(1).unwrap()).unwrap(),
                u64::try_from(row.get::<i64>(2).unwrap()).unwrap(),
                u64::try_from(row.get::<i64>(3).unwrap()).unwrap(),
                row.get::<String>(4).unwrap(),
            )
        }

        async fn retarget_project_execution(&self) {
            let connection = self.store.database.connect().unwrap();
            let workspace = WorkspaceId::generate();
            let incarnation = WorkspaceIncarnationId::generate();
            let repository = CanonicalRepositoryRoot::normalize(format!(
                "/tmp/pisct-materialization-retarget-{}",
                uuid::Uuid::now_v7()
            ))
            .unwrap();
            let provenance = WorkspaceProvenanceKey::for_repository(&repository);
            connection
                .sql_execute(
                    "INSERT INTO coordination_workspace_runtime (
                        workspace_id, provenance_key, incarnation, canonical_repository, display_label
                     ) VALUES (?, ?, ?, ?, 'materialization-retarget')",
                    vec![
                        Value::Text(workspace.to_string()),
                        Value::Text(provenance.to_string()),
                        Value::Text(incarnation.to_string()),
                        Value::Text(repository.as_str().to_owned()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_project_repository_projection
                     SET execution_workspace_id = ?, execution_incarnation = ?,
                         execution_provenance_key = ?
                     WHERE project_entity_id = (
                         SELECT entity_id FROM coordination_entity_projection
                         WHERE workspace_id = ? AND canonical_path = 'P09'
                     )",
                    vec![
                        Value::Text(workspace.to_string()),
                        Value::Text(incarnation.to_string()),
                        Value::Text(provenance.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                    ],
                )
                .await
                .unwrap();
        }

        async fn refresh_workspace_incarnation(
            &self,
        ) -> (
            FrozenWorkspaceAuthority,
            crate::coordination::domain::WorkspaceAllocationCursor,
        ) {
            let connection = self.store.database.connect().unwrap();
            let incarnation = WorkspaceIncarnationId::generate();
            let mut runtime_rows = connection
                .sql_query(
                    "SELECT provenance_key, canonical_repository
                     FROM coordination_workspace_runtime WHERE workspace_id = ? LIMIT 2",
                    vec![Value::Text(self.workspace_id.to_string())],
                )
                .await
                .unwrap();
            let runtime = runtime_rows.next().await.unwrap().unwrap();
            let provenance =
                WorkspaceProvenanceKey::parse(runtime.get::<String>(0).unwrap()).unwrap();
            let repository =
                CanonicalRepositoryRoot::normalize(runtime.get::<String>(1).unwrap()).unwrap();
            assert!(runtime_rows.next().await.unwrap().is_none());
            connection
                .sql_execute(
                    "UPDATE coordination_workspace_runtime SET incarnation = ?
                     WHERE workspace_id = ?",
                    vec![
                        Value::Text(incarnation.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_workspace_cursor SET incarnation = ?
                     WHERE workspace_id = ?",
                    vec![
                        Value::Text(incarnation.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_project_repository_projection
                     SET execution_incarnation = ?
                     WHERE project_entity_id = (
                         SELECT entity_id FROM coordination_entity_projection
                         WHERE workspace_id = ? AND canonical_path = 'P09'
                     )",
                    vec![
                        Value::Text(incarnation.to_string()),
                        Value::Text(self.workspace_id.to_string()),
                    ],
                )
                .await
                .unwrap();
            let cursor = crate::coordination::domain::WorkspaceAllocationCursor::new(
                self.workspace_cursor().await,
            )
            .unwrap();
            (
                FrozenWorkspaceAuthority {
                    workspace_id: self.workspace_id.clone(),
                    incarnation,
                    provenance_key: provenance,
                    canonical_repository: repository,
                },
                cursor,
            )
        }

        async fn corrupt_retry_authority(&self, corruption: &str) {
            let connection = self.store.database.connect().unwrap();
            match corruption {
                "result" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
                        .await
                        .unwrap();
                    connection
                        .sql_execute(
                            "UPDATE coordination_role_events
                             SET payload_json = json_set(
                                 payload_json,
                                 '$.materialization.result.availability_digest', ?
                             )
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![
                                Value::Text(digest('8')),
                                Value::Text(self.workspace_id.to_string()),
                            ],
                        )
                        .await
                        .unwrap();
                }
                "payload" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
                        .await
                        .unwrap();
                    connection
                        .sql_execute(
                            "UPDATE coordination_role_events
                             SET payload_json = json_set(
                                 payload_json,
                                 '$.materialization.target.incarnation', ?
                             )
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![
                                Value::Text(WorkspaceIncarnationId::generate().to_string()),
                                Value::Text(self.workspace_id.to_string()),
                            ],
                        )
                        .await
                        .unwrap();
                }
                "command" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
                        .await
                        .unwrap();
                    connection
                        .sql_execute(
                            "UPDATE coordination_role_events SET command_json = '{}'
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![Value::Text(self.workspace_id.to_string())],
                        )
                        .await
                        .unwrap();
                }
                "entity_identity" => {
                    let parent = EntityId::generate().to_string();
                    connection
                        .sql_execute(
                            "UPDATE coordination_entity_projection
                             SET parent_entity_id = ?, owner_key = ?
                             WHERE workspace_id = ? AND kind = 'cycle'",
                            vec![
                                Value::Text(parent.clone()),
                                Value::Text(parent),
                                Value::Text(self.workspace_id.to_string()),
                            ],
                        )
                        .await
                        .unwrap();
                }
                "document_identity" => {
                    connection
                        .sql_execute(
                            "UPDATE coordination_document_projection SET document_id = ?
                             WHERE workspace_id = ? AND entity_id = (
                                 SELECT entity_id FROM coordination_entity_projection
                                 WHERE workspace_id = ? AND canonical_path = ?
                             )",
                            vec![
                                Value::Text(DocumentId::generate().to_string()),
                                Value::Text(self.workspace_id.to_string()),
                                Value::Text(self.workspace_id.to_string()),
                                Value::Text(self.cycle("C01")),
                            ],
                        )
                        .await
                        .unwrap();
                }
                "declaration_projection" => {
                    connection
                        .sql_execute(
                            "UPDATE coordination_sequence_declaration_projection
                             SET publication_basis_json = '{}'
                             WHERE workspace_id = ? AND status = 'materialized'",
                            vec![Value::Text(self.workspace_id.to_string())],
                        )
                        .await
                        .unwrap();
                }
                "graph_receipt" => {
                    connection
                        .sql_execute_batch(
                            "DROP TRIGGER coordination_review_graph_operation_receipts_no_update",
                        )
                        .await
                        .unwrap();
                    connection
                        .sql_execute(
                            "UPDATE coordination_review_graph_operation_receipts
                             SET result_json = '{}'
                             WHERE workspace_id = ?",
                            vec![Value::Text(self.workspace_id.to_string())],
                        )
                        .await
                        .unwrap();
                }
                "graph_projection" => {
                    connection
                        .sql_execute(
                            "UPDATE coordination_cycle_materialization_projection
                             SET result_json = '{}'
                             WHERE workspace_id = ?",
                            vec![Value::Text(self.workspace_id.to_string())],
                        )
                        .await
                        .unwrap();
                }
                "workspace_incarnation" => {
                    connection
                        .sql_execute(
                            "UPDATE coordination_workspace_cursor SET incarnation = ?
                             WHERE workspace_id = ?",
                            vec![
                                Value::Text(WorkspaceIncarnationId::generate().to_string()),
                                Value::Text(self.workspace_id.to_string()),
                            ],
                        )
                        .await
                        .unwrap();
                }
                other => panic!("unknown corruption fixture {other}"),
            }
        }

        async fn corrupt_historical_authority(&self, corruption: &str) {
            let connection = self.store.database.connect().unwrap();
            match corruption {
                "missing_event" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_delete")
                        .await
                        .unwrap();
                    connection
                        .sql_execute(
                            "DELETE FROM coordination_role_events
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![Value::Text(self.workspace_id.to_string())],
                        )
                        .await
                        .unwrap();
                }
                "duplicate_event" => {
                    let mut rows = connection
                        .sql_query(
                            "SELECT command_json, payload_json,
                                    historical_allocation_source,
                                    historical_allocation_event_sequence
                             FROM coordination_role_events
                             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'",
                            vec![Value::Text(self.workspace_id.to_string())],
                        )
                        .await
                        .unwrap();
                    let row = rows.next().await.unwrap().unwrap();
                    let mut command =
                        serde_json::from_str::<serde_json::Value>(&row.get::<String>(0).unwrap())
                            .unwrap();
                    let mut payload =
                        serde_json::from_str::<serde_json::Value>(&row.get::<String>(1).unwrap())
                            .unwrap();
                    let allocation_source = row.get::<String>(2).unwrap();
                    let allocation_sequence = row.get::<i64>(3).unwrap();
                    command["expected_workspace_cursor"] = serde_json::json!(99);
                    payload["materialization"]["command"]["expected_workspace_cursor"] =
                        serde_json::json!(99);
                    payload["materialization"]["result"]["workspace_cursor"] =
                        serde_json::json!(100);
                    let command_json = serde_json::to_string(&command).unwrap();
                    let payload_json = serde_json::to_string(&payload).unwrap();
                    let command_digest =
                        crate::coordination::sha256::digest_hex(command_json.as_bytes());
                    connection
                        .sql_execute(
                            "INSERT INTO coordination_role_events (
                                sequence, event_id, workspace_sequence, workspace_id,
                                historical_allocation_cursor, historical_allocation_source,
                                historical_allocation_event_sequence, command_digest,
                                command_kind, subject_path,
                                command_json, payload_json
                             ) VALUES (
                                (SELECT MAX(sequence) + 1 FROM coordination_role_events), ?,
                                (SELECT MAX(workspace_sequence) + 1 FROM coordination_role_events
                                  WHERE workspace_id = ?), ?,
                                (SELECT cursor FROM coordination_workspace_cursor
                                  WHERE workspace_id = ?),
                                ?, ?, ?, 'cycle_materialized', ?, ?, ?
                             )",
                            vec![
                                Value::Text(EventId::generate().to_string()),
                                Value::Text(self.workspace_id.to_string()),
                                Value::Text(self.workspace_id.to_string()),
                                Value::Text(self.workspace_id.to_string()),
                                Value::Text(allocation_source),
                                Value::Integer(allocation_sequence),
                                Value::Text(command_digest),
                                Value::Text(self.cycle("C01")),
                                Value::Text(command_json),
                                Value::Text(payload_json),
                            ],
                        )
                        .await
                        .unwrap();
                }
                "event_command" | "event_payload" | "graph_receipt" | "graph_projection" => {
                    self.corrupt_retry_authority(match corruption {
                        "event_command" => "command",
                        "event_payload" => "payload",
                        other => other,
                    })
                    .await;
                }
                "allocation" => {
                    connection
                        .sql_execute_batch("DROP TRIGGER coordination_allocation_history_no_delete")
                        .await
                        .unwrap();
                    connection
                        .sql_execute(
                            "DELETE FROM coordination_allocation_history
                             WHERE workspace_id = ? AND canonical_path = ?",
                            vec![
                                Value::Text(self.workspace_id.to_string()),
                                Value::Text(self.cycle("C01")),
                            ],
                        )
                        .await
                        .unwrap();
                }
                "entity_identity" | "document_identity" | "declaration_projection" => {
                    self.corrupt_retry_authority(corruption).await;
                }
                other => panic!("unknown historical corruption fixture {other}"),
            }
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
            assert_eq!(cycle_generation, 1, "real materialization starts C/g1");
            let (actor, cursor) = self.install_materialization_authority().await;
            let path = self.cycle(suffix);
            self.reserve_materialization_identity(&actor, &path, cursor)
                .await;
            let command = self
                .materialization_command_for(&actor, cursor, &path)
                .await;
            self.store
                .materialize_cycle(command, actor.clone(), actor)
                .await
                .expect("authoritative cycle materialization");
        }

        async fn corrupt_projection_materialization(&self, suffix: &str, cycle_generation: u64) {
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

        async fn record_push(&self, suffix: &str, cycle_generation: u64) -> String {
            let connection = self.store.database.connect().unwrap();
            let cycle_path = self.cycle(suffix);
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
            let mut existing_rows = connection
                .sql_query(
                    "SELECT snapshot.content_digest
                     FROM coordination_document_revisions revision
                     JOIN coordination_snapshot_revisions selection
                       ON selection.revision_id = revision.revision_id
                      AND selection.entity_path = revision.entity_path
                     JOIN coordination_planning_snapshots snapshot
                       ON snapshot.snapshot_id = selection.snapshot_id
                      AND snapshot.workspace_id = revision.workspace_id
                     WHERE revision.workspace_id = ? AND revision.entity_path = ?
                       AND revision.revision_number = ?
                     ORDER BY snapshot.snapshot_id LIMIT 2",
                    vec![
                        Value::Text(self.workspace_id.to_string()),
                        Value::Text(cycle_path.clone()),
                        Value::Integer(i64::try_from(cycle_generation).unwrap()),
                    ],
                )
                .await
                .unwrap();
            let existing_snapshot = existing_rows.next().await.unwrap();
            assert!(existing_rows.next().await.unwrap().is_none());
            let snapshot_digest = if let Some(row) = existing_snapshot {
                row.get::<String>(0).unwrap()
            } else {
                let snapshot_id = PlanningSnapshotId::generate();
                let revision_id = DocumentRevisionId::generate();
                let snapshot_digest = crate::coordination::sha256::digest_hex(
                    format!("snapshot:{operation_id}").as_bytes(),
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
                            Value::Text(cycle_path.clone()),
                        ],
                    )
                    .await
                    .unwrap();
                snapshot_digest
            };
            let prepared_digest = crate::coordination::sha256::digest_hex(
                format!("prepared:{operation_id}").as_bytes(),
            );
            let attestation_digest = crate::coordination::sha256::digest_hex(
                format!("attestation:{operation_id}").as_bytes(),
            );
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
                        Value::Text(operation_id.clone()),
                    ],
                )
                .await
                .unwrap();
            operation_id
        }

        async fn insert_removed_declaration_history(&self, count: usize) {
            let connection = self.store.database.connect().unwrap();
            for ordinal in 0..count {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_sequence_declaration_projection (
                            workspace_id, sequence_path, cycle_path, declaration_json,
                            status, sequence_generation, sequence_digest,
                            materialized_cycle_generation, publication_basis_json,
                            last_event_sequence
                         ) VALUES (?, ?, ?, 'not-json', 'removed', 1, ?, NULL, NULL, 1)",
                        vec![
                            Value::Text(self.workspace_id.to_string()),
                            Value::Text(self.sequence.to_string()),
                            Value::Text(format!("{}/C{:04}", self.sequence, ordinal + 1000)),
                            Value::Text(self.digest.clone()),
                        ],
                    )
                    .await
                    .unwrap();
            }
        }

        async fn insert_unrelated_publication_attempts(&self, count: usize) {
            let connection = self.store.database.connect().unwrap();
            for ordinal in 0..count {
                let operation_id = GitOperationId::generate().to_string();
                let prepared_digest = crate::coordination::sha256::digest_hex(
                    format!("unrelated-prepared:{operation_id}").as_bytes(),
                );
                connection
                    .sql_execute(
                        "INSERT INTO coordination_git_operations (
                            operation_id, workspace_id, assignment_id, project_path,
                            operation_kind, state, prepared_digest, expected_head,
                            resulting_commit, worktree_root, git_directory, head_reference,
                            snapshot_digest, project_folder, target_json, external_before, failure
                         ) VALUES (?, ?, ?, 'P09', 'publication', 'cancelled', ?, ?, NULL,
                                   '/repo', '/repo/.git', 'refs/heads/main', ?, NULL, ?, NULL, NULL)",
                        vec![
                            Value::Text(operation_id.clone()),
                            Value::Text(self.workspace_id.to_string()),
                            Value::Text(
                                crate::coordination::domain::AssignmentId::generate().to_string(),
                            ),
                            Value::Text(prepared_digest.clone()),
                            Value::Text("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                            Value::Text(digest('7')),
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
                         ) VALUES (?, ?, 'P09', 'push', ?, ?, ?, ?, 'cancelled')",
                        vec![
                            Value::Text(crate::coordination::sha256::digest_hex(
                                format!("unrelated-attestation:{operation_id}").as_bytes(),
                            )),
                            Value::Text(operation_id.clone()),
                            Value::Text(self.target_json.clone()),
                            Value::Text(digest('7')),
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
                         ) VALUES (?, ?, 'publication_prepared', '{}', '{}')",
                        vec![
                            Value::Integer(i64::try_from(ordinal + 1).unwrap()),
                            Value::Text(operation_id),
                        ],
                    )
                    .await
                    .unwrap();
            }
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

        async fn set_attestation_field_for(&self, operation_id: &str, field: &str, value: &str) {
            assert!(matches!(
                field,
                "snapshot_digest"
                    | "target_json"
                    | "state"
                    | "publication_kind"
                    | "prepared_operation_digest"
            ));
            let connection = self.store.database.connect().unwrap();
            connection
                .sql_execute(
                    &format!(
                        "UPDATE coordination_publication_attestations SET {field} = ? WHERE operation_id = ?"
                    ),
                    vec![
                        Value::Text(value.to_owned()),
                        Value::Text(operation_id.to_owned()),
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

    fn declaration(
        path: &str,
        specification_target: FrozenSpecificationSectionTarget,
    ) -> StoredSequenceDeclaration {
        StoredSequenceDeclaration {
            path: path.into(),
            title: format!("Declared {path}"),
            outcome: "Outcome".into(),
            repository: "pisct".into(),
            specification_sections: vec![specification_target],
            entry_conditions: vec!["Reviewed plan".into()],
            exit_evidence: vec!["Focused tests".into()],
            handoff: "Candidate".into(),
        }
    }

    fn digest(character: char) -> String {
        format!("sha256:{}", character.to_string().repeat(64))
    }
}
