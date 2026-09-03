use super::*;

#[test]
fn semver_none_preserves_an_existing_finalization_plane_exactly() {
    let task = "P01/I01/S01/C01/T01/V01"
        .parse::<crate::RevisionPath>()
        .expect("revision");
    let repository = RepositoryName::new("source").expect("repository");
    let scope = crate::GitScope::new(
        repository,
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("path")),
    );
    let implementation = SourceBasis::new(vec![SourceRevision::new(
        scope.clone(),
        RepositoryRevision::INITIAL,
    )])
    .expect("implementation source");
    let finalization = SourceBasis::new(vec![SourceRevision::new(
        scope,
        RepositoryRevision::new(2).expect("revision"),
    )])
    .expect("finalization source");
    let before = EvidenceBasis::new(
        vec![task],
        crate::ProjectRevision::INITIAL,
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        implementation,
        Some(finalization.clone()),
    )
    .expect("pre-finalization basis");
    let verification = VerificationEvidence::new(
        crate::VerificationProfile::Project,
        before.clone(),
        crate::EvidenceIdentity::new("project-gate").expect("identity"),
    )
    .expect("verification");
    let proposal = crate::FinalizationProposal::new(
        verification,
        crate::VersionDecision::none(None, finalization),
        crate::ManifestBasis::new("manifests-v1").expect("manifest basis"),
    )
    .expect("SemVer-none proposal");
    let result = rebuild_source_effect_result(
        &crate::SourceEffectProposal::Finalization(proposal),
        before.clone(),
        true,
    )
    .expect("derived finalization result");
    let crate::EffectResult::Finalization(result) = result else {
        panic!("expected finalization result");
    };
    assert_eq!(result.verification().basis(), &before);
    assert!(result.version().is_none());

    let exact_generation = crate::SourceEffectProposal::Generation(crate::GenerationProposal::new(
        before.clone(),
        crate::ArtifactIdentity::new("generated-plan").expect("artifact"),
    ));
    assert!(effect_proposal_matches_frozen_basis(
        &before,
        Some(&exact_generation)
    ));
    let changed_pre_effect = EvidenceBasis::new(
        before.revisions().to_vec(),
        before.target_impact_generation(),
        before.check_policy().clone(),
        before.toolchain().clone(),
        before.configuration().clone(),
        before.implementation_source().clone(),
        None,
    )
    .expect("changed pre-effect basis");
    let changed_generation =
        crate::SourceEffectProposal::Generation(crate::GenerationProposal::new(
            changed_pre_effect,
            crate::ArtifactIdentity::new("generated-plan").expect("artifact"),
        ));
    assert!(
        !effect_proposal_matches_frozen_basis(&before, Some(&changed_generation)),
        "lost-ack retry must bind the complete pre-effect finalization plane"
    );
}

#[test]
fn source_reconciliation_is_independent_of_effect_outcome_name() {
    let task = "P01/I01/S01/C01/T01/V01"
        .parse::<crate::RevisionPath>()
        .expect("revision");
    let before = EvidenceBasis::new(
        vec![task],
        crate::ProjectRevision::INITIAL,
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        SourceBasis::empty(),
        None,
    )
    .expect("before basis");
    let after = EvidenceBasis::new(
        before.revisions().to_vec(),
        before.target_impact_generation(),
        before.check_policy().clone(),
        before.toolchain().clone(),
        before.configuration().clone(),
        before.implementation_source().clone(),
        Some(SourceBasis::empty()),
    )
    .expect("after basis");
    let proposal = crate::PublicationEvidence::new(
        before,
        crate::ArtifactIdentity::new("published").expect("artifact"),
        crate::ReadbackIdentity::new("readback").expect("readback"),
    );
    let result = rebuild_provider_source_effect_result(
        ProviderSourceProposal::Publication(&proposal),
        after.clone(),
        false,
    )
    .expect("publication-shaped source proposal");
    let crate::EffectResult::Publication(result) = result else {
        panic!("source reconciliation changed the provider artifact family");
    };
    assert_eq!(result.basis(), &after);
}

