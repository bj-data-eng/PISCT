use super::*;
use crate::{CoreLimits, DocumentSection, Heading, MarkdownBody, PlanningDocument};

fn content(bytes_per_document: usize) -> crate::api::AcceptedPlanningContent {
    let paths = ["P01/V01", "P01/I01/V01"];
    let documents = paths
        .into_iter()
        .map(|path| {
            (
                path.parse::<RevisionPath>().unwrap(),
                PlanningDocument::new(
                    Heading::new("Document").unwrap(),
                    vec![DocumentSection::new(
                        Heading::new("Section").unwrap(),
                        MarkdownBody::new("a".repeat(bytes_per_document)).unwrap(),
                        Vec::new(),
                    )],
                    &CoreLimits::default(),
                )
                .unwrap(),
            )
        })
        .collect::<Vec<_>>();
    crate::api::AcceptedPlanningContent {
        selection: documents
            .iter()
            .map(|(revision, _)| (revision.path(), *revision))
            .collect(),
        documents,
        dependencies: Vec::new(),
        references: crate::NamedReferenceSet::new(Vec::new()).unwrap(),
        lineage: Vec::new(),
    }
}

fn accepted(
    content: crate::api::AcceptedPlanningContent,
    document_limit: usize,
) -> Result<AcceptedPlanning> {
    AcceptedPlanning::with_document_byte_limit(
        ProjectKey::new(
            crate::WorkspaceName::new("workspace").unwrap(),
            "P01".parse().unwrap(),
        ),
        ProjectEpoch::INITIAL,
        crate::ProjectRevision::INITIAL,
        content,
        &CoreLimits::default(),
        document_limit,
    )
}

#[test]
fn generation_limit_is_independent_of_review_limit_without_weakening_document_bounds() {
    let default = CoreLimits::default();
    assert_eq!(
        accepted(content(600 * 1024), default.max_review_package_bytes())
            .unwrap_err()
            .kind(),
        ErrorKind::ResourceLimit
    );
    let planning = accepted(
        content(600 * 1024),
        GenerationSnapshotLimit::default().get(),
    )
    .unwrap();
    let scopes = planning
        .selection()
        .iter()
        .map(|(_, revision)| (*revision, Vec::new().into_boxed_slice()))
        .collect();
    assert!(
        GenerationPlanning::new(planning, scopes, GenerationSnapshotLimit::default())
            .unwrap()
            .content_bytes()
            > default.max_review_package_bytes()
    );
    let mut oversized = content(10);
    let loose = CoreLimits::new(
        4096,
        128,
        512,
        8,
        2 * 1024 * 1024,
        1024 * 1024,
        128,
        1024,
        64,
        64,
        64,
    )
    .unwrap();
    oversized.documents[0].1 = PlanningDocument::new(
        Heading::new("Large").unwrap(),
        vec![DocumentSection::new(
            Heading::new("Section").unwrap(),
            MarkdownBody::new("a".repeat(default.max_document_bytes() + 1)).unwrap(),
            Vec::new(),
        )],
        &loose,
    )
    .unwrap();
    assert_eq!(
        accepted(oversized, GenerationSnapshotLimit::default().get())
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn generation_content_boundary_counts_complete_frame_and_preserves_exact_limit() {
    let planning = accepted(content(30), GenerationSnapshotLimit::default().get()).unwrap();
    let scopes = planning
        .selection()
        .iter()
        .map(|(_, revision)| (*revision, Vec::new().into_boxed_slice()))
        .collect::<Vec<_>>();
    let first = GenerationPlanning::new(
        planning.clone(),
        scopes.clone(),
        GenerationSnapshotLimit::default(),
    )
    .unwrap();
    let exact = GenerationSnapshotLimit::new(first.content_bytes()).unwrap();
    assert_eq!(
        GenerationPlanning::new(planning.clone(), scopes.clone(), exact).unwrap(),
        first
    );
    let short = GenerationSnapshotLimit::new(first.content_bytes() - 1).unwrap();
    assert_eq!(
        GenerationPlanning::new(planning, scopes, short)
            .unwrap_err()
            .kind(),
        ErrorKind::ResourceLimit
    );
    assert_eq!(
        GenerationSnapshotLimit::new(0).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
}
