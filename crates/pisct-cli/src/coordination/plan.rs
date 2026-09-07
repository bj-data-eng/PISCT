use super::{
    GuardedProject,
    input::{Inputs, choice},
    output::{Response, Result},
};
use clap::{Args, Subcommand};
use pisct_core::*;
use pisct_host::Application;
use std::path::PathBuf;

#[derive(Debug, Args)]
pub(super) struct DraftGuard {
    #[command(flatten)]
    project: GuardedProject,
    /// Exact current mutable draft revision.
    #[arg(long)]
    draft: u64,
}

#[derive(Debug, Args)]
pub(super) struct EditGuard {
    /// Manually selected P/I/S/C/T path.
    path: PlanningPath,
    #[arg(long)]
    epoch: u64,
    #[arg(long)]
    draft: u64,
}

#[derive(Debug, Args)]
pub(super) struct DocumentInput {
    #[arg(
        long,
        required_unless_present = "document",
        conflicts_with = "document"
    )]
    title: Option<String>,
    /// UTF-8 Markdown body file, or '-' for stdin. Creates an Overview section.
    #[arg(long)]
    body: Option<PathBuf>,
    /// Complete structured PlanningDocument JSON instead of --body.
    #[arg(long, conflicts_with = "body")]
    document: Option<PathBuf>,
}

