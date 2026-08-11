use std::{collections::BTreeSet, fmt, str::FromStr};

use rmcp::{model::Tool, schemars::JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use super::role::ReadFormat;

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
        doc = "Opens one eligible completed parent for scoped reauthoring (`coordinator_reopen`)."
    )]
    CoordinatorReopen,
    #[cfg_attr(
        doc,
        doc = "Creates or mutates one first-class attached issue (`coordinator_issue`)."
    )]
    CoordinatorIssue,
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
    #[cfg_attr(
        doc,
        doc = "Reads one cursor-pinned issue list, detail, or history page (`issue_read`)."
    )]
    IssueRead,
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
    pub const ALL: [Self; 26] = [
        Self::CoordinatorStart,
        Self::CoordinatorNext,
        Self::CoordinatorPrompt,
        Self::CoordinatorCreate,
        Self::CoordinatorReopen,
        Self::CoordinatorIssue,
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
        Self::IssueRead,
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
            Self::CoordinatorIssue => "coordinator_issue",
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
            Self::IssueRead => "issue_read",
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

#[derive(Debug, Clone, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(super) struct ToolHelpRequest {
    /// Exact MCP operation name.
    pub(super) tool: ToolName,
    #[schemars(skip)]
    pub(super) format: Option<ReadFormat>,
}

