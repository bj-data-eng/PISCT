use super::rebuild_harness::CoreHarness;
use crate::{
    AbandonCandidate, ActionTarget, AttemptNumber, CheckoutRole, Command, CommandResult,
    ConfirmCandidate, CreateProjectDraft, DocumentSection, DraftDependency, DraftEntity, DraftPlan,
    ErrorKind, Heading, MarkdownBody, PlanningDocument, PlanningPath, ProjectEpoch, ProjectKey,
    ProjectPath, PublishDraft, ReplaceDraft, ReviewDecision, ReviewVerdict, RoleSubmission,
    SubmitRole, WorkspaceName,
};

const TRACE_SEEDS: [u64; 4] = [
    0x0123_4567_89ab_cdef,
    0x243f_6a88_85a3_08d3,
    0x9e37_79b9_7f4a_7c15,
    0xd1b5_4a32_d192_ed03,
];

struct TraceGenerator(u64);

impl TraceGenerator {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    fn choose(&mut self, choices: &[u8]) -> u8 {
        choices[(self.next() as usize) % choices.len()]
    }

    fn coin(&mut self) -> bool {
        self.next() & 1 == 0
    }
}

fn document(seed: u64, revision: u8, path: PlanningPath) -> PlanningDocument {
    let kind = match path.kind() {
        crate::EntityKind::Project => "Project",
        crate::EntityKind::Initiative => "Initiative",
        crate::EntityKind::Sequence => "Sequence",
        crate::EntityKind::Cycle => "Cycle",
        crate::EntityKind::Task => "Task",
    };
    PlanningDocument::new(
        Heading::new(format!("{kind} plan")).expect("document heading"),
        vec![DocumentSection::new(
            Heading::new("Intent").expect("section heading"),
            MarkdownBody::new(format!(
                "Deterministic trace `{seed:016x}` revision `{revision}` for `{path}`."
            ))
            .expect("section body"),
            Vec::new(),
        )],
        &crate::CoreLimits::default(),
    )
    .expect("planning document")
}