#[test]
fn candidate_impact_expands_over_exact_ancestor_and_descendant_selected_paths() {
    let project = "P01".parse::<crate::PlanningPath>().expect("project");
    let initiative = "P01/I01"
        .parse::<crate::PlanningPath>()
        .expect("initiative");
    let sequence = "P01/I01/S01"
        .parse::<crate::PlanningPath>()
        .expect("sequence");
    let cycle = "P01/I01/S01/C01"
        .parse::<crate::PlanningPath>()
        .expect("cycle");
    let task = "P01/I01/S01/C01/T01"
        .parse::<crate::PlanningPath>()
        .expect("task");
    let sibling = "P01/I01/S01/C02/T01"
        .parse::<crate::PlanningPath>()
        .expect("sibling task");
    let selected = BTreeSet::from([project, initiative, sequence, cycle, task, sibling]);

    assert_eq!(
        expanded_candidate_impact(&[task], &selected),
        BTreeSet::from([project, initiative, sequence, cycle, task])
    );
    assert_eq!(
        expanded_candidate_impact(&[cycle], &selected),
        BTreeSet::from([project, initiative, sequence, cycle, task])
    );
    assert!(!expanded_candidate_impact(&[task], &selected).contains(&sibling));
}

#[test]
fn compiled_confirmation_blocks_exact_ancestor_and_descendant_live_owners() {
    use crate::program::coordination as c;

    let key = ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse::<ProjectPath>().expect("project"),
    );
    let project = "P01".parse::<crate::PlanningPath>().expect("project");
    let initiative = "P01/I01"
        .parse::<crate::PlanningPath>()
        .expect("initiative");
    let cycle = "P01/I01/S01/C01"
        .parse::<crate::PlanningPath>()
        .expect("cycle");
    let task = "P01/I01/S01/C01/T01"
        .parse::<crate::PlanningPath>()
        .expect("task");
    let sibling = "P01/I01/S01/C02/T01"
        .parse::<crate::PlanningPath>()
        .expect("sibling");
    let selected = BTreeSet::from([project, initiative, cycle, task, sibling]);
    let affected = expanded_candidate_impact(&[cycle], &selected);

    for live_path in [cycle, task, initiative] {
        let candidate = c::CandidateKey("candidate".to_owned());
        let review = c::InstanceKey("review".to_owned());
        let mut snapshot = c::Snapshot::new(MachineSourceBasis::from_bytes(b"overlap"));
        snapshot.insert::<c::candidate_declared::Relation>(c::candidate_declared::Row {
            candidate: candidate.clone(),
            project: machine_project_key(&key),
        });
        snapshot.insert::<c::candidate_basis_complete::Relation>(
            c::candidate_basis_complete::Row {
                candidate: candidate.clone(),
            },
        );
        snapshot.insert::<c::candidate_acceptance::Relation>(c::candidate_acceptance::Row {
            candidate: candidate.clone(),
            instance: review.clone(),
        });
        snapshot
            .insert::<c::action_accepted::Relation>(c::action_accepted::Row { instance: review });
        for path in &affected {
            snapshot.insert::<c::candidate_affects::Relation>(c::candidate_affects::Row {
                candidate: candidate.clone(),
                path: crate::lifecycle::machine_selected_path_key(&key, *path),
            });
        }
        snapshot.insert::<c::live_attempt::Relation>(c::live_attempt::Row {
            attempt: c::AttemptKey("live".to_owned()),
            path: crate::lifecycle::machine_selected_path_key(&key, live_path),
        });
        let machine = c::Machine::from_snapshot(snapshot).expect("compiled state");
        assert!(
            machine
                .query::<c::candidate_confirmable::Relation>(
                    &c::candidate_confirmable::Pattern::default(),
                )
                .expect("confirmation authority")
                .is_empty(),
            "{live_path} must conflict with the changed cycle",
        );
    }

    assert!(!affected.contains(&sibling));
}