impl<'de> Deserialize<'de> for ToolHelpRequest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct WireRequest {
            tool: ToolName,
        }

        let request = WireRequest::deserialize(deserializer)?;
        Ok(Self {
            tool: request.tool,
            format: None,
        })
    }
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
    /// parameters, accepted path kinds, preconditions, effects, next action,
    /// recovery, example, and behavior hints.
    pub fn compact(&self) -> String {
        let tool = self.tool();
        let usage = self.name.usage();
        let mut output = format!("{}\n", tool.name);
        if let Some(description) = &tool.description {
            output.push_str(description);
            output.push('\n');
        }
        output.push_str("\nParameters\n");
        render_object_fields(
            &JsonValue::Object(tool.input_schema.as_ref().clone()),
            0,
            &mut output,
        );
        append_section(
            &mut output,
            "Accepted path kinds",
            usage.accepted_path_kinds,
        );
        append_section(&mut output, "Preconditions", usage.preconditions);
        append_section(&mut output, "Effects", usage.effects);
        append_section(&mut output, "Next action", usage.next_action);
        append_section(&mut output, "Recovery", usage.recovery);
        append_section(&mut output, "Example", usage.example);
        output.push_str("\nBehavior hints\n");
        if let Some(annotations) = &tool.annotations {
            append_hint(&mut output, "read-only", annotations.read_only_hint);
            append_hint(&mut output, "destructive", annotations.destructive_hint);
            append_hint(&mut output, "idempotent", annotations.idempotent_hint);
            append_hint(&mut output, "open-world", annotations.open_world_hint);
        } else {
            output.push_str("- none registered\n");
        }
        output.push_str(
            "\nUse format=json to receive this operation's exact finalized MCP descriptor, \
             including complete input and output schemas.\n",
        );
        output
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ToolUsage {
    accepted_path_kinds: &'static str,
    preconditions: &'static str,
    effects: &'static str,
    next_action: &'static str,
    recovery: &'static str,
    example: &'static str,
}

impl ToolUsage {
    const fn new(
        accepted_path_kinds: &'static str,
        preconditions: &'static str,
        effects: &'static str,
        next_action: &'static str,
        recovery: &'static str,
        example: &'static str,
    ) -> Self {
        Self {
            accepted_path_kinds,
            preconditions,
            effects,
            next_action,
            recovery,
            example,
        }
    }
}

const COORDINATOR_START_USAGE: ToolUsage = ToolUsage::new(
    "Project action path only: Pxx.",
    "Trusted caller metadata resolves the active workspace that owns the existing project; an optional execution_workspace is one canonical active WorkspaceProvenanceKey.",
    "Atomically starts lifecycle and freezes the selected execution workspace ID, incarnation, provenance, and repository identity without loading policy, registering a worktree, or freezing Git basis.",
    "Call coordinator_next from the selected execution repository at the project or smallest intended scope.",
    "Create a missing project with coordinator_create; after stale_workspace re-read workspace state, while a conflicting repeated selection must retain the original binding.",
    r#"{"path":"P01","execution_workspace":"repo-sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const COORDINATOR_NEXT_USAGE: ToolUsage = ToolUsage::new(
    "Any canonical P/I/S/C/T action scope; never a Vxx revision path.",
    "The project is started, planning is accepted, dependencies are accepted, and the caller worktree can own the selected assignment.",
    "Returns the existing checkout or atomically reserves one deterministic eligible action.",
    "Call the prompt operation matching the returned role with the exact returned path.",
    "Read coordinator_status at the same scope, resolve its blocker, and retry; do not reconstruct or force an assignment.",
    r#"{"path":"P01/I01"}"#,
);
const COORDINATOR_PROMPT_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out coordinator P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller metadata resolves one exact current coordinator assignment and its frozen actor, target, incarnation, planning, repository, and Git-worktree authority remains valid.",
    "Returns CoordinatorPromptResult with the byte-stable frozen prompt plus a live creation_context only for checked-out coordinator authoring; target provenance and allocation cursor are refreshed atomically without mutation.",
    "Copy the exact authorization and expected_workspace_cursor when creating a child; otherwise perform only the frozen prompt action.",
    "After a stale cursor, call coordinator_prompt again for byte-stable authorization and the latest target cursor; use coordinator_status or coordinator_next if the assignment is stale.",
    r#"{"path":"P01/I01/S01/C01","format":"json"}"#,
);
const COORDINATOR_CREATE_USAGE: ToolUsage = ToolUsage::new(
    "Omit parent to allocate a project; otherwise supply one existing canonical P/I/S/C parent whose kind infers the only valid child.",
    "Trusted caller metadata resolves one actor repository. Parentless creation forbids authorization; child creation requires the complete frozen CoordinatorCreateReference and exact target allocation cursor.",
    "Consumes CoordinatorCreateRequest and atomically creates one server-owned path, returning the exact five-field CoordinatorCreateResult. No caller supplies a generated path or code.",
    "Start a new project with coordinator_start, or continue authoring the allocated child and refresh stale target cursors through coordinator_prompt.",
    "Exact retries return the original result. Re-read unscoped coordinator_status for project creation or coordinator_prompt for child creation after a retryable stale cursor.",
    r#"{"parent":"P01","title":"Initiative","expected_workspace_cursor":1,"authorization":{"path":"P01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}}"#,
);
const COORDINATOR_REOPEN_USAGE: ToolUsage = ToolUsage::new(
    "One existing canonical project, initiative, sequence, or cycle path; tasks are invalid.",
    "The submitted parent is active and complete, expected_generation matches its reopen status, and the project has no active reauthoring session or checked-out/blocked assignment.",
    "Atomically opens one parent-scoped reauthoring session, pauses the project at reauthoring, and returns the unchanged allocation cursor with the fresh reopen generation.",
    "Call coordinator_next at the reopened parent or project, then coordinator_prompt for the selected author action.",
    "Exact retries return the original result. After stale_generation or a retryable project conflict, re-read scoped coordinator_status before rebuilding the request.",
    r#"{"path":"P01/I01/S01/C01","expected_generation":0,"reason":"Add one follow-up task"}"#,
);
const COORDINATOR_ISSUE_USAGE: ToolUsage = ToolUsage::new(
    "Any existing canonical P/I/S/C/T attachment, including completed or archived entities.",
    "Trusted caller metadata resolves the submitted path to one exact live workspace; the request carries the current issue cursor and, for updates, the exact issue identity and revision.",
    "Creates, edits, comments on, or transitions one immutable-attached issue in a single receipt-backed event/current/history/cursor transaction without changing lifecycle state.",
    "Call issue_read on the exact attachment path with the returned issue_cursor to inspect current content and immutable history.",
    "Exact retries return the original result. A changed stale request returns stale_generation; re-read the issue page and rebuild the request with the current cursor and revision.",
    r#"{"command":{"operation":"create","path":"P01/I01","expected_issue_cursor":0,"title":"Track integration gap","detail":"The adapter contract needs resolution.","priority":"high"}}"#,
);
const COORDINATOR_EDIT_USAGE: ToolUsage = ToolUsage::new(
    "Existing P/I/S/C/T document path.",
    "The caller workspace is registered and expected_generation matches the document or dependency state.",
    "Atomically applies typed document-section and dependency edits only.",
    "Continue authoring or publish the resulting immutable document revision.",
    "Read the current document or status, rebuild the complete atomic batch with the fresh generation, and retry.",
    r#"{"path":"P01/I01","expected_generation":1,"document_operations":[{"operation":"replace","section_id":"018f0000-0000-7000-8000-000000000001","heading":"Objective","body":"Updated objective.","section_kind":"objective"}],"dependency_operations":[]}"#,
);
const COORDINATOR_PUBLISH_USAGE: ToolUsage = ToolUsage::new(
    "Document revision: P/I/S/C/T. Planning snapshot and publication: project Pxx. Snapshot members: immutable P/I/S/C/T/Vxx paths.",
    "The command variant has exact generations or revisions; publication variants own the checked-out authorized-publication action and frozen snapshot.",
    "Publishes an immutable revision or snapshot, or prepares/attests one journaled publication operation.",
    "Submit the owning coordinator action, or continue with the exact preparation values returned for attestation.",
    "Read coordinator_status before retrying; reconcile any recorded publication state with its exact digest and expected HEAD.",
    r#"{"command":{"operation":"document_revision","path":"P01/I01","expected_generation":1}}"#,
);
const COORDINATOR_VERIFY_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out coordinator P/I/S/C/T action path; never a Vxx revision path.",
    "Path, generation, context digest, accepted check policy, frozen planning basis, and caller worktree all match.",
    "Runs selected accepted-tree typed checks and persists a complete required-gate result when one is reached.",
    "Call coordinator_submit only after the required gate and worktree state satisfy the envelope.",
    "Read coordinator_status for persisted gate evidence; correct the work or obtain a fresh assignment before rerunning stale guards.",
    r#"{"path":"P01/I01/S01/C01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const COORDINATOR_SUBMIT_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out P/I/S/C/T assignment path; never a Vxx revision path.",
    "Generation and context match; terminal outcomes have a complete passing required gate where applicable; owned Git scope is stable.",
    "Records one outcome, derives and persists any owned Git span, releases the reservation, and advances only legal lifecycle state.",
    "Read fresh status or call coordinator_next; completed implementation is followed immediately by its task review.",
    "Because submission is stateful, read coordinator_status before any retry and use the current generation only.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","outcome":"completed"}"#,
);
const COORDINATOR_STATUS_USAGE: ToolUsage = ToolUsage::new(
    "Optional P/I/S/C/T action scope; omit path for non-creating caller-workspace discovery.",
    "Trusted caller-workspace metadata is present; a supplied path belongs to that registered workspace.",
    "Returns bounded current lifecycle, scoped parent-reopen, planning, assignment, gate, finding, Git, and recovery state without creating data; unscoped status exposes the live project-creation allocation cursor or null for an unmapped caller.",
    "Choose the next exact coordinator action from the returned state, usually coordinator_next.",
    "Omit path to diagnose registration, or correct the scope and retry; status itself is safe to repeat.",
    r#"{"path":"P01/I01","format":"summary"}"#,
);
const COORDINATOR_GENERATE_USAGE: ToolUsage = ToolUsage::new(
    "Project action path only: Pxx.",
    "The current coordinator generation action owns the caller worktree and an exact accepted planning snapshot.",
    "Preview reports deterministic drift; apply journals and commits the exact generated planning candidate.",
    "Verify and submit the generation action, then proceed to authorized publication.",
    "Read coordinator_status to reconcile an interrupted prepared or committed generation operation before retrying.",
    r#"{"path":"P01","mode":"preview"}"#,
);
const WORKER_PROMPT_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out worker P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata identifies the exact registered worktree for one active worker assignment matching the path.",
    "Returns the immutable worker envelope without persisting identity or state.",
    "Implement only the envelope scope, commit it, then call worker_verify.",
    "Return the prompt failure to the coordinator; never inspect storage, start a server, or choose another assignment.",
    r#"{"path":"P01/I01/S01/C01/T01"}"#,
);
const WORKER_VERIFY_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out worker P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata and the worker assignment, generation, context digest, planning basis, check policy, and Git basis remain exact.",
    "Runs bounded accepted-tree checks and returns evidence without writing coordination state.",
    "Return the evidence and implementation result to the coordinator for submission and immediate review.",
    "Return stale or unavailable verification as a blocker; the coordinator obtains any fresh assignment or plugin action.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const REVIEWER_PROMPT_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out reviewer P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata identifies the exact registered worktree for one active reviewer assignment matching the path.",
    "Returns the immutable review envelope with bounded direct or recursive Git evidence and no state mutation.",
    "Review only the frozen scope, then call reviewer_verify and return its contract.",
    "Return the prompt failure to the coordinator; never inspect storage, start a server, or infer another scope.",
    r#"{"path":"P01/I01/S01/C01/T01"}"#,
);
const REVIEWER_VERIFY_USAGE: ToolUsage = ToolUsage::new(
    "Exact checked-out reviewer P/I/S/C/T action path; never a Vxx revision path.",
    "Trusted caller-workspace metadata and the reviewer assignment, generation, context digest, planning basis, check policy, and Git basis remain exact.",
    "Runs bounded accepted-tree checks and returns evidence without persisting reviewer identity, evidence, or state.",
    "Return one frozen-contract verdict to the coordinator for submission.",
    "Return stale or unavailable verification as a blocker; the coordinator obtains any fresh assignment or plugin action.",
    r#"{"path":"P01/I01/S01/C01/T01","generation":1,"context_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}"#,
);
const DOCUMENT_READ_USAGE: ToolUsage = ToolUsage::new(
    "Draft document P/I/S/C/T path or immutable P/I/S/C/T/Vxx revision path.",
    "The caller repository resolves to the owning registered workspace and the document or revision exists.",
    "Returns one bounded document page; summary is default and JSON is the complete typed page.",
    "Use the stable section identities for the current authoring or review decision.",
    "Correct the path or page bounds and retry; use document_search when the section location is unknown.",
    r#"{"path":"P01/I01"}"#,
);
const DOCUMENT_SEARCH_USAGE: ToolUsage = ToolUsage::new(
    "Canonical P/I/S/C/T search scope.",
    "The caller repository resolves to the owning registered workspace and the scope exists.",
    "Searches bounded headings and bodies, optionally including immutable revisions.",
    "Call document_read on the exact returned document or revision path.",
    "Narrow the scope, query, result limit, or excerpt bound and retry.",
    r#"{"path":"P01","query":"dependency"}"#,
);
const ISSUE_READ_USAGE: ToolUsage = ToolUsage::new(
    "Any existing canonical P/I/S/C/T scope; detail requires the issue's exact immutable attachment path.",
    "Trusted caller metadata resolves the path to one exact live workspace. Limit is 1 through 128; every item or history continuation includes the pinned issue_cursor returned by its first page.",
    "Reads a bounded canonical issue list or exact issue detail/history page without mutation; summary is default and format json returns only the complete structured result.",
    "Use returned issue IDs and exact paths for detail reads, or continue with next_issue_id/next_history_revision and the same issue_cursor.",
    "Restart from a first page after stale_generation. Correct invalid filters, attachment paths, limits, or continuations before retrying.",
    r#"{"path":"P01/I01","query":{"kind":"list","include_descendants":true,"states":["open","blocked"],"priorities":null,"after":null,"limit":128,"issue_cursor":null},"format":"json"}"#,
);
const GIT_EVIDENCE_USAGE: ToolUsage = ToolUsage::new(
    "Canonical P/I/S/C/T evidence scope.",
    "The caller repository resolves to the owning registered workspace and the scope belongs to one registered project.",
    "Returns bounded current direct and recursive commit sets with their repository bases and producer spans.",
    "Use direct evidence for exact-task review and recursive evidence for aggregate review.",
    "Narrow the scope when a bounded-evidence limit is reached; correct workspace or path mismatches before retrying.",
    r#"{"path":"P01/I01/S01/C01"}"#,
);
const COMMIT_VALIDATE_USAGE: ToolUsage = ToolUsage::new(
    "No hierarchy path.",
    "A complete proposed commit message is available; no workspace, Git, or Turso context is required.",
    "Validates the message statelessly against the Surgeist commit convention.",
    "Create the commit only after a valid result, then validate the committed readback.",
    "Correct the reported stable violations and retry with the complete message.",
    r#"{"message":"fix(coordination): correct lifecycle"}"#,
);
const DASHBOARD_OPEN_USAGE: ToolUsage = ToolUsage::new(
    "Optional P/I/S/C/T focus; required when the caller workspace has multiple projects.",
    "Trusted caller-workspace metadata is present and any supplied focus is registered and unambiguous.",
    "Returns the canonical loopback dashboard URL and widget result without changing coordination state.",
    "Open the returned URL through the host-provided link capability.",
    "Supply an exact focus for ambiguity; report plugin startup or registration failure instead of starting a development server.",
    r#"{"path":"P01"}"#,
);
const TOOL_HELP_USAGE: ToolUsage = ToolUsage::new(
    "No hierarchy path; tool is one exact registered MCP operation name.",
    "The operation is present in the finalized router; no workspace metadata or Turso state is required.",
    "Returns this compact usage contract or, with format json, the exact tools/list descriptor.",
    "Call the described operation with parameters that satisfy its path and precondition contract.",
    "Use tools/list to obtain the exact registered name, then retry; never inspect source or storage for the contract.",
    r#"{"tool":"coordinator_next"}"#,
);
const ADMIN_CORRECT_USAGE: ToolUsage = ToolUsage::new(
    "Exact affected P/I/S/C/T action path; never a Vxx revision path.",
    "The coordinator has explicit recovery authority and supplies the exact current generation, context where required, and reason.",
    "Applies only the selected modeled return, reopen, finding-resolution, or reservation-release transition.",
    "Read coordinator_status, then resume with coordinator_next at the smallest affected scope.",
    "Read fresh status and retry only with current guards; never edit Turso or invent an unmodeled transition.",
    r#"{"correction":{"operation":"release_reservation","path":"P01/I01/S01/C01/T01","generation":1,"reason":"agent exited"}}"#,
);
const ADMIN_IMPORT_USAGE: ToolUsage = ToolUsage::new(
    "project_folder is one normalized repository-relative plans/Pxx-* folder; expected_workspace_cursor is the exact current allocation cursor or bootstrap zero.",
    "The caller workspace is trusted and the complete strict manifest-v2 packet, including sorted retired allocation evidence, is valid and internally consistent.",
    "Validates read-only first, then imports workspace bootstrap when needed, full hierarchy/history, V01 revisions, candidate snapshot, and repository binding in one atomic transaction.",
    "Call coordinator_start or coordinator_status for the imported project.",
    "Exact retries are idempotent and return the original result; correct invalid packets or re-read status after a stale cursor. Any failed import writes nothing.",
    r#"{"project_folder":"plans/P01-example","expected_workspace_cursor":0}"#,
);
const ADMIN_PURGE_USAGE: ToolUsage = ToolUsage::new(
    "Project action path only: Pxx.",
    "The user explicitly authorized the exact workspace purge; execution includes the current preview confirmation.",
    "Without confirmation returns a bound preview; with the exact confirmation hard-deletes that whole workspace.",
    "Read non-creating coordinator_status without a path to confirm absence.",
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
            Self::CoordinatorIssue => &COORDINATOR_ISSUE_USAGE,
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
            Self::IssueRead => &ISSUE_READ_USAGE,
            Self::GitEvidence => &GIT_EVIDENCE_USAGE,
            Self::CommitValidate => &COMMIT_VALIDATE_USAGE,
            Self::DashboardOpen => &DASHBOARD_OPEN_USAGE,
            Self::ToolHelp => &TOOL_HELP_USAGE,
            Self::AdminCorrect => &ADMIN_CORRECT_USAGE,
            Self::AdminImport => &ADMIN_IMPORT_USAGE,
            Self::AdminPurge => &ADMIN_PURGE_USAGE,
        }
    }
}

