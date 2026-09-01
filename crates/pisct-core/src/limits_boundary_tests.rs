use super::{CoreLimits, TestLimit};
use crate::{
    DocumentError, DocumentSection, DraftDependency, DraftEntity, DraftPlan, DraftRevision,
    ErrorKind, Finding, FindingKind, FindingNumber, FindingReference, FindingResolution,
    FindingSeverity, FindingText, Heading, MarkdownBody, PlanningDocument, PlanningPath,
    ProjectPath, ProjectPlanning, ResolutionKind, ReviewDecision, ReviewVerdict, RoleAttemptPath,
};

const N: usize = 2;

fn limits(limit: TestLimit, value: usize) -> CoreLimits {
    CoreLimits::default()
        .with_test_limit(limit, value)
        .expect("test limit")
}

fn section(heading: &str, body: &str, children: Vec<DocumentSection>) -> DocumentSection {
    DocumentSection::new(
        Heading::new(heading).expect("heading"),
        MarkdownBody::new(body).expect("Markdown body"),
        children,
    )
}

fn document(title: &str) -> PlanningDocument {
    PlanningDocument::new(
        Heading::new(title).expect("title"),
        vec![section("Purpose", "body", Vec::new())],
        &CoreLimits::default(),
    )
    .expect("small document")
}

fn path(authored: &str) -> PlanningPath {
    authored.parse().expect("planning path")
}

fn draft_plan(
    task_count: u32,
    dependency_codes: &[(u32, u32)],
    limits: &CoreLimits,
) -> crate::Result<DraftPlan> {
    let project: ProjectPath = "P01".parse().expect("project path");
    let mut entities = ["P01", "P01/I01", "P01/I01/S01", "P01/I01/S01/C01"]
        .into_iter()
        .map(|authored| {
            let path = path(authored);
            DraftEntity::new(path, document(&path.to_string()))
        })
        .collect::<Vec<_>>();
    for code in 1..=task_count {
        let task = path(&format!("P01/I01/S01/C01/T{code:02}"));
        entities.push(DraftEntity::new(task, document(&task.to_string())));
    }
    entities.sort_by_key(DraftEntity::path);

    let mut dependencies = dependency_codes
        .iter()
        .map(|(predecessor, dependent)| {
            DraftDependency::new(
                path(&format!("P01/I01/S01/C01/T{predecessor:02}")),
                path(&format!("P01/I01/S01/C01/T{dependent:02}")),
            )
            .expect("local task dependency")
        })
        .collect::<Vec<_>>();
    dependencies.sort();

    DraftPlan::new(
        project,
        entities,
        dependencies,
        Vec::new(),
        Vec::new(),
        limits,
    )
}

fn publish_initial(task_count: u32, limits: CoreLimits) -> crate::Result<()> {
    let project: ProjectPath = "P01".parse().expect("project path");
    let plan = draft_plan(task_count, &[], &limits)?;
    let mut planning = ProjectPlanning::new(project, plan, limits)?;
    planning
        .publish(DraftRevision::INITIAL, None, &[])
        .map(|_| ())
}

fn nested_section(depth: usize) -> DocumentSection {
    let children = if depth > 1 {
        vec![nested_section(depth - 1)]
    } else {
        Vec::new()
    };
    section("Level", "body", children)
}

fn findings(count: usize) -> Vec<Finding> {
    let subject = "P01/I01/S01/C01/T01/V01".parse().expect("subject revision");
    (1..=count)
        .map(|number| {
            Finding::new(
                FindingNumber::new(u32::try_from(number).expect("small count"))
                    .expect("finding number"),
                FindingKind::Correctness,
                FindingSeverity::Blocking,
                subject,
                FindingText::new(format!("Finding {number}")).expect("finding text"),
            )
        })
        .collect()
}

#[test]
fn selected_entity_limit_accepts_n_and_rejects_n_plus_one() {
    let limits = limits(TestLimit::SelectedEntities, 5);
    assert!(draft_plan(1, &[], &limits).is_ok());
    assert_eq!(
        draft_plan(2, &[], &limits)
            .expect_err("six selected entities")
            .kind(),
        ErrorKind::ResourceLimit
    );
}

#[test]
fn transition_mutation_limit_is_enforced_by_publication() {
    let limits = limits(TestLimit::TransitionMutations, 5);
    publish_initial(1, limits.clone()).expect("five added revisions");
    assert_eq!(
        publish_initial(2, limits)
            .expect_err("six added revisions")
            .kind(),
        ErrorKind::ResourceLimit
    );
}

#[test]
fn section_count_limit_accepts_n_and_rejects_n_plus_one() {
    let limits = limits(TestLimit::DocumentSections, N);
    let title = Heading::new("Title").expect("title");
    let sections = (0..N)
        .map(|_| section("Section", "body", Vec::new()))
        .collect();
    PlanningDocument::new(title.clone(), sections, &limits).expect("N sections");

    let sections = (0..=N)
        .map(|_| section("Section", "body", Vec::new()))
        .collect();
    assert_eq!(
        PlanningDocument::new(title, sections, &limits).expect_err("N + 1 sections"),
        DocumentError::TooManySections
    );
}

