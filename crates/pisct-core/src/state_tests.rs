use super::*;

fn document(value: i64) -> DocumentReference {
    DocumentReference::new(
        DocumentId::new(value).expect("positive document id"),
        Revision::INITIAL,
    )
}

#[test]
fn exact_storage_contract_and_epochs_rebuild() {
    let limits = CoreLimits::default();
    let contract = document(1);
    let workspace = WorkspaceName::new("workspace").expect("workspace");
    let project = ProjectKey::new(workspace.clone(), "P01".parse().expect("project"));
    let workspace_document = document(2);
    let project_document = document(3);
    let facts = BTreeSet::from([
        storage_contract_fact(contract),
        workspace_epoch_fact(&workspace, 1, workspace_document),
        project_epoch_fact(&project, 2, project_document),
    ]);
    let documents = BTreeMap::from([
        (contract, storage_contract_body(&limits)),
        (workspace_document, workspace_epoch_body(&workspace, 1)),
        (project_document, project_epoch_body(&project, 2)),
    ]);

    let state = DomainState::from_parts(limits, facts, documents).expect("valid state");
    assert_eq!(state.workspace_epoch(&workspace).expect("epoch").epoch(), 1);
    assert_eq!(state.project_epoch(&project).expect("epoch").epoch(), 2);
}

#[test]
fn malformed_or_contradictory_authority_fails_closed() {
    assert!(AuthoritativeFact::decode(Relation::Draft, Value::Text("bad".into())).is_err());
    assert!(AuthoritativeFact::new(Relation::Draft, []).is_err());

    let limits = CoreLimits::default();
    let first = document(1);
    let second = document(2);
    let facts = BTreeSet::from([storage_contract_fact(first), storage_contract_fact(second)]);
    let documents = BTreeMap::from([
        (first, storage_contract_body(&limits)),
        (second, storage_contract_body(&limits)),
    ]);
    assert!(DomainState::from_parts(limits, facts, documents).is_err());
}