fn append_section(output: &mut String, heading: &str, body: &str) {
    use std::fmt::Write as _;

    let _ = writeln!(output, "\n{heading}\n{body}");
}

fn append_hint(output: &mut String, name: &str, value: Option<bool>) {
    use std::fmt::Write as _;

    let value = value.map_or("unspecified", |value| if value { "yes" } else { "no" });
    let _ = writeln!(output, "- {name}: {value}");
}

fn render_object_fields(schema: &JsonValue, depth: usize, output: &mut String) {
    use std::fmt::Write as _;

    let Some(object) = schema.as_object() else {
        let _ = writeln!(output, "{}- {}", indentation(depth), schema_label(schema));
        return;
    };
    let required = object
        .get("required")
        .and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
        .filter_map(JsonValue::as_str)
        .collect::<BTreeSet<_>>();
    let Some(properties) = object.get("properties").and_then(JsonValue::as_object) else {
        let _ = writeln!(output, "{}- {}", indentation(depth), schema_label(schema));
        return;
    };
    if properties.is_empty() {
        let _ = writeln!(output, "{}- no parameters", indentation(depth));
        return;
    }
    for (name, property) in properties {
        let necessity = if required.contains(name.as_str()) {
            "required"
        } else {
            "optional"
        };
        let description = property
            .get("description")
            .and_then(JsonValue::as_str)
            .map_or(String::new(), |value| format!(" - {value}"));
        let _ = writeln!(
            output,
            "{}- {name}: {} ({necessity}){description}",
            indentation(depth),
            schema_label(property)
        );
        render_nested_schema(property, depth + 1, output);
    }
}