impl DocumentInput {
    fn read(&self, input: &mut Inputs) -> Result<PlanningDocument> {
        if let Some(path) = &self.document {
            return input.json(path);
        }
        let sections = self
            .body
            .as_ref()
            .map(|path| -> Result<_> {
                Ok(DocumentSection::new(
                    Heading::new("Overview")?,
                    MarkdownBody::new(input.text(path)?)?,
                    Vec::new(),
                ))
            })
            .transpose()?
            .into_iter()
            .collect();
        Ok(PlanningDocument::new(
            Heading::new(
                self.title
                    .as_deref()
                    .expect("Clap requires title without document"),
            )?,
            sections,
            &CoreLimits::default(),
        )?)
    }
}

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Create a project with an initially incomplete draft; publication checks completeness.
    #[command(
        after_help = "Example: pisct --workspace demo plan create P01 --title 'Improve parser'\nOptional --body plan.md supplies Markdown, not a command envelope. Read 'status P01 --source draft' next."
    )]
    Create {
        project: ProjectPath,
        #[command(flatten)]
        document: DocumentInput,
        #[arg(long)]
        tombstone_epoch: Option<u64>,
    },
    /// Start a draft from exact accepted authority (omit --accepted only when absent).
    #[command(
        after_help = "Example: pisct --workspace demo plan start-draft P01 --epoch 8 --accepted 1\nRead status P01 first; accepted is a version number, not a path. Starting a draft does not invalidate accepted planning or reserve execution."
    )]
    StartDraft {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        accepted: Option<u32>,
    },
    /// Atomically apply a JSON array of typed DraftEdit values, not a command envelope.
    #[command(after_help = include_str!("help/edits.md"))]
    Patch {
        #[command(flatten)]
        guard: DraftGuard,
        #[arg(long)]
        edits: PathBuf,
    },
    /// Rebase a draft using a complete focused DraftPlan JSON value.
    #[command(after_help = include_str!("help/draft.md"))]
    RebaseDraft {
        #[command(flatten)]
        guard: DraftGuard,
        #[arg(long)]
        accepted: u32,
        #[arg(long)]
        plan: PathBuf,
    },
    /// Return the exact unpublished mutable draft without changing accepted planning.
    #[command(
        after_help = "Example: pisct --workspace demo plan abandon-draft P01 --epoch 9 --draft 2\nRead status P01 --source draft for the guards. Accepted planning and immutable published history remain."
    )]
    AbandonDraft {
        #[command(flatten)]
        guard: DraftGuard,
    },
    /// Add one manually addressed document. Missing ancestors may be authored later.
    #[command(
        after_help = "Example: pisct --workspace demo plan add-document P01/I03 --epoch 2 --draft 1 --title 'New objective' --body scope.md\nBody is UTF-8 Markdown; --document instead accepts {\"title\":\"Title\",\"sections\":[{\"heading\":\"Scope\",\"body\":\"Markdown\",\"children\":[]}]}. Read status P01 --source draft and read document P01/I03 --draft."
    )]
    AddDocument {
        #[command(flatten)]
        guard: EditGuard,
        #[command(flatten)]
        document: DocumentInput,
    },
    /// Replace one document, preserving other draft content.
    #[command(
        after_help = "Example: pisct --workspace demo plan replace-document P01/I03 --epoch 3 --draft 2 --title 'Revised objective' --body scope.md\n--body is Markdown; --document accepts {\"title\":\"Title\",\"sections\":[{\"heading\":\"Scope\",\"body\":\"Markdown\",\"children\":[]}]}. Use the exact draft guard; publication remains separate."
    )]
    ReplaceDocument {
        #[command(flatten)]
        guard: EditGuard,
        #[command(flatten)]
        document: DocumentInput,
    },
    /// Insert one numbered section under a clause (or the unnumbered title).
    #[command(
        after_help = "Example: pisct --workspace demo plan insert-section P01 --epoch 3 --draft 2 --position 1 --heading Objective --body objective.md\nPosition is one-based. Omit --parent for a top-level clause; --parent 1 inserts below clause 1. Body is Markdown or '-' stdin. Read document P01 --draft for current clauses."
    )]
    InsertSection {
        #[command(flatten)]
        guard: EditGuard,
        #[arg(long)]
        parent: Option<ClauseNumber>,
        #[arg(long)]
        position: u32,
        #[arg(long)]
        heading: String,
        #[arg(long)]
        body: PathBuf,
    },
    /// Replace a section heading/body, preserving its descendants.
    #[command(
        after_help = "Example: pisct --workspace demo plan replace-section P01 --epoch 4 --draft 3 --clause 1 --heading Objective --body objective.md\nRead document P01 --draft first. Body is Markdown, not JSON. The exact draft revision rejects stale clause locators."
    )]
    ReplaceSection {
        #[command(flatten)]
        guard: EditGuard,
        #[arg(long)]
        clause: ClauseNumber,
        #[arg(long)]
        heading: String,
        #[arg(long)]
        body: PathBuf,
    },
    /// Remove a clause and its descendants from the exact draft.
    #[command(
        after_help = "Example: pisct --workspace demo plan remove-section P01 --epoch 5 --draft 4 --clause 1.2\nRead document P01 --draft first; descendants are removed and later clause numbers may change."
    )]
    RemoveSection {
        #[command(flatten)]
        guard: EditGuard,
        #[arg(long)]
        clause: ClauseNumber,
    },
    /// Move a clause to its final one-based position.
    #[command(
        after_help = "Example: pisct --workspace demo plan move-section P01 --epoch 6 --draft 5 --clause 2 --parent 1 --position 1\nOmit --parent to move under the document title. Read document P01 --draft for current clauses; no private section IDs are used."
    )]
    MoveSection {
        #[command(flatten)]
        guard: EditGuard,
        #[arg(long)]
        clause: ClauseNumber,
        #[arg(long)]
        parent: Option<ClauseNumber>,
        #[arg(long)]
        position: u32,
    },
    /// Remove a draft path subtree and its incident references/relationships.
    #[command(
        after_help = "Example: pisct --workspace demo plan remove-subtree P01/I03 --epoch 7 --draft 6\nThis edits only the draft; semantic historical erasure is a separate purge command. Read status P01 --source draft --collection children."
    )]
    RemoveSubtree {
        #[command(flatten)]
        guard: EditGuard,
    },
    /// Move only an unissued subtree to a compatible unused path.
    #[command(
        after_help = "Example: pisct --workspace demo plan move-subtree P01/I03 P01/I07 --epoch 7 --draft 6\nRead current draft children and live owners first. Issued prefixes cannot be reparented or recycled. Gaps are valid."
    )]
    MoveSubtree {
        #[command(flatten)]
        guard: EditGuard,
        destination: PlanningPath,
    },
    /// Replace this path's complete scopes using a JSON array of GitScope values.
    #[command(
        after_help = "Example: pisct --workspace demo plan set-scopes P01/I01/S01/C01/T01 --epoch 7 --draft 6 --scopes scopes.json\nScopes: [{\"repository\":\"source\",\"selector\":{\"subtree\":\"src\"}}]\nSelectors: \"entire_repository\", {\"exact\":\"src/lib.rs\"}, {\"subtree\":\"src\"}. An empty array clears scopes. Scopes partition ownership across the project; do not repeat child scopes on ancestors. Logical repositories are read with read repository NAME; filesystem roots are never inferred."
    )]
    SetScopes {
        #[command(flatten)]
        guard: EditGuard,
        #[arg(long)]
        scopes: PathBuf,
    },
    /// Add one task or cycle dependency (predecessor -> dependent).
    #[command(
        after_help = "Example: pisct --workspace demo plan add-dependency P01 P01/I01/S01/C01 P01/I01/S01/C02 --epoch 8 --draft 7\nTasks stay within one cycle; cycle edges stay within one sequence. Read status P01 --source draft --collection relationships. Publication checks completed graph validity."
    )]
    AddDependency {
        #[command(flatten)]
        guard: DraftGuard,
        predecessor: PlanningPath,
        dependent: PlanningPath,
    },
    /// Remove one exact predecessor -> dependent draft edge.
    #[command(
        after_help = "Example: pisct --workspace demo plan remove-dependency P01 P01/I01/S01/C01 P01/I01/S01/C02 --epoch 9 --draft 8\nRead status P01 --source draft --collection relationships; removal does not rewrite published dependencies."
    )]
    RemoveDependency {
        #[command(flatten)]
        guard: DraftGuard,
        predecessor: PlanningPath,
        dependent: PlanningPath,
    },
    /// Add an explicitly named reference to one planning clause.
    #[command(
        after_help = "Example: pisct --workspace demo plan add-reference P01 objective P01 1 --epoch 9 --draft 8\nRead document P01 --draft for the clause. Publication freezes the reference at an exact immutable path/version/clause."
    )]
    AddReference {
        #[command(flatten)]
        guard: DraftGuard,
        name: String,
        target: PlanningPath,
        clause: ClauseNumber,
    },
    /// Remove one project-scoped reference name from the draft.
    #[command(
        after_help = "Example: pisct --workspace demo plan remove-reference P01 objective --epoch 10 --draft 9\nRead status P01 --source draft --collection relationships for the current registry."
    )]
    RemoveReference {
        #[command(flatten)]
        guard: DraftGuard,
        name: String,
    },
    /// Add lineage: supersedes, reopens, remediates, split_from, or merged_from.
    #[command(
        after_help = "Example: pisct --workspace demo plan add-lineage P01 P01/I01 P01/I02 --kind split_from --epoch 10 --draft 9\nRead draft relationships; publication resolves and validates exact versions. Lineage is project-local and generation-ordered."
    )]
    AddLineage {
        #[command(flatten)]
        guard: DraftGuard,
        #[arg(long, value_parser = ["supersedes", "reopens", "remediates", "split_from", "merged_from"])]
        kind: String,
        source: PlanningPath,
        target: PlanningPath,
    },
    /// Remove one exact draft lineage edge.
    #[command(
        after_help = "Example: pisct --workspace demo plan remove-lineage P01 P01/I01 P01/I02 --kind split_from --epoch 11 --draft 10\nRead status P01 --source draft --collection relationships first."
    )]
    RemoveLineage {
        #[command(flatten)]
        guard: DraftGuard,
        #[arg(long, value_parser = ["supersedes", "reopens", "remediates", "split_from", "merged_from"])]
        kind: String,
        source: PlanningPath,
        target: PlanningPath,
    },
    /// Freeze a fully valid draft as a candidate. This does not accept planning.
    #[command(
        after_help = "Example: pisct --workspace demo plan publish-draft P01 --epoch 12 --draft 11 --accepted 1\nRead status P01 --source draft. Omit --accepted only if no accepted planning exists. --supersedes names an existing unconfirmed candidate. Frozen review and explicit coordinator confirmation follow separately."
    )]
    PublishDraft {
        #[command(flatten)]
        guard: DraftGuard,
        #[arg(long)]
        accepted: Option<u32>,
        #[arg(long)]
        supersedes: Option<u32>,
    },
    /// Read exact impact and candidate confirmation guards without mutation.
    #[command(
        after_help = "Example: pisct --workspace demo plan preview-candidate P01 --candidate 2\nObtain candidate from status P01. This read lists affected owners/blockers and returns an exact confirmation command only when eligible."
    )]
    PreviewCandidate {
        project: ProjectPath,
        #[arg(long)]
        candidate: u32,
    },
    /// Explicitly confirm the reviewed candidate at the preview's observed epoch.
    #[command(
        after_help = "Example: pisct --workspace demo plan confirm-candidate P01 --candidate 2 --epoch 15\nUse the exact command returned by plan preview-candidate. Accepted review is evidence, not confirmation; affected live owners must return explicitly."
    )]
    ConfirmCandidate {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        candidate: u32,
    },
    /// Abandon a candidate without changing accepted planning.
    #[command(
        after_help = "Example: pisct --workspace demo plan abandon-candidate P01 --candidate 2 --epoch 15\nRead status P01 first. Published version numbers remain consumed immutable history."
    )]
    AbandonCandidate {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        candidate: u32,
    },
    /// Establish initial lifecycle evidence from a focused LifecycleBasisAuthority file.
    #[command(
        after_help = include_str!("help/basis.md")
    )]
    EstablishLifecycleBasis {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        basis: PathBuf,
    },
    /// Resolve one exact finding using a focused FindingResolution JSON file.
    #[command(
        after_help = "Example: pisct --workspace demo plan resolve-finding P01 --epoch 16 --resolution resolution.json\nFile: {\"finding\":{\"review\":\"P01/I01/S01/C01/T01/V01/R01\",\"number\":1},\"kind\":\"same_version_retry\",\"targets\":[\"P01/I01/S01/C01/T01/V01\"]}\nKinds: same_version_retry, confirmed_replacement, remediation. Read the exact source review first; targets are sorted unique immutable revisions, not newly invented authority."
    )]
    ResolveFinding {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        resolution: PathBuf,
    },
    /// Archive accepted planning without deleting its history.
    #[command(
        after_help = "Example: pisct --workspace demo plan archive P01 --epoch 17 --accepted 2\nRead status P01 for both guards. Unarchive preserves the same planning history; purge is separate."
    )]
    Archive {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        accepted: u32,
    },
    /// Restore an archived project to ordinary navigation.
    #[command(
        after_help = "Example: pisct --workspace demo plan unarchive P01 --epoch 18 --accepted 2\nRead status P01 for exact guards; this does not create a new accepted plan."
    )]
    Unarchive {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        accepted: u32,
    },
    /// Render accepted planning to plans/<workspace>/Pnn.md in a named attached repository.
    #[command(
        after_help = "Example: pisct --workspace demo plan generate P01 --epoch 18 --repository source --attachment-revision 1\nRead status P01 and read repository source for guards. This overwrites local edits to the fixed generator-owned file, or reports unchanged. It does not commit, publish, attest or advance authority. Concurrent later planning does not invalidate a captured export; rerun explicitly if desired."
    )]
    Generate {
        #[command(flatten)]
        guard: GuardedProject,
        #[arg(long)]
        repository: RepositoryName,
        #[arg(long)]
        attachment_revision: u64,
    },
}