fn gapped_plan(project: ProjectPath, seed: u64, revision: u8) -> DraftPlan {
    let mut generator = TraceGenerator::new(seed ^ u64::from(revision));
    let initiative = generator.choose(&[3, 5, 7]);
    let sequence = generator.choose(&[4, 8, 9]);
    let first_cycle = generator.choose(&[2, 4]);
    let second_cycle = generator.choose(&[8, 9]);
    let first_task = generator.choose(&[3, 5]);
    let second_task = generator.choose(&[10, 11]);
    let final_task = generator.choose(&[4, 6]);
    let project_text = project.to_string();
    let paths = [
        project_text.clone(),
        format!("{project_text}/I{initiative:02}"),
        format!("{project_text}/I{initiative:02}/S{sequence:02}"),
        format!("{project_text}/I{initiative:02}/S{sequence:02}/C{first_cycle:02}"),
        format!(
            "{project_text}/I{initiative:02}/S{sequence:02}/C{first_cycle:02}/T{first_task:02}"
        ),
        format!(
            "{project_text}/I{initiative:02}/S{sequence:02}/C{first_cycle:02}/T{second_task:02}"
        ),
        format!("{project_text}/I{initiative:02}/S{sequence:02}/C{second_cycle:02}"),
        format!(
            "{project_text}/I{initiative:02}/S{sequence:02}/C{second_cycle:02}/T{final_task:02}"
        ),
    ]
    .map(|path| path.parse::<PlanningPath>().expect("generated path"));
    let mut entities = paths
        .iter()
        .copied()
        .map(|path| DraftEntity::new(path, document(seed, revision, path)))
        .collect::<Vec<_>>();
    entities.sort_by_key(DraftEntity::path);

    let mut dependencies = vec![
        DraftDependency::new(paths[3], paths[6]).expect("cycle dependency"),
        DraftDependency::new(paths[4], paths[5]).expect("task dependency"),
    ];
    dependencies.sort_unstable();
    DraftPlan::new(
        project,
        entities,
        dependencies,
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("generated gapped draft")
}

async fn trace(seed: u64) {
    let mut generator = TraceGenerator::new(seed);
    let project_number = generator.choose(&[3, 7, 12, 19]);
    let project_path = format!("P{project_number:02}")
        .parse::<ProjectPath>()
        .expect("generated project path");
    let project = ProjectKey::new(
        WorkspaceName::new(format!("trace-{seed:016x}")).expect("workspace"),
        project_path,
    );
    let create = Command::CreateProjectDraft(
        CreateProjectDraft::new(project.clone(), gapped_plan(project_path, seed, 1))
            .expect("create request"),
    );
    let mut harness = CoreHarness::open().await;

    let CommandResult::DraftCurrent(created) =
        harness.apply(create.clone()).await.expect("create draft")
    else {
        panic!("unexpected create result");
    };
    assert_eq!(
        harness
            .apply(create.clone())
            .await
            .expect("exact create retry"),
        CommandResult::DraftCurrent(created)
    );

    let changed_create = Command::CreateProjectDraft(
        CreateProjectDraft::new(project.clone(), gapped_plan(project_path, seed, 99))
            .expect("changed create request"),
    );
    assert_eq!(
        harness
            .apply(changed_create)
            .await
            .expect_err("changed creation meaning must conflict")
            .kind(),
        ErrorKind::Conflict
    );

    let stale_replace = Command::ReplaceDraft(
        ReplaceDraft::new(
            project.clone(),
            ProjectEpoch::new(99).expect("future epoch"),
            created.draft(),
            gapped_plan(project_path, seed, 2),
        )
        .expect("stale replacement request"),
    );
    assert_eq!(
        harness
            .apply(stale_replace)
            .await
            .expect_err("future replacement epoch must be stale")
            .kind(),
        ErrorKind::Stale
    );

    let replacement_plan = gapped_plan(project_path, seed, 2);
    let replace = Command::ReplaceDraft(
        ReplaceDraft::new(
            project.clone(),
            created.epoch(),
            created.draft(),
            replacement_plan,
        )
        .expect("replacement request"),
    );
    let CommandResult::DraftCurrent(replaced) =
        harness.apply(replace.clone()).await.expect("replace draft")
    else {
        panic!("unexpected replacement result");
    };
    assert_eq!(
        harness
            .apply(replace.clone())
            .await
            .expect("exact replacement retry"),
        CommandResult::DraftCurrent(replaced)
    );

    let changed_replace = Command::ReplaceDraft(
        ReplaceDraft::new(
            project.clone(),
            created.epoch(),
            created.draft(),
            gapped_plan(project_path, seed, 3),
        )
        .expect("changed replacement request"),
    );
    assert_eq!(
        harness
            .apply(changed_replace)
            .await
            .expect_err("changed replacement retry must conflict")
            .kind(),
        ErrorKind::Conflict
    );

    let publish = Command::PublishDraft(
        PublishDraft::new(
            project.clone(),
            replaced.epoch(),
            replaced.draft(),
            None,
            None,
        )
        .expect("publication request"),
    );
    let CommandResult::CandidatePublished(published) = harness
        .apply(publish.clone())
        .await
        .expect("publish candidate")
    else {
        panic!("unexpected publication result");
    };
    assert_eq!(
        harness
            .apply(publish)
            .await
            .expect("exact publication retry"),
        CommandResult::CandidatePublished(published.clone())
    );

    let stale_checkout = Command::CheckoutRole(
        CheckoutRole::new(
            project.clone(),
            published.epoch(),
            crate::workflow::candidate_package_action(),
            ActionTarget::Candidate(published.candidate()),
            AttemptNumber::new(2).expect("second attempt"),
        )
        .expect("stale checkout request"),
    );
    assert_eq!(
        harness
            .apply(stale_checkout.clone())
            .await
            .expect_err("skipped role-attempt identity must be stale")
            .kind(),
        ErrorKind::Stale
    );

    let checkout = Command::CheckoutRole(
        CheckoutRole::new(
            project.clone(),
            published.epoch(),
            crate::workflow::candidate_package_action(),
            ActionTarget::Candidate(published.candidate()),
            AttemptNumber::INITIAL,
        )
        .expect("planning-review checkout"),
    );
    let CommandResult::RoleCheckedOut(checked_out) = harness
        .apply(checkout.clone())
        .await
        .expect("checkout planning reviewer")
    else {
        panic!("unexpected checkout result");
    };
    assert_eq!(
        harness.apply(checkout).await.expect("exact checkout retry"),
        CommandResult::RoleCheckedOut(checked_out.clone())
    );

    let accepted = ReviewDecision::new(
        checked_out.assignment().attempt(),
        ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted planning review");
    let submit = Command::SubmitRole(
        SubmitRole::new(
            project.clone(),
            checked_out.epoch(),
            RoleSubmission::Review(accepted),
        )
        .expect("planning-review submission"),
    );
    let CommandResult::RoleSubmitted(submitted) = harness
        .apply(submit.clone())
        .await
        .expect("submit planning review")
    else {
        panic!("unexpected submission result");
    };
    assert_eq!(
        harness
            .apply(submit.clone())
            .await
            .expect("exact submission retry"),
        CommandResult::RoleSubmitted(submitted.clone())
    );

    let changed_decision = ReviewDecision::new(
        checked_out.assignment().attempt(),
        ReviewVerdict::Blocked,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("changed planning review");
    let changed_submit = Command::SubmitRole(
        SubmitRole::new(
            project.clone(),
            checked_out.epoch(),
            RoleSubmission::Review(changed_decision),
        )
        .expect("changed planning-review submission"),
    );
    assert_eq!(
        harness
            .apply(changed_submit)
            .await
            .expect_err("one role-return identity cannot change meaning")
            .kind(),
        ErrorKind::Conflict
    );

    if generator.coin() {
        let confirm = Command::ConfirmCandidate(
            ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("confirmation request"),
        );
        let confirmed = harness
            .apply(confirm.clone())
            .await
            .expect("confirm reviewed candidate");
        assert_eq!(
            harness
                .apply(confirm)
                .await
                .expect("exact confirmation retry"),
            confirmed
        );
        let planning = harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("confirmed project");
        assert!(planning.accepted_revision().is_some());
        assert!(planning.candidate().is_none());
        let selected = planning
            .accepted_selection()
            .map(|(path, _)| path)
            .collect::<Vec<_>>();
        assert_eq!(selected.len(), 8);
        assert!(
            selected
                .iter()
                .any(|path| path.to_string().contains("/I03"))
                || selected
                    .iter()
                    .any(|path| path.to_string().contains("/I05"))
                || selected
                    .iter()
                    .any(|path| path.to_string().contains("/I07")),
            "confirmed planning lost its intentionally sparse path codes"
        );
    } else {
        let abandon = Command::AbandonCandidate(
            AbandonCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("abandonment request"),
        );
        let abandoned = harness
            .apply(abandon.clone())
            .await
            .expect("abandon reviewed candidate");
        assert_eq!(
            harness
                .apply(abandon)
                .await
                .expect("exact abandonment retry"),
            abandoned
        );
        let planning = harness
            .owner()
            .reader
            .projects
            .get(&project)
            .expect("abandoned project");
        assert!(planning.accepted_revision().is_none());
        assert!(planning.candidate().is_none());
        assert_eq!(planning.history().len(), 1);
    }

    assert_eq!(
        harness
            .apply(submit)
            .await
            .expect("late exact role-return retry"),
        CommandResult::RoleSubmitted(submitted)
    );
    assert_eq!(
        harness
            .apply(stale_checkout)
            .await
            .expect_err("late skipped-attempt checkout must remain stale")
            .kind(),
        ErrorKind::Stale
    );

    harness.close().await;
}

#[tokio::test]
async fn generated_public_command_traces_rebuild_after_every_result() {
    for seed in TRACE_SEEDS {
        trace(seed).await;
    }
}
