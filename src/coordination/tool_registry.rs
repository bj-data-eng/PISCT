use std::{fmt, str::FromStr};

use rmcp::{model::Tool, schemars::JsonSchema};
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    doc,
    doc = "Exact name of an MCP operation compiled into [`crate::CoordinationService`].\n\n\
           [`std::fmt::Display`] and serialization produce the canonical snake-case MCP \
           name. [`std::str::FromStr`] accepts only that exact, case-sensitive name and \
           returns [`ToolNameParseError`] for any other input."
)]
pub enum ToolName {
    #[cfg_attr(
        doc,
        doc = "Selects an execution workspace and starts a project (`coordinator_start`)."
    )]
    CoordinatorStart,
    #[cfg_attr(
        doc,
        doc = "Selects the next eligible coordination action (`coordinator_next`)."
    )]
    CoordinatorNext,
    #[cfg_attr(
        doc,
        doc = "Compiles the frozen prompt for the selected action (`coordinator_prompt`)."
    )]
    CoordinatorPrompt,
    #[cfg_attr(
        doc,
        doc = "Creates the next server-allocated hierarchy item (`coordinator_create`)."
    )]
    CoordinatorCreate,
    #[cfg_attr(
        doc,
        doc = "Directly reopens one closed P/I/S/C/T generation with selective reconciliation (`coordinator_reopen`)."
    )]
    CoordinatorReopen,
    #[cfg_attr(
        doc,
        doc = "Applies a validated edit to structured coordination content (`coordinator_edit`)."
    )]
    CoordinatorEdit,
    #[cfg_attr(
        doc,
        doc = "Publishes an immutable document revision (`coordinator_publish`)."
    )]
    CoordinatorPublish,
    #[cfg_attr(
        doc,
        doc = "Runs the accepted-tree checks for an action (`coordinator_verify`)."
    )]
    CoordinatorVerify,
    #[cfg_attr(
        doc,
        doc = "Records a worker or reviewer return for coordinator processing (`coordinator_submit`)."
    )]
    CoordinatorSubmit,
    #[cfg_attr(doc, doc = "Reads current coordination state (`coordinator_status`).")]
    CoordinatorStatus,
    #[cfg_attr(
        doc,
        doc = "Generates the current derived planning artifact (`coordinator_generate`)."
    )]
    CoordinatorGenerate,
    #[cfg_attr(
        doc,
        doc = "Compiles a worker's frozen assignment prompt (`worker_prompt`)."
    )]
    WorkerPrompt,
    #[cfg_attr(
        doc,
        doc = "Runs accepted-tree checks for a worker assignment (`worker_verify`)."
    )]
    WorkerVerify,
    #[cfg_attr(
        doc,
        doc = "Compiles a reviewer's frozen assignment prompt (`reviewer_prompt`)."
    )]
    ReviewerPrompt,
    #[cfg_attr(
        doc,
        doc = "Runs accepted-tree checks for a reviewer assignment (`reviewer_verify`)."
    )]
    ReviewerVerify,
    #[cfg_attr(
        doc,
        doc = "Reads a bounded page of a structured document (`document_read`)."
    )]
    DocumentRead,
    #[cfg_attr(
        doc,
        doc = "Searches bounded structured-document content (`document_search`)."
    )]
    DocumentSearch,
    #[cfg_attr(doc, doc = "Creates one bounded atomic issue batch (`issue_create`).")]
    IssueCreate,
    #[cfg_attr(
        doc,
        doc = "Searches current issue meaning as one concise page (`issue_search`)."
    )]
    IssueSearch,
    #[cfg_attr(
        doc,
        doc = "Reads one complete issue and bounded activity page (`issue_read`)."
    )]
    IssueRead,
    #[cfg_attr(
        doc,
        doc = "Applies one bounded atomic issue update batch (`issue_update`)."
    )]
    IssueUpdate,
    #[cfg_attr(
        doc,
        doc = "Reads bounded Git evidence for a coordination scope (`git_evidence`)."
    )]
    GitEvidence,
    #[cfg_attr(
        doc,
        doc = "Validates a proposed commit message without repository state (`commit_validate`)."
    )]
    CommitValidate,
    #[cfg_attr(
        doc,
        doc = "Returns the validated loopback dashboard URL (`dashboard_open`)."
    )]
    DashboardOpen,
    #[cfg_attr(doc, doc = "Describes one compiled MCP operation (`tool_help`).")]
    ToolHelp,
    #[cfg_attr(
        doc,
        doc = "Applies an explicitly authorized modeled recovery transition (`admin_correct`)."
    )]
    AdminCorrect,
    #[cfg_attr(
        doc,
        doc = "Imports a validated bootstrap packet atomically (`admin_import`)."
    )]
    AdminImport,
    #[cfg_attr(
        doc,
        doc = "Previews or executes an explicitly authorized workspace purge (`admin_purge`)."
    )]
    AdminPurge,
}