fn patch(
    workspace: &WorkspaceName,
    guard: &DraftGuard,
    edits: Vec<DraftEdit>,
) -> Result<pisct_core::Command> {
    Ok(pisct_core::Command::PatchDraft(PatchDraft::new(
        guard.project.key(workspace),
        guard.project.epoch()?,
        DraftRevision::new(guard.draft)?,
        edits,
    )?))
}
fn edit(
    workspace: &WorkspaceName,
    guard: &EditGuard,
    value: DraftEdit,
) -> Result<pisct_core::Command> {
    Ok(pisct_core::Command::PatchDraft(PatchDraft::new(
        ProjectKey::new(workspace.clone(), guard.path.project()),
        ProjectEpoch::new(guard.epoch)?,
        DraftRevision::new(guard.draft)?,
        vec![value],
    )?))
}
fn section(
    workspace: &WorkspaceName,
    guard: &EditGuard,
    value: SectionEdit,
) -> Result<pisct_core::Command> {
    edit(
        workspace,
        guard,
        DraftEdit::EditDocument(DraftDocumentEdits::new(guard.path, vec![value])?),
    )
}

pub(super) async fn execute(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Command,
    input: &mut Inputs,
) -> Result<Response> {
    use pisct_core::Command as Core;
    let request = match command {
        Command::Create {
            project,
            document,
            tombstone_epoch,
        } => {
            let plan = DraftPlan::new(
                *project,
                vec![DraftEntity::new(
                    PlanningPath::Project(*project),
                    document.read(input)?,
                )],
                vec![],
                vec![],
                vec![],
                &CoreLimits::default(),
            )?;
            let key = ProjectKey::new(workspace.clone(), *project);
            Core::CreateProjectDraft(match tombstone_epoch {
                Some(epoch) => CreateProjectDraft::reuse(key, ProjectEpoch::new(*epoch)?, plan)?,
                None => CreateProjectDraft::new(key, plan)?,
            })
        }
        Command::StartDraft { guard, accepted } => Core::StartDraft(StartDraft::new(
            guard.key(workspace),
            guard.epoch()?,
            accepted.map(ProjectRevision::new).transpose()?,
        )),
        Command::Patch { guard, edits } => patch(workspace, guard, input.json(edits)?)?,
        Command::RebaseDraft {
            guard,
            accepted,
            plan,
        } => Core::RebaseDraft(RebaseDraft::new(
            guard.project.key(workspace),
            guard.project.epoch()?,
            DraftRevision::new(guard.draft)?,
            ProjectRevision::new(*accepted)?,
            input.json(plan)?,
        )?),
        Command::AbandonDraft { guard } => Core::AbandonDraft(AbandonDraft::new(
            guard.project.key(workspace),
            guard.project.epoch()?,
            DraftRevision::new(guard.draft)?,
        )),
        Command::AddDocument { guard, document } => edit(
            workspace,
            guard,
            DraftEdit::CreateEntity(DraftEntity::new(guard.path, document.read(input)?)),
        )?,
        Command::ReplaceDocument { guard, document } => edit(
            workspace,
            guard,
            DraftEdit::ReplaceDocument(DraftDocumentReplacement::new(
                guard.path,
                document.read(input)?,
            )),
        )?,
        Command::InsertSection {
            guard,
            parent,
            position,
            heading,
            body,
        } => section(
            workspace,
            guard,
            SectionEdit::insert(
                parent.clone(),
                *position,
                DocumentSection::new(
                    Heading::new(heading)?,
                    MarkdownBody::new(input.text(body)?)?,
                    Vec::new(),
                ),
            )?,
        )?,
        Command::ReplaceSection {
            guard,
            clause,
            heading,
            body,
        } => section(
            workspace,
            guard,
            SectionEdit::replace_content(
                clause.clone(),
                Heading::new(heading)?,
                MarkdownBody::new(input.text(body)?)?,
            ),
        )?,
        Command::RemoveSection { guard, clause } => {
            section(workspace, guard, SectionEdit::remove(clause.clone()))?
        }
        Command::MoveSection {
            guard,
            clause,
            parent,
            position,
        } => section(
            workspace,
            guard,
            SectionEdit::move_to(clause.clone(), parent.clone(), *position)?,
        )?,
        Command::RemoveSubtree { guard } => edit(
            workspace,
            guard,
            DraftEdit::RemoveSubtree(DraftSubtreeRemoval::new(guard.path)?),
        )?,
        Command::MoveSubtree { guard, destination } => edit(
            workspace,
            guard,
            DraftEdit::MoveSubtree(DraftSubtreeMove::new(guard.path, *destination)?),
        )?,
        Command::SetScopes { guard, scopes } => edit(
            workspace,
            guard,
            DraftEdit::SetGitScopes(DraftGitScopes::new(
                guard.path,
                input.json::<Vec<GitScope>>(scopes)?,
            )),
        )?,
        Command::AddDependency {
            guard,
            predecessor,
            dependent,
        } => patch(
            workspace,
            guard,
            vec![DraftEdit::AddDependency(DraftDependency::new(
                *predecessor,
                *dependent,
            )?)],
        )?,
        Command::RemoveDependency {
            guard,
            predecessor,
            dependent,
        } => patch(
            workspace,
            guard,
            vec![DraftEdit::RemoveDependency(DraftDependency::new(
                *predecessor,
                *dependent,
            )?)],
        )?,
        Command::AddReference {
            guard,
            name,
            target,
            clause,
        } => patch(
            workspace,
            guard,
            vec![DraftEdit::AddReference(DraftReference::new(
                ReferenceName::new(name)?,
                *target,
                clause.clone(),
            ))],
        )?,
        Command::RemoveReference { guard, name } => patch(
            workspace,
            guard,
            vec![DraftEdit::RemoveReference(ReferenceName::new(name)?)],
        )?,
        Command::AddLineage {
            guard,
            kind,
            source,
            target,
        } => patch(
            workspace,
            guard,
            vec![DraftEdit::AddLineage(DraftLineage::new(
                choice(kind)?,
                *source,
                *target,
            )?)],
        )?,
        Command::RemoveLineage {
            guard,
            kind,
            source,
            target,
        } => patch(
            workspace,
            guard,
            vec![DraftEdit::RemoveLineage(DraftLineage::new(
                choice(kind)?,
                *source,
                *target,
            )?)],
        )?,
        Command::PublishDraft {
            guard,
            accepted,
            supersedes,
        } => Core::PublishDraft(PublishDraft::new(
            guard.project.key(workspace),
            guard.project.epoch()?,
            DraftRevision::new(guard.draft)?,
            accepted.map(ProjectRevision::new).transpose()?,
            supersedes
                .map(|version| {
                    ProjectRevision::new(version)
                        .map(|revision| CandidateReference::new(guard.project.project, revision))
                })
                .transpose()?,
        )?),
        Command::PreviewCandidate { project, candidate } => {
            return super::read::navigate(
                application,
                workspace,
                NavigationQuery::Confirmation(ConfirmationContextQuery::new(
                    ProjectKey::new(workspace.clone(), *project),
                    CandidateReference::new(*project, ProjectRevision::new(*candidate)?),
                )?),
            )
            .await;
        }
        Command::ConfirmCandidate { guard, candidate } => {
            Core::ConfirmCandidate(ConfirmCandidate::new(
                guard.key(workspace),
                guard.epoch()?,
                CandidateReference::new(guard.project, ProjectRevision::new(*candidate)?),
            )?)
        }
        Command::AbandonCandidate { guard, candidate } => {
            Core::AbandonCandidate(AbandonCandidate::new(
                guard.key(workspace),
                guard.epoch()?,
                CandidateReference::new(guard.project, ProjectRevision::new(*candidate)?),
            )?)
        }
        Command::EstablishLifecycleBasis { guard, basis } => Core::EstablishLifecycleBasis(
            EstablishLifecycleBasis::new(guard.key(workspace), guard.epoch()?, input.json(basis)?)?,
        ),
        Command::ResolveFinding { guard, resolution } => Core::ResolveFinding(ResolveFinding::new(
            guard.key(workspace),
            guard.epoch()?,
            input.json(resolution)?,
        )?),
        Command::Archive { guard, accepted } | Command::Unarchive { guard, accepted } => {
            Core::SetProjectArchived(SetProjectArchived::new(
                guard.key(workspace),
                guard.epoch()?,
                ProjectRevision::new(*accepted)?,
                matches!(command, Command::Archive { .. }),
            ))
        }
        Command::Generate {
            guard,
            repository,
            attachment_revision,
        } => {
            return super::repository::generate(
                application,
                workspace,
                guard,
                repository,
                *attachment_revision,
            )
            .await;
        }
    };
    Ok(Response::mutation(
        workspace,
        application
            .command_core(workspace, HostExecutionContext::Coordinator, request)
            .await?,
    ))
}
