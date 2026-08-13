use super::{
    domain::WorkspaceId,
    review_graph::{
        ActionPrerequisitesFact, BoundaryReviewBasis, ReviewDecisionFact, ReviewDisposition,
        ReviewGraphFact, ReviewGraphMutation, ReviewInvalidationFact,
    },
    review_graph_storage,
    store::CoordinationStore,
};

fn digest(byte: u8) -> String {
    format!("sha256:{}", char::from(byte).to_string().repeat(64))
}

fn workspace() -> WorkspaceId {
    WorkspaceId::parse("00000000-0000-7000-8000-000000000003").expect("workspace")
}

fn task_decision(action_id: &str, path: &str, receipt_id: &str) -> ReviewDecisionFact {
    ReviewDecisionFact::new(
        action_id,
        BoundaryReviewBasis::freeze(path, 1, Vec::new(), digest(b'a')).expect("task basis"),
        ReviewDisposition::Accepted,
        receipt_id,
        format!("evidence-{receipt_id}"),
        Vec::new(),
    )
    .expect("task decision")
}

async fn persist(store: &CoordinationStore, request: &str, fact: ReviewGraphFact) {
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(workspace(), request, fact).expect("review mutation"),
    )
    .await
    .expect("persist review mutation");
}

#[tokio::test]
async fn boundary_reviews_freeze_exact_children_and_git_basis() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("coordination store");
    persist(
        &store,
        "task-one",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-one",
            "P01/I01/S01/C01/T01",
            "receipt-t01",
        )),
    )
    .await;
    persist(
        &store,
        "task-two",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-two",
            "P01/I01/S01/C01/T02",
            "receipt-t02",
        )),
    )
    .await;

    let incomplete = ActionPrerequisitesFact::new(
        "P01/I01/S01/C01",
        1,
        "cycle-review",
        vec![
            super::review_graph::ReviewPrerequisite::new("P01/I01/S01/C01/T01", 1, "receipt-t01")
                .expect("task prerequisite"),
        ],
    )
    .expect("syntactically valid but incomplete basis");
    let error = review_graph_storage::persist(
        &store,
        ReviewGraphMutation::new(
            workspace(),
            "incomplete-cycle-basis",
            ReviewGraphFact::ActionPrerequisites(incomplete),
        )
        .expect("review mutation"),
    )
    .await
    .expect_err("cycle review must freeze every current accepted task receipt");
    assert!(
        error.to_string().contains("complete prerequisite"),
        "unexpected incomplete-basis error: {error}"
    );
}

#[tokio::test]
async fn changes_requested_invalidates_only_descendant_and_ancestor_closure() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("coordination store");
    persist(
        &store,
        "task-one",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-one",
            "P01/I01/S01/C01/T01",
            "receipt-t01",
        )),
    )
    .await;
    persist(
        &store,
        "task-two",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-two",
            "P01/I01/S01/C02/T01",
            "receipt-sibling",
        )),
    )
    .await;

    let overbroad = ReviewInvalidationFact::new(
        "invalidation-one",
        "P01/I01/S01/C01/T01",
        1,
        "task-review-one",
        vec!["receipt-t01".into(), "receipt-sibling".into()],
        digest(b'b'),
    )
    .expect("syntactically valid overbroad invalidation");
    let error = review_graph_storage::persist(
        &store,
        ReviewGraphMutation::new(
            workspace(),
            "overbroad-invalidation",
            ReviewGraphFact::ReviewInvalidated(overbroad),
        )
        .expect("review mutation"),
    )
    .await
    .expect_err("an unaffected accepted sibling must retain its receipt");
    assert!(
        error
            .to_string()
            .contains("descendant and ancestor closure"),
        "unexpected invalidation-closure error: {error}"
    );
}