impl ToolName {
    /// Every compiled operation name in canonical registry order.
    ///
    /// Each member's [`std::fmt::Display`] value is the corresponding MCP method
    /// name returned by [`crate::CoordinationService::declared_tool_names`].
    pub const ALL: [Self; 28] = [
        Self::CoordinatorStart,
        Self::CoordinatorNext,
        Self::CoordinatorPrompt,
        Self::CoordinatorCreate,
        Self::CoordinatorReopen,
        Self::CoordinatorEdit,
        Self::CoordinatorPublish,
        Self::CoordinatorVerify,
        Self::CoordinatorSubmit,
        Self::CoordinatorStatus,
        Self::CoordinatorGenerate,
        Self::WorkerPrompt,
        Self::WorkerVerify,
        Self::ReviewerPrompt,
        Self::ReviewerVerify,
        Self::DocumentRead,
        Self::DocumentSearch,
        Self::IssueCreate,
        Self::IssueSearch,
        Self::IssueRead,
        Self::IssueUpdate,
        Self::GitEvidence,
        Self::CommitValidate,
        Self::DashboardOpen,
        Self::ToolHelp,
        Self::AdminCorrect,
        Self::AdminImport,
        Self::AdminPurge,
    ];

    #[must_use]
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::CoordinatorStart => "coordinator_start",
            Self::CoordinatorNext => "coordinator_next",
            Self::CoordinatorPrompt => "coordinator_prompt",
            Self::CoordinatorCreate => "coordinator_create",
            Self::CoordinatorReopen => "coordinator_reopen",
            Self::CoordinatorEdit => "coordinator_edit",
            Self::CoordinatorPublish => "coordinator_publish",
            Self::CoordinatorVerify => "coordinator_verify",
            Self::CoordinatorSubmit => "coordinator_submit",
            Self::CoordinatorStatus => "coordinator_status",
            Self::CoordinatorGenerate => "coordinator_generate",
            Self::WorkerPrompt => "worker_prompt",
            Self::WorkerVerify => "worker_verify",
            Self::ReviewerPrompt => "reviewer_prompt",
            Self::ReviewerVerify => "reviewer_verify",
            Self::DocumentRead => "document_read",
            Self::DocumentSearch => "document_search",
            Self::IssueCreate => "issue_create",
            Self::IssueSearch => "issue_search",
            Self::IssueRead => "issue_read",
            Self::IssueUpdate => "issue_update",
            Self::GitEvidence => "git_evidence",
            Self::CommitValidate => "commit_validate",
            Self::DashboardOpen => "dashboard_open",
            Self::ToolHelp => "tool_help",
            Self::AdminCorrect => "admin_correct",
            Self::AdminImport => "admin_import",
            Self::AdminPurge => "admin_purge",
        }
    }
}

impl fmt::Display for ToolName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Error returned when a string is not an exact compiled MCP operation name.
///
/// [`std::fmt::Display`] identifies the rejected input as an unknown MCP
/// operation. The error has no underlying source.
pub struct ToolNameParseError(String);

impl fmt::Display for ToolNameParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "unknown MCP operation '{}'", self.0)
    }
}

impl std::error::Error for ToolNameParseError {}

impl FromStr for ToolName {
    type Err = ToolNameParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|name| name.as_str() == value)
            .ok_or_else(|| ToolNameParseError(value.to_owned()))
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ToolHelpRequest {
    /// Exact MCP operation name.
    pub(super) tool: ToolName,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
#[cfg_attr(
    doc,
    doc = "Finalized MCP descriptor and compact agent-readable help for one operation.\n\n\
           Values are returned by [`crate::CoordinationService::describe_tool`]. They \
           expose the same compiled descriptor used for routing and can render its usage \
           contract without opening storage or starting a runtime."
)]
pub struct ToolHelpView {
    tool: Tool,
    #[serde(skip)]
    #[schemars(skip)]
    name: ToolName,
}

impl ToolHelpView {
    #[must_use]
    pub(super) const fn new(name: ToolName, tool: Tool) -> Self {
        Self { tool, name }
    }

    #[must_use]
    /// Returns the finalized MCP descriptor for the operation.
    ///
    /// The descriptor includes the registered name, description, input and output
    /// schemas, and behavior annotations supplied by the compiled router.
    pub const fn tool(&self) -> &Tool {
        &self.tool
    }