#[test]
fn document_depth_limit_accepts_n_and_rejects_n_plus_one() {
    let limits = limits(TestLimit::DocumentDepth, N);
    PlanningDocument::new(
        Heading::new("Title").expect("title"),
        vec![nested_section(N)],
        &limits,
    )
    .expect("depth N");
    assert_eq!(
        PlanningDocument::new(
            Heading::new("Title").expect("title"),
            vec![nested_section(N + 1)],
            &limits,
        )
        .expect_err("depth N + 1"),
        DocumentError::DepthExceeded
    );
}

#[test]
fn document_byte_limit_accepts_n_and_rejects_n_plus_one() {
    const BYTE_LIMIT: usize = 8;
    let limits = limits(TestLimit::DocumentBytes, BYTE_LIMIT);
    PlanningDocument::new(
        Heading::new("T").expect("title"),
        vec![section("S", "123456", Vec::new())],
        &limits,
    )
    .expect("exact byte budget");
    assert_eq!(
        PlanningDocument::new(
            Heading::new("T").expect("title"),
            vec![section("S", "1234567", Vec::new())],
            &limits,
        )
        .expect_err("one byte over budget"),
        DocumentError::DocumentTooLarge
    );
}

#[test]
fn review_package_byte_limit_accepts_exact_size_and_rejects_one_over() {
    let mut rejected = 1usize;
    let mut accepted = CoreLimits::default().max_review_package_bytes();
    publish_initial(1, limits(TestLimit::ReviewPackageBytes, accepted))
        .expect("default package budget");
    while rejected + 1 < accepted {
        let middle = rejected + (accepted - rejected) / 2;
        if publish_initial(1, limits(TestLimit::ReviewPackageBytes, middle)).is_ok() {
            accepted = middle;
        } else {
            rejected = middle;
        }
    }

    publish_initial(1, limits(TestLimit::ReviewPackageBytes, accepted))
        .expect("package at exact byte limit");
    assert_eq!(
        publish_initial(1, limits(TestLimit::ReviewPackageBytes, accepted - 1))
            .expect_err("same package is one byte over the lower limit")
            .kind(),
        ErrorKind::ResourceLimit
    );
}

#[test]
fn dependency_limit_accepts_n_and_rejects_n_plus_one() {
    let limits = limits(TestLimit::DependenciesPerEntity, N);
    assert!(draft_plan(3, &[(1, 3), (2, 3)], &limits).is_ok());
    assert_eq!(
        draft_plan(4, &[(1, 4), (2, 4), (3, 4)], &limits)
            .expect_err("N + 1 predecessors")
            .kind(),
        ErrorKind::ResourceLimit
    );
}

#[test]
fn sequence_edge_limit_accepts_n_and_rejects_n_plus_one() {
    let limits = limits(TestLimit::SequenceEdges, N);
    assert!(draft_plan(3, &[(1, 2), (2, 3)], &limits).is_ok());
    assert_eq!(
        draft_plan(3, &[(1, 2), (1, 3), (2, 3)], &limits)
            .expect_err("N + 1 local edges")
            .kind(),
        ErrorKind::ResourceLimit
    );
}

#[test]
fn finding_limit_accepts_n_and_rejects_n_plus_one() {
    let limits = limits(TestLimit::FindingsPerReview, N);
    let attempt: RoleAttemptPath = "P01/I01/S01/C01/T01/V01/R01"
        .parse()
        .expect("review attempt");
    ReviewDecision::new(
        attempt,
        ReviewVerdict::ChangesRequested,
        findings(N),
        &limits,
    )
    .expect("N findings");
    assert_eq!(
        ReviewDecision::new(
            attempt,
            ReviewVerdict::ChangesRequested,
            findings(N + 1),
            &limits,
        )
        .expect_err("N + 1 findings")
        .kind(),
        ErrorKind::ResourceLimit
    );
}

#[test]
fn remediation_target_limit_accepts_n_and_rejects_n_plus_one() {
    let limits = limits(TestLimit::RemediationTargets, N);
    let review: RoleAttemptPath = "P01/I01/V01/R01".parse().expect("review attempt");
    let finding = FindingReference::new(review, FindingNumber::INITIAL).expect("finding");
    let targets = ["P01/I01/V01", "P01/I02/V01", "P01/I03/V01"]
        .map(|value| value.parse().expect("target revision"));

    FindingResolution::new(
        finding,
        ResolutionKind::Remediation,
        targets[..N].to_vec(),
        &limits,
    )
    .expect("N remediation targets");
    assert_eq!(
        FindingResolution::new(
            finding,
            ResolutionKind::Remediation,
            targets.to_vec(),
            &limits,
        )
        .expect_err("N + 1 remediation targets")
        .kind(),
        ErrorKind::ResourceLimit
    );
}
