use std::collections::BTreeSet;

use serde::Deserialize;

use super::scenario_model::{Coverage, TransitionEdge};

const REGISTRY_JSON: &str = include_str!("catalog/coverage-registry.json");

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CoverageKey {
    Tool(ToolId),
    Resource(Token),
    RequestVariant {
        tool: ToolId,
        variant: Token,
    },
    LifecycleStage(Token),
    AssignmentState(Token),
    SubmissionOutcome(Token),
    PathKind(Token),
    ErrorCode(Token),
    Invariant(Token),
    Transition {
        edge: TransitionEdgeKey,
        from: Token,
        to: Token,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ToolId {
    AdminCorrect,
    AdminImport,
    AdminPurge,
    CommitValidate,
    CoordinatorCreate,
    CoordinatorEdit,
    CoordinatorGenerate,
    CoordinatorNext,
    CoordinatorPrompt,
    CoordinatorPublish,
    CoordinatorStart,
    CoordinatorStatus,
    CoordinatorSubmit,
    CoordinatorVerify,
    DashboardOpen,
    DocumentRead,
    DocumentSearch,
    GitEvidence,
    ReviewerPrompt,
    ReviewerVerify,
    ToolHelp,
    WorkerPrompt,
    WorkerVerify,
}

impl ToolId {
    pub(crate) const ALL: [Self; 23] = [
        Self::AdminCorrect,
        Self::AdminImport,
        Self::AdminPurge,
        Self::CommitValidate,
        Self::CoordinatorCreate,
        Self::CoordinatorEdit,
        Self::CoordinatorGenerate,
        Self::CoordinatorNext,
        Self::CoordinatorPrompt,
        Self::CoordinatorPublish,
        Self::CoordinatorStart,
        Self::CoordinatorStatus,
        Self::CoordinatorSubmit,
        Self::CoordinatorVerify,
        Self::DashboardOpen,
        Self::DocumentRead,
        Self::DocumentSearch,
        Self::GitEvidence,
        Self::ReviewerPrompt,
        Self::ReviewerVerify,
        Self::ToolHelp,
        Self::WorkerPrompt,
        Self::WorkerVerify,
    ];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::AdminCorrect => "admin_correct",
            Self::AdminImport => "admin_import",
            Self::AdminPurge => "admin_purge",
            Self::CommitValidate => "commit_validate",
            Self::CoordinatorCreate => "coordinator_create",
            Self::CoordinatorEdit => "coordinator_edit",
            Self::CoordinatorGenerate => "coordinator_generate",
            Self::CoordinatorNext => "coordinator_next",
            Self::CoordinatorPrompt => "coordinator_prompt",
            Self::CoordinatorPublish => "coordinator_publish",
            Self::CoordinatorStart => "coordinator_start",
            Self::CoordinatorStatus => "coordinator_status",
            Self::CoordinatorSubmit => "coordinator_submit",
            Self::CoordinatorVerify => "coordinator_verify",
            Self::DashboardOpen => "dashboard_open",
            Self::DocumentRead => "document_read",
            Self::DocumentSearch => "document_search",
            Self::GitEvidence => "git_evidence",
            Self::ReviewerPrompt => "reviewer_prompt",
            Self::ReviewerVerify => "reviewer_verify",
            Self::ToolHelp => "tool_help",
            Self::WorkerPrompt => "worker_prompt",
            Self::WorkerVerify => "worker_verify",
        }
    }

    pub(crate) const fn is_read_only(self) -> bool {
        matches!(
            self,
            Self::CommitValidate
                | Self::CoordinatorPrompt
                | Self::CoordinatorStatus
                | Self::DashboardOpen
                | Self::DocumentRead
                | Self::DocumentSearch
                | Self::GitEvidence
                | Self::ReviewerPrompt
                | Self::ReviewerVerify
                | Self::ToolHelp
                | Self::WorkerPrompt
                | Self::WorkerVerify
        )
    }

    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|tool| tool.as_str() == value)
            .ok_or_else(|| format!("unknown tool {value:?}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Token(String);

impl Token {
    pub(crate) fn parse(kind: &str, value: &str) -> Result<Self, String> {
        let valid = !value.is_empty()
            && value.len() <= 192
            && value.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'-' | b'_' | b':' | b'/' | b'.')
            });
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(format!("invalid {kind} coverage token {value:?}"))
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TransitionEdgeKey {
    Positive,
    Negative,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CoverageRegistryDocument {
    schema: u64,
    keys: Vec<String>,
}

impl CoverageKey {
    pub(crate) fn from_scenario(value: &Coverage) -> Result<Self, String> {
        match value {
            Coverage::Tool { tool } => Ok(Self::Tool(ToolId::parse(tool)?)),
            Coverage::Resource { uri } => Ok(Self::Resource(Token::parse("resource", uri)?)),
            Coverage::RequestVariant { tool, variant } => Ok(Self::RequestVariant {
                tool: ToolId::parse(tool)?,
                variant: Token::parse("request variant", variant)?,
            }),
            Coverage::LifecycleStage { stage } => Ok(Self::LifecycleStage(Token::parse(
                "lifecycle stage",
                stage,
            )?)),
            Coverage::AssignmentState { state } => Ok(Self::AssignmentState(Token::parse(
                "assignment state",
                state,
            )?)),
            Coverage::SubmissionOutcome { outcome } => Ok(Self::SubmissionOutcome(Token::parse(
                "submission outcome",
                outcome,
            )?)),
            Coverage::PathKind { path_kind } => {
                Ok(Self::PathKind(Token::parse("path kind", path_kind)?))
            }
            Coverage::ErrorCode { code } => Ok(Self::ErrorCode(Token::parse("error code", code)?)),
            Coverage::Invariant { id } => Ok(Self::Invariant(Token::parse("invariant", id)?)),
            Coverage::Transition { edge, from, to } => Ok(Self::Transition {
                edge: match edge {
                    TransitionEdge::Positive => TransitionEdgeKey::Positive,
                    TransitionEdge::Negative => TransitionEdgeKey::Negative,
                },
                from: Token::parse("transition source", from)?,
                to: Token::parse("transition target", to)?,
            }),
        }
    }

    fn parse_canonical(value: &str) -> Result<Self, String> {
        let (kind, rest) = value
            .split_once(':')
            .ok_or_else(|| format!("coverage registry key lacks a kind: {value:?}"))?;
        match kind {
            "tool" => Ok(Self::Tool(ToolId::parse(rest)?)),
            "resource" => Ok(Self::Resource(Token::parse("resource", rest)?)),
            "request" => {
                let (tool, variant) = rest
                    .split_once(':')
                    .ok_or_else(|| format!("request key lacks a variant: {value:?}"))?;
                Ok(Self::RequestVariant {
                    tool: ToolId::parse(tool)?,
                    variant: Token::parse("request variant", variant)?,
                })
            }
            "lifecycle" => Ok(Self::LifecycleStage(Token::parse("lifecycle stage", rest)?)),
            "assignment" => Ok(Self::AssignmentState(Token::parse(
                "assignment state",
                rest,
            )?)),
            "submission" => Ok(Self::SubmissionOutcome(Token::parse(
                "submission outcome",
                rest,
            )?)),
            "path" => Ok(Self::PathKind(Token::parse("path kind", rest)?)),
            "error" => Ok(Self::ErrorCode(Token::parse("error code", rest)?)),
            "invariant" => Ok(Self::Invariant(Token::parse("invariant", rest)?)),
            "transition" => {
                let mut parts = rest.splitn(3, ':');
                let edge = match parts.next() {
                    Some("positive") => TransitionEdgeKey::Positive,
                    Some("negative") => TransitionEdgeKey::Negative,
                    _ => return Err(format!("unknown transition edge in {value:?}")),
                };
                let from = parts
                    .next()
                    .ok_or_else(|| format!("transition key lacks source: {value:?}"))?;
                let to = parts
                    .next()
                    .ok_or_else(|| format!("transition key lacks target: {value:?}"))?;
                Ok(Self::Transition {
                    edge,
                    from: Token::parse("transition source", from)?,
                    to: Token::parse("transition target", to)?,
                })
            }
            _ => Err(format!("unknown coverage registry kind {kind:?}")),
        }
    }

    pub(crate) fn canonical(&self) -> String {
        match self {
            Self::Tool(tool) => format!("tool:{}", tool.as_str()),
            Self::Resource(uri) => format!("resource:{}", uri.as_str()),
            Self::RequestVariant { tool, variant } => {
                format!("request:{}:{}", tool.as_str(), variant.as_str())
            }
            Self::LifecycleStage(stage) => format!("lifecycle:{}", stage.as_str()),
            Self::AssignmentState(state) => format!("assignment:{}", state.as_str()),
            Self::SubmissionOutcome(outcome) => format!("submission:{}", outcome.as_str()),
            Self::PathKind(path) => format!("path:{}", path.as_str()),
            Self::ErrorCode(code) => format!("error:{}", code.as_str()),
            Self::Invariant(id) => format!("invariant:{}", id.as_str()),
            Self::Transition { edge, from, to } => format!(
                "transition:{}:{}:{}",
                match edge {
                    TransitionEdgeKey::Positive => "positive",
                    TransitionEdgeKey::Negative => "negative",
                },
                from.as_str(),
                to.as_str()
            ),
        }
    }
}

pub(crate) fn registry() -> Result<BTreeSet<CoverageKey>, String> {
    let document: CoverageRegistryDocument = serde_json::from_str(REGISTRY_JSON)
        .map_err(|error| format!("coverage registry JSON is invalid: {error}"))?;
    if document.schema != 1 {
        return Err(format!(
            "coverage registry schema must equal 1, observed {}",
            document.schema
        ));
    }
    let mut parsed = BTreeSet::new();
    let mut previous: Option<String> = None;
    for raw in document.keys {
        if previous
            .as_deref()
            .is_some_and(|value| value >= raw.as_str())
        {
            return Err(format!(
                "coverage registry keys are not strictly sorted: previous={previous:?} current={raw:?}"
            ));
        }
        let key = CoverageKey::parse_canonical(&raw)?;
        if !parsed.insert(key) {
            return Err(format!("coverage registry contains duplicate key {raw:?}"));
        }
        previous = Some(raw);
    }
    Ok(parsed)
}

pub(crate) fn validate_scenario_key(value: &Coverage) -> Result<String, String> {
    let key = CoverageKey::from_scenario(value)?;
    let canonical = key.canonical();
    if registry()?.contains(&key) {
        Ok(canonical)
    } else {
        Err(format!("unknown coverage key {canonical:?}"))
    }
}

pub(crate) const STABLE_ERROR_CODES: [&str; 13] = [
    "authorization_denied",
    "backend_error",
    "code_exhausted",
    "coordination_rejected",
    "corrupt_ledger",
    "cursor_exhausted",
    "invalid_input",
    "protocol_error",
    "stale_generation",
    "stale_workspace",
    "workspace_ambiguous",
    "workspace_unavailable",
    "workspace_untrusted",
];

pub(crate) const CRITICAL_INVARIANTS: [&str; 10] = [
    "bidirectional-catalog-linkage",
    "closed-inlined-schemas",
    "deterministic-coverage-reports",
    "exact-public-inventory",
    "help-descriptor-parity",
    "preflight-before-process",
    "public-annotation-contract",
    "public-format-parity",
    "resource-discovery-read-rejection",
    "stable-catalog-order",
];

pub(crate) const CRITICAL_EDGES: [(&str, &str, &str); 2] = [
    ("negative", "public_operation", "rejection"),
    ("positive", "public_operation", "success"),
];