    #[must_use]
    /// Renders concise agent-readable usage help for the operation.
    ///
    /// The output begins with the canonical operation name and includes its
    /// purpose, minimal example, precondition, effect, recovery, and related
    /// registered operations.
    pub fn compact(&self) -> String {
        let tool = self.tool();
        let usage = self.name.usage();
        let purpose = self.name.semantic_purpose(tool.description.as_deref());
        let precondition = format!("{} {}", usage.accepted_path_kinds, usage.preconditions);
        let related = self
            .name
            .related_tools()
            .iter()
            .map(|tool| tool.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let mut output = format!("{}\n", tool.name);
        append_section(&mut output, "Purpose", purpose);
        append_section(&mut output, "Example", usage.example);
        append_section(&mut output, "Precondition", &precondition);
        append_section(&mut output, "Effect", usage.effects);
        append_section(&mut output, "Recovery", usage.recovery);
        append_section(
            &mut output,
            "Related tools",
            if related.is_empty() { "none" } else { &related },
        );
        output
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ToolUsage {
    accepted_path_kinds: &'static str,
    preconditions: &'static str,
    effects: &'static str,
    recovery: &'static str,
    example: &'static str,
}

impl ToolUsage {
    const fn new(
        accepted_path_kinds: &'static str,
        preconditions: &'static str,
        effects: &'static str,
        recovery: &'static str,
        example: &'static str,
    ) -> Self {
        Self {
            accepted_path_kinds,
            preconditions,
            effects,
            recovery,
            example,
        }
    }
}

const COORDINATOR_START_USAGE: ToolUsage = ToolUsage::new(
    "Project action path only: Pxx.",
    "Trusted caller metadata resolves the active workspace that owns the existing project; an optional execution_workspace is one canonical active WorkspaceProvenanceKey.",
    "Atomically starts lifecycle and freezes the selected execution workspace ID, incarnation, provenance, and repository identity without loading policy, registering a worktree, or freezing Git basis.",
    "Create a missing project with coordinator_create; after stale_workspace re-read workspace state, while a conflicting repeated selection must retain the original binding.",
    r#"{"path":"P01"}"#,
);
const COORDINATOR_NEXT_USAGE: ToolUsage = ToolUsage::new(
    "Any canonical P/I/S/C/T action scope; never a Vxx revision path.",
    "Inspect requires one authorized scope. Checkout additionally requires one exact affordance returned by a current inspect result.",
    "Inspect returns every bounded legal task and ready-cycle affordance without mutation; checkout revalidates and reserves only the selected action.",
    "After stale_generation or action_unavailable, repeat inspect at the recovery scope and select a current affordance; after response_too_large, inspect at the supplied narrower scope.",
    r#"{"mode":"inspect","scope":"P01/I01"}"#,
);
const COORDINATOR_PROMPT_USAGE: ToolUsage = ToolUsage::new(
    "Planning mode takes one project Pxx; assignment mode takes one exact checked-out coordinator P/I/S/C/T action.",
    "Planning mode is repository-worktree bound and opens or resumes the one current initial, active replacement, or direct-reopen project session; assignment mode retains its exact generation and context guard.",
    "Planning mode returns the complete live planning-session context and live creation authority; assignment mode returns the byte-stable frozen assignment prompt and any eligible creation context.",
    "Repeat planning mode after a stale planning guard; use coordinator_status or coordinator_next when an assignment guard is stale.",
    r#"{"mode":"planning","path":"P01"}"#,
);
const COORDINATOR_CREATE_USAGE: ToolUsage = ToolUsage::new(
    "Choose allocate for P/I/S/T allocation; create cycles only by replaying one exact reviewed materialize_cycle request from coordinator_next.",
    "Trusted caller metadata resolves one actor repository. Child allocation requires the exact current drafting-session authority; materialization additionally requires the exact current sequence generation, digest, predecessor receipts, availability digest, and cursor.",
    "Atomically allocates one ordinary hierarchy item or consumes one reviewed cycle declaration exactly once. Ordinary allocation never creates a sequence child.",
    "Exact retries return the original result. Re-inspect coordinator_next after any stale materialization basis.",
    r#"{"operation":"allocate","parent":null,"title":"Project","expected_workspace_cursor":0,"authorization":null}"#,
);
const COORDINATOR_REOPEN_USAGE: ToolUsage = ToolUsage::new(
    "One existing canonical closed project, initiative, sequence, cycle, or task path.",
    "expected_generation is the selected closed document generation, reason is normalized nonempty UTF-8, and no conflicting reconciliation is active.",
    "Advances only the selected document generation, opens its applicable C/I/P reconciliation chain, selectively invalidates and reseeds affected actions, and returns the complete receipt.",
    "Exact retries return the byte-equivalent receipt even after later progress. After stale_generation or reopen_unavailable, inspect fresh scoped status before rebuilding the request.",
    r#"{"path":"P01/I01/S01/C01/T01","expected_generation":1,"reason":"Reuse this task generation"}"#,
);
const COORDINATOR_EDIT_USAGE: ToolUsage = ToolUsage::new(
    "Existing P/I/S/C/T document path; sequence operations apply only to S paths, and dependency operations remain task-only.",
    "The caller workspace is registered, expected_generation matches, and any current planning session supplies its exact drafting guard; candidate-review sessions are immutable.",
    "Atomically applies document and sequence authoring for reviewed declarations and returns either the exact document receipt or sequence_edited generation, workspace cursor, allocated paths, and sequence digest; legacy task dependency edits remain supported but cannot be combined with sequence operations, and declarations never create lifecycle cycle work.",
    "Read the current document or status after stale_generation, then rebuild the complete atomic batch from the returned inspect recovery; invalid or inapplicable batches write nothing.",
    r#"{"path":"P01/I01/S01","expected_generation":0,"document_operations":[],"dependency_operations":[],"sequence_operations":[{"operation":"declare_cycle","title":"Build","outcome":"Implement one bounded cycle","repository":"pisct","specification_sections":[{"path":"P01","section_id":"01890f4e-7b6a-7001-8000-000000000001"}],"entry_conditions":["Reviewed sequence"],"exit_evidence":["Published main"],"handoff":"Review handoff"}],"expected_workspace_cursor":3}"#,
);
const COORDINATOR_PUBLISH_USAGE: ToolUsage = ToolUsage::new(
    "Document revision: P/I/S/C/T. Planning snapshot and publication: project Pxx. Snapshot members: immutable P/I/S/C/T/Vxx paths.",
    "Planning snapshots carry the exact current drafting-session ID, generation, context, repository basis, and project-wide quiescence; other variants retain their exact generation or frozen publication authority.",
    "Publishes an immutable revision or snapshot, or prepares/attests one journaled publication operation; an S revision freezes its reviewed sequence generation, revision, graph digest, and deterministic rendering.",
    "Read coordinator_status before retrying; reconcile any recorded publication state with its exact digest and expected HEAD.",
    r#"{"command":{"operation":"document_revision","path":"P01/I01","expected_generation":1}}"#,
);
const COORDINATOR_VERIFY_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out coordinator P/I/S/C/T action path; never a Vxx revision path.",
    "Path, generation, context digest, accepted check policy, frozen planning basis, and caller worktree all match.",
    "Runs the action's explicit task_focused, cycle_unit, initiative_full, or project_finalization accepted-tree profile and persists a complete exact-basis required-gate result when one is reached.",
    "Read coordinator_status for persisted gate evidence; correct the work or obtain a fresh assignment before rerunning stale guards.",
    r#"{"path":"P01/I01/S01/C01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const COORDINATOR_SUBMIT_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out P/I/S/C/T assignment or exact current project planning session; never a Vxx revision path.",
    "Assignment guards retain their required gate; planning withdrawal requires an unreserved evidence-free candidate and planning return requires a drafting session.",
    "Records one closed assignment outcome, withdraws an eligible immutable candidate, or returns and archives one abandoned planning session while preserving history.",
    "Retry the exact normalized guarded request to recover the byte-equal durable receipt; changed or stale intent has no effect.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","outcome":{"disposition":"completed"}}"#,
);
const COORDINATOR_STATUS_USAGE: ToolUsage = ToolUsage::new(
    "Exactly one workspace, scope, review_records, or recovery concern.",
    "Trusted caller-workspace metadata is present; scoped concerns belong to that registered workspace.",
    "Returns one bounded concern without mutation; scoped status includes current planning, sprawl, resolution, cleanup, and finalization facts; workspace, scope, and review records are concise-only, while recovery is structured.",
    "Use only the complete returned continuation or fresh-first-page recovery; status itself is safe to repeat.",
    r#"{"concern":"workspace"}"#,
);
const COORDINATOR_GENERATE_USAGE: ToolUsage = ToolUsage::new(
    "Project action path only: Pxx.",
    "The current coordinator generation action owns the caller worktree and an exact accepted planning snapshot.",
    "Preview emits deterministic Git-like drift rows and one exact --basis line without mutation; apply requires that complete basis and returns one structured receipt.",
    "Read coordinator_status to reconcile an interrupted prepared or committed generation operation before retrying.",
    r#"{"path":"P01","mode":"preview"}"#,
);
const WORKER_PROMPT_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out worker P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata identifies the exact registered worktree for one active worker assignment matching the path.",
    "Returns the immutable worker envelope without persisting identity or state.",
    "Return the prompt failure to the coordinator; never inspect storage, start a server, or choose another assignment.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const WORKER_VERIFY_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out worker P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata and the worker assignment, generation, context digest, planning basis, check policy, and Git basis remain exact.",
    "Runs the selected task_focused accepted-tree checks and returns the exact tree, planning, check-policy, workflow, and command basis without writing coordination state.",
    "Return stale or unavailable verification as a blocker; the coordinator obtains any fresh assignment or plugin action.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const REVIEWER_PROMPT_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out reviewer P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata identifies the exact registered worktree for one active reviewer assignment matching the path.",
    "Returns the immutable review envelope with bounded direct or recursive Git evidence and no state mutation.",
    "Return the prompt failure to the coordinator; never inspect storage, start a server, or infer another scope.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const REVIEWER_VERIFY_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out reviewer P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata and the reviewer assignment, generation, context digest, planning basis, check policy, and Git basis remain exact.",
    "Runs the selected boundary verification profile and returns the exact tree, planning, check-policy, workflow, and command basis without persisting reviewer identity, evidence, or state.",
    "Return stale or unavailable verification as a blocker; the coordinator obtains any fresh assignment or plugin action.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const DOCUMENT_READ_USAGE: ToolUsage = ToolUsage::new(
    "One copied guarded outline source or 1..=128 copied source/section_id selectors with an explicit archived policy.",
    "The caller repository resolves to the owning workspace; mutable guards remain current and immutable revision sources exist.",
    "Returns exact raw UTF-8 body frames or outline rows, with paging only between complete frames and one complete continuation request.",
    "After mutable guards stale, repeat document_search; immutable revisions remain stable. Narrow selection or limits after bounded failures.",
    r#"{"selection":{"kind":"outline","source":{"kind":"revision","revision_path":"P01/I01/V01"}}}"#,
);
const DOCUMENT_SEARCH_USAGE: ToolUsage = ToolUsage::new(
    "Canonical P/I/S/C/T search scope.",
    "The caller repository resolves to the owning registered workspace and the scope exists.",
    "Returns ordered line-safe matches with copyable source and section_id tokens plus at most one complete continuation request.",
    "Narrow the scope, query, result limit, or excerpt bound and retry.",
    r#"{"basis":{"kind":"explicit_revisions","revision_paths":["P01/I01/V01"]},"scope":"P01/I01","query":{"kind":"literal","value":"dependency"},"fields":["body"]}"#,
);
const ISSUE_CREATE_USAGE: ToolUsage = ToolUsage::new(
    "One through 512 ordered rows attached to existing canonical P/I/S/C/T paths, including completed or archived entities.",
    "Trusted request-local caller metadata authorizes every attachment and reference; file references name present tracked or untracked files in that checked-out worktree, commit references use its canonical Git repository, and expected_issue_cursor is current.",
    "Preflights exact reference identity and kind, atomically creates the complete batch, advances the issue cursor once, and returns recognizable summaries with complete next mutation guards.",
    "Exact normalized retries return the original byte-equivalent result. A changed stale request returns only the current mutation guard; rebuild the whole batch with that guard.",
    r#"{"expected_issue_cursor":0,"rows":[{"path":"P01/I01","title":"Track integration gap","body":"The adapter contract needs resolution.","priority":"high","labels":[],"attributes":{},"references":[]}]}"#,
);
const ISSUE_SEARCH_USAGE: ToolUsage = ToolUsage::new(
    "One existing canonical P/I/S/C/T scope, optionally including parsed descendants.",
    "Trusted request-local caller metadata authorizes the scope; filters are closed literal predicates and later pages repeat the returned issue cursor and after value.",
    "Returns one deterministic concise current-issue page and one cursor line; an empty page adds one normalized first-page retry, while a nonterminal page adds at most one copyable continuation.",
    "Restart with the supplied first-page recovery after stale_generation; otherwise correct invalid filters or narrow the bounded request.",
    r#"{"scope":"P01/I01","include_descendants":true,"sort":"updated_desc","limit":32}"#,
);
const ISSUE_READ_USAGE: ToolUsage = ToolUsage::new(
    "One server-owned issue identity; a continuation repeats its activity position, limit, and pinned issue cursor.",
    "Trusted request-local caller metadata authorizes the issue's immutable attachment before content is returned; limit is 1 through 128.",
    "Returns complete current issue content, its exact mutation guard, ascending bounded activity, and one closed structured continuation without a text mirror.",
    "Restart with the supplied first-page request after stale_generation; retain mutation_guard for a later issue_update.",
    r#"{"issue_id":"018f0f5e-89ab-7def-8123-456789abcdef","limit":32}"#,
);
const ISSUE_UPDATE_USAGE: ToolUsage = ToolUsage::new(
    "One through 128 distinct server-owned issue identities with one through 16 ordered edit, comment, or transition actions each.",
    "Trusted request-local caller metadata authorizes every immutable attachment and replacement reference; files use that checked-out worktree, commits use its canonical Git repository, and all mutation guards are current.",
    "Preflights and atomically applies every action, advances each revision per action and the issue cursor once, and returns complete next mutation guards.",
    "Exact normalized retries return the original byte-equivalent result. A changed stale request returns only the first current complete mutation guard.",
    r#"{"expected_issue_cursor":1,"rows":[{"issue_id":"018f0f5e-89ab-7def-8123-456789abcdef","expected_revision":1,"actions":[{"action":"comment","body":"Captured reproduction."}]}]}"#,
);
const GIT_EVIDENCE_USAGE: ToolUsage = ToolUsage::new(
    "Canonical P/I/S/C/T evidence scope.",
    "The caller repository resolves to the owning registered workspace and the scope belongs to one registered project.",
    "Returns exactly one direct or recursive aggregation of captured commits, subjects, change kinds, paths, repository bases, and producer spans.",
    "Narrow the scope when a bounded-evidence limit is reached; correct workspace or path mismatches before retrying.",
    r#"{"path":"P01/I01/S01/C01","aggregation":"direct"}"#,
);
const COMMIT_VALIDATE_USAGE: ToolUsage = ToolUsage::new(
    "No hierarchy path.",
    "A complete proposed commit message is available; no workspace, Git, or Turso context is required.",
    "Returns valid or bounded invalid diagnostic rows as one concise line-safe result without echo or structured mirror.",
    "Correct the reported stable violations and retry with the complete message.",
    r#"{"message":"fix(coordination): correct lifecycle"}"#,
);
const DASHBOARD_OPEN_USAGE: ToolUsage = ToolUsage::new(
    "Optional P/I/S/C/T focus; required when the caller workspace has multiple projects.",
    "Trusted caller-workspace metadata is present and any supplied focus is registered and unambiguous.",
    "Returns the canonical loopback dashboard URL and widget result without changing coordination state.",
    "Supply an exact focus for ambiguity; report plugin startup or registration failure instead of starting a development server.",
    r#"{}"#,
);
const TOOL_HELP_USAGE: ToolUsage = ToolUsage::new(
    "No hierarchy path; tool is one exact registered MCP operation name.",
    "The operation is present in the finalized router; no workspace metadata or Turso state is required.",
    "Returns semantic help only: purpose, minimal example, precondition, effect, recovery, and related tools; tools/list remains schema authority.",
    "Use tools/list to obtain the exact registered name, then retry; never inspect source or storage for the contract.",
    r#"{"tool":"coordinator_next"}"#,
);
const ADMIN_CORRECT_USAGE: ToolUsage = ToolUsage::new(
    "Exact affected P/I/S/C/T action path; never a Vxx revision path.",
    "The coordinator has explicit recovery authority and supplies the exact current generation, context where required, and reason.",
    "Applies only the selected modeled return, reopen, finding-resolution, or reservation-release transition.",
    "Read fresh status and retry only with current guards; never edit Turso or invent an unmodeled transition.",
    r#"{"correction":{"operation":"release_reservation","path":"P01/I01/S01/C01/T01","generation":1,"reason":"agent exited"}}"#,
);
const ADMIN_IMPORT_USAGE: ToolUsage = ToolUsage::new(
    "project_folder is one normalized repository-relative plans/Pxx-* folder; expected_workspace_cursor is the exact current allocation cursor or bootstrap zero.",
    "The caller workspace is trusted and the complete strict manifest-v3 packet, including sorted retired allocation evidence, is valid and internally consistent.",
    "Validates read-only first, then imports workspace bootstrap when needed, full hierarchy/history, V01 revisions, candidate snapshot, and repository binding in one atomic transaction.",
    "Exact retries are idempotent and return the original result. Correct missing, malformed, wrong-kind, or unreadable inputs; retry only transient backend failures; re-read status after a stale cursor. Any failed import writes nothing.",
    r#"{"project_folder":"plans/P01-example","expected_workspace_cursor":0}"#,
);
const ADMIN_PURGE_USAGE: ToolUsage = ToolUsage::new(
    "Project action path only: Pxx.",
    "The user explicitly authorized the exact workspace purge; execution includes the current preview confirmation.",
    "Without confirmation returns a bound preview; with the exact confirmation hard-deletes that whole workspace.",
    "Request a fresh preview after any cursor or incarnation change; never reuse a stale confirmation.",
    r#"{"path":"P01"}"#,
);