fn render_nested_schema(schema: &JsonValue, depth: usize, output: &mut String) {
    use std::fmt::Write as _;

    if let Some(variants) = schema.get("oneOf").and_then(JsonValue::as_array) {
        for variant in variants {
            let _ = writeln!(output, "{}- {}", indentation(depth), variant_label(variant));
            render_object_fields(variant, depth + 1, output);
        }
        return;
    }
    if schema.get("type").and_then(JsonValue::as_str) == Some("object") {
        render_object_fields(schema, depth, output);
        return;
    }
    if let Some(items) = schema.get("items")
        && (items.get("properties").is_some() || items.get("oneOf").is_some())
    {
        render_nested_schema(items, depth, output);
    }
}

fn variant_label(schema: &JsonValue) -> String {
    for discriminator in ["operation", "target"] {
        if let Some(value) = schema
            .get("properties")
            .and_then(|properties| properties.get(discriminator))
            .and_then(|property| property.get("const"))
        {
            return json_scalar(value);
        }
    }
    schema
        .get("title")
        .and_then(JsonValue::as_str)
        .unwrap_or("variant")
        .to_owned()
}

fn schema_label(schema: &JsonValue) -> String {
    if let Some(value) = schema.get("const") {
        return format!("={}", json_scalar(value));
    }
    if let Some(values) = schema.get("enum").and_then(JsonValue::as_array) {
        return values
            .iter()
            .map(json_scalar)
            .collect::<Vec<_>>()
            .join(" | ");
    }
    if schema.get("oneOf").is_some() {
        return "one of".into();
    }
    if let Some(types) = schema.get("type").and_then(JsonValue::as_array) {
        return types
            .iter()
            .map(json_scalar)
            .collect::<Vec<_>>()
            .join(" | ");
    }
    schema
        .get("type")
        .and_then(JsonValue::as_str)
        .unwrap_or("value")
        .to_owned()
}

fn json_scalar(value: &JsonValue) -> String {
    match value {
        JsonValue::String(value) => value.clone(),
        other => other.to_string(),
    }
}

fn indentation(depth: usize) -> String {
    "  ".repeat(depth)
}

#[cfg(test)]
mod tests {
    use super::{ToolName, ToolNameParseError};
    use std::str::FromStr as _;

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
}