impl ToolName {
    const fn usage(self) -> &'static ToolUsage {
        match self {
            Self::CoordinatorStart => &COORDINATOR_START_USAGE,
            Self::CoordinatorNext => &COORDINATOR_NEXT_USAGE,
            Self::CoordinatorPrompt => &COORDINATOR_PROMPT_USAGE,
            Self::CoordinatorCreate => &COORDINATOR_CREATE_USAGE,
            Self::CoordinatorReopen => &COORDINATOR_REOPEN_USAGE,
            Self::CoordinatorEdit => &COORDINATOR_EDIT_USAGE,
            Self::CoordinatorPublish => &COORDINATOR_PUBLISH_USAGE,
            Self::CoordinatorVerify => &COORDINATOR_VERIFY_USAGE,
            Self::CoordinatorSubmit => &COORDINATOR_SUBMIT_USAGE,
            Self::CoordinatorStatus => &COORDINATOR_STATUS_USAGE,
            Self::CoordinatorGenerate => &COORDINATOR_GENERATE_USAGE,
            Self::WorkerPrompt => &WORKER_PROMPT_USAGE,
            Self::WorkerVerify => &WORKER_VERIFY_USAGE,
            Self::ReviewerPrompt => &REVIEWER_PROMPT_USAGE,
            Self::ReviewerVerify => &REVIEWER_VERIFY_USAGE,
            Self::DocumentRead => &DOCUMENT_READ_USAGE,
            Self::DocumentSearch => &DOCUMENT_SEARCH_USAGE,
            Self::IssueCreate => &ISSUE_CREATE_USAGE,
            Self::IssueSearch => &ISSUE_SEARCH_USAGE,
            Self::IssueRead => &ISSUE_READ_USAGE,
            Self::IssueUpdate => &ISSUE_UPDATE_USAGE,
            Self::GitEvidence => &GIT_EVIDENCE_USAGE,
            Self::CommitValidate => &COMMIT_VALIDATE_USAGE,
            Self::DashboardOpen => &DASHBOARD_OPEN_USAGE,
            Self::ToolHelp => &TOOL_HELP_USAGE,
            Self::AdminCorrect => &ADMIN_CORRECT_USAGE,
            Self::AdminImport => &ADMIN_IMPORT_USAGE,
            Self::AdminPurge => &ADMIN_PURGE_USAGE,
        }
    }

    fn semantic_purpose(self, descriptor_purpose: Option<&str>) -> &str {
        match self {
            Self::CoordinatorCreate => {
                "Atomically allocate one ordinary hierarchy item or materialize one exact reviewed cycle declaration."
            }
            Self::CoordinatorStatus => {
                "Read bounded current coordination state for discovery or one canonical scope."
            }
            Self::IssueRead => "Read one complete issue and its bounded immutable activity.",
            _ => descriptor_purpose.unwrap_or("No purpose registered."),
        }
    }

    const fn related_tools(self) -> &'static [Self] {
        match self {
            Self::CoordinatorStart => &[
                Self::CoordinatorCreate,
                Self::CoordinatorNext,
                Self::CoordinatorStatus,
            ],
            Self::CoordinatorNext => &[
                Self::CoordinatorPrompt,
                Self::WorkerPrompt,
                Self::ReviewerPrompt,
                Self::CoordinatorStatus,
            ],
            Self::CoordinatorPrompt => &[
                Self::CoordinatorCreate,
                Self::CoordinatorEdit,
                Self::CoordinatorPublish,
                Self::CoordinatorStatus,
            ],
            Self::CoordinatorCreate => &[
                Self::CoordinatorStart,
                Self::CoordinatorPrompt,
                Self::CoordinatorStatus,
            ],
            Self::CoordinatorReopen => &[
                Self::CoordinatorNext,
                Self::CoordinatorPrompt,
                Self::CoordinatorStatus,
            ],
            Self::CoordinatorEdit => &[
                Self::DocumentRead,
                Self::CoordinatorPublish,
                Self::CoordinatorStatus,
            ],
            Self::CoordinatorPublish => &[
                Self::CoordinatorStatus,
                Self::CoordinatorSubmit,
                Self::CoordinatorGenerate,
            ],
            Self::CoordinatorVerify => &[Self::CoordinatorStatus, Self::CoordinatorSubmit],
            Self::CoordinatorSubmit => &[Self::CoordinatorStatus, Self::CoordinatorNext],
            Self::CoordinatorStatus => &[
                Self::CoordinatorNext,
                Self::CoordinatorPrompt,
                Self::ToolHelp,
            ],
            Self::CoordinatorGenerate => &[
                Self::CoordinatorStatus,
                Self::CoordinatorVerify,
                Self::CoordinatorSubmit,
                Self::CoordinatorPublish,
            ],
            Self::WorkerPrompt => &[Self::WorkerVerify, Self::CoordinatorSubmit],
            Self::WorkerVerify => &[Self::CoordinatorSubmit, Self::CoordinatorStatus],
            Self::ReviewerPrompt => &[
                Self::GitEvidence,
                Self::ReviewerVerify,
                Self::CoordinatorSubmit,
            ],
            Self::ReviewerVerify => &[Self::CoordinatorSubmit, Self::CoordinatorStatus],
            Self::DocumentRead => &[Self::DocumentSearch],
            Self::DocumentSearch => &[Self::DocumentRead],
            Self::IssueCreate => &[Self::IssueSearch, Self::IssueRead, Self::IssueUpdate],
            Self::IssueSearch => &[Self::IssueRead, Self::IssueCreate],
            Self::IssueRead => &[Self::IssueSearch, Self::IssueUpdate],
            Self::IssueUpdate => &[Self::IssueSearch, Self::IssueRead],
            Self::GitEvidence => &[Self::ReviewerPrompt],
            Self::CommitValidate | Self::ToolHelp => &[],
            Self::DashboardOpen => &[Self::CoordinatorStatus],
            Self::AdminCorrect => &[Self::CoordinatorStatus, Self::CoordinatorNext],
            Self::AdminImport => &[Self::CoordinatorStart, Self::CoordinatorStatus],
            Self::AdminPurge => &[Self::CoordinatorStatus],
        }
    }
}

fn append_section(output: &mut String, heading: &str, body: &str) {
    use std::fmt::Write as _;

    let _ = writeln!(output, "\n{heading}\n{body}");
}

#[cfg(test)]
mod tests {
    use super::{ToolName, ToolNameParseError};
    use crate::CoordinationService;
    use crate::coordination::role::control_contract::{
        CoordinatorCreateRequest, CoordinatorNextRequest,
        CoordinatorSubmitRequest as FinalCoordinatorSubmitRequest,
    };
    use crate::coordination::role::direct_reopen_contract::CoordinatorReopenRequest;
    use crate::coordination::role::issue_contract::{
        IssueCreateRequest, IssueReadRequest as FinalIssueReadRequest, IssueSearchRequest,
        IssueUpdateRequest,
    };
    use crate::coordination::{commit_message::ValidateCommitMessageRequest, role::*};
    use serde::de::DeserializeOwned;
    use std::str::FromStr as _;

    fn assert_example<T: DeserializeOwned>(value: &serde_json::Value, tool: ToolName) {
        serde_json::from_value::<T>(value.clone())
            .unwrap_or_else(|error| panic!("{tool} example is invalid: {error}"));
    }

    fn assert_example_deserializes(tool: ToolName, value: &serde_json::Value) {
        match tool {
            ToolName::CoordinatorStart => assert_example::<CoordinatorStartRequest>(value, tool),
            ToolName::CoordinatorNext => assert_example::<CoordinatorNextRequest>(value, tool),
            ToolName::CoordinatorPrompt => {
                assert_example::<CoordinatorPromptRequest>(value, tool);
            }
            ToolName::CoordinatorCreate => {
                assert_example::<CoordinatorCreateRequest>(value, tool);
            }
            ToolName::CoordinatorReopen => {
                assert_example::<CoordinatorReopenRequest>(value, tool);
            }
            ToolName::CoordinatorEdit => assert_example::<CoordinatorEditRequest>(value, tool),
            ToolName::CoordinatorPublish => {
                assert_example::<CoordinatorPublishRequest>(value, tool);
            }
            ToolName::CoordinatorVerify | ToolName::WorkerVerify | ToolName::ReviewerVerify => {
                assert_example::<VerifyRequest>(value, tool);
            }
            ToolName::CoordinatorSubmit => {
                assert_example::<FinalCoordinatorSubmitRequest>(value, tool);
            }
            ToolName::CoordinatorStatus => assert_example::<StatusRequest>(value, tool),
            ToolName::CoordinatorGenerate => {
                assert_example::<CoordinatorGenerateRequest>(value, tool);
            }
            ToolName::WorkerPrompt | ToolName::ReviewerPrompt => {
                assert_example::<PromptRequest>(value, tool);
            }
            ToolName::DocumentRead => assert_example::<DocumentReadInput>(value, tool),
            ToolName::DocumentSearch => assert_example::<DocumentSearchInput>(value, tool),
            ToolName::IssueCreate => assert_example::<IssueCreateRequest>(value, tool),
            ToolName::IssueSearch => assert_example::<IssueSearchRequest>(value, tool),
            ToolName::IssueRead => assert_example::<FinalIssueReadRequest>(value, tool),
            ToolName::IssueUpdate => assert_example::<IssueUpdateRequest>(value, tool),
            ToolName::GitEvidence => assert_example::<GitEvidenceRequest>(value, tool),
            ToolName::CommitValidate => {
                assert_example::<ValidateCommitMessageRequest>(value, tool);
            }
            ToolName::DashboardOpen => assert_example::<OpenDashboardRequest>(value, tool),
            ToolName::ToolHelp => assert_example::<super::ToolHelpRequest>(value, tool),
            ToolName::AdminCorrect => assert_example::<AdminCorrectionRequest>(value, tool),
            ToolName::AdminImport => assert_example::<AdminImportRequest>(value, tool),
            ToolName::AdminPurge => assert_example::<AdminPurgeRequest>(value, tool),
        }
    }

    #[test]
    fn every_tool_name_round_trips() {
        for tool in ToolName::ALL {
            assert_eq!(ToolName::from_str(tool.as_str()), Ok(tool));
            assert_eq!(tool.to_string(), tool.as_str());
        }
    }

    #[test]
    fn unknown_tool_name_is_rejected() {
        assert_eq!(
            ToolName::from_str("missing"),
            Err(ToolNameParseError("missing".into()))
        );
    }

    #[test]
    fn tool_help_is_semantic_not_descriptor_or_next_action() {
        assert_eq!(ToolName::ALL.len(), 28);
        assert_eq!(CoordinationService::declared_tool_names().len(), 28);
        for name in ToolName::ALL {
            let view = CoordinationService::describe_tool(name).expect("finalized registered tool");
            assert_eq!(view.tool().name, name.as_str());
            if !matches!(
                name,
                ToolName::CoordinatorNext | ToolName::CoordinatorStatus
            ) {
                let schema = serde_json::Value::Object(view.tool().input_schema.as_ref().clone());
                if let Some(branches) = schema
                    .get("oneOf")
                    .or_else(|| schema.get("anyOf"))
                    .and_then(serde_json::Value::as_array)
                {
                    assert!(branches.iter().all(|branch| {
                        branch.get("type") == Some(&serde_json::json!("object"))
                            && branch.get("additionalProperties")
                                == Some(&serde_json::Value::Bool(false))
                    }));
                } else {
                    assert_eq!(schema["additionalProperties"], false);
                }
            }
            let example: serde_json::Value =
                serde_json::from_str(name.usage().example).expect("one JSON object example");
            assert_example_deserializes(name, &example);
            assert!(
                name.related_tools()
                    .iter()
                    .all(|related| ToolName::ALL.contains(related) && *related != name)
            );
            let help = view.compact();
            assert!(help.starts_with(&format!("{}\n\nPurpose\n", name.as_str())));
            for heading in [
                "\nExample\n",
                "\nPrecondition\n",
                "\nEffect\n",
                "\nRecovery\n",
                "\nRelated tools\n",
            ] {
                assert!(help.contains(heading), "{name} omitted {heading:?}");
            }
            for rejected in [
                "Parameters",
                "Accepted path kinds",
                "Behavior hints",
                "Next action",
                "inputSchema",
                "outputSchema",
                "CoordinatorCreateRequest",
                "CoordinatorCreateResult",
                "format json",
            ] {
                assert!(!help.contains(rejected), "{name} exposed {rejected}");
            }
        }
        let edit_help = CoordinationService::describe_tool(ToolName::CoordinatorEdit)
            .expect("registered coordinator_edit")
            .compact();
        assert!(edit_help.contains("stale_generation"));
        assert!(edit_help.contains("inspect recovery"));
        assert!(!edit_help.contains("stale_workspace_cursor"));
    }
}
