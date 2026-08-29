use std::borrow::Cow;

use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{domain::WorkspaceProvenanceKey, path::EntityKind, workflow::LifecycleStage};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DashboardInfo {
    pub dashboard_url: String,
    pub binding: String,
    pub local_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenDashboardRequest {
    /// Optional canonical project or descendant P/I/S/C/T focus.
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorStartRequest {
    /// Canonical project path, for example `P01`.
    pub path: String,
    /// Optional active repository provenance selected by the owning workspace.
    pub execution_workspace: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptRequest {
    /// Canonical P/I/S/C/T assignment path. Never append a Vxx document revision.
    pub path: String,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
    pub context_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoordinatorPromptRequest {
    /// Read one frozen checked-out coordinator assignment prompt.
    Assignment {
        path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        generation: u64,
        context_digest: String,
    },
    /// Atomically open or resume the one current project planning session.
    Planning { path: String },
}

#[derive(JsonSchema)]
#[schemars(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
#[expect(
    dead_code,
    reason = "private mirror exists only to produce a root object JSON schema"
)]
enum CoordinatorPromptRequestSchema {
    Assignment {
        path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        generation: u64,
        context_digest: String,
    },
    Planning {
        path: String,
    },
}

impl JsonSchema for CoordinatorPromptRequest {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("CoordinatorPromptRequest")
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let mut schema = CoordinatorPromptRequestSchema::json_schema(generator);
        schema
            .as_object_mut()
            .expect("derived prompt union schema is an object")
            .insert(
                "type".to_owned(),
                serde_json::Value::String("object".to_owned()),
            );
        schema
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreateReference {
    pub session_id: String,
    pub project_path: String,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
    pub context_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreateRequest {
    /// Omit only to allocate a project in the caller workspace.
    pub parent: Option<String>,
    /// Normalized nonempty title for the allocated entity.
    pub title: String,
    /// Exact current target-workspace allocation cursor.
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_workspace_cursor: u64,
    /// Exact frozen coordinator reference; required for children and forbidden for projects.
    pub authorization: Option<CoordinatorCreateReference>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CoordinatorCreateKind {
    Project,
    Initiative,
    Sequence,
    Cycle,
    Task,
}

impl CoordinatorCreateKind {
    pub(super) const fn from_entity_kind(kind: EntityKind) -> Self {
        match kind {
            EntityKind::Project => Self::Project,
            EntityKind::Initiative => Self::Initiative,
            EntityKind::Sequence => Self::Sequence,
            EntityKind::Cycle => Self::Cycle,
            EntityKind::Task => Self::Task,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreateResult {
    pub kind: CoordinatorCreateKind,
    pub path: String,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    pub actor_workspace: WorkspaceProvenanceKey,
    pub target_workspace: WorkspaceProvenanceKey,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IssuePriorityInput {
    Low,
    Normal,
    High,
    Critical,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IssueStateInput {
    Open,
    InProgress,
    Blocked,
    Resolved,
    Closed,
}

/// Final P09 issue wire contracts.
pub mod issue_contract {
    use std::collections::BTreeMap;

    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    use super::{
        IssuePriorityInput, IssueStateInput, deserialize_issue_limit, deserialize_public_cursor,
        deserialize_public_positive,
    };

    const UUID_V7_PATTERN: &str =
        r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$";

    fn deserialize_present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
    where
        D: serde::Deserializer<'de>,
        T: Deserialize<'de>,
    {
        T::deserialize(deserializer).map(Some)
    }

    fn deserialize_present_cursor<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserialize_public_cursor(deserializer).map(Some)
    }

    fn deserialize_present_positive<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserialize_public_positive(deserializer).map(Some)
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
    #[serde(transparent)]
    pub struct IssueLabelInput(
        #[schemars(regex(pattern = r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$"))] pub(crate) String,
    );

    impl IssueLabelInput {
        pub fn parse(value: impl Into<String>) -> Result<Self, &'static str> {
            let value = value.into();
            if label_grammar(&value, false) {
                Ok(Self(value))
            } else {
                Err("issue label must match [A-Za-z0-9][A-Za-z0-9._-]* and fit 64 bytes")
            }
        }

        pub fn as_str(&self) -> &str {
            &self.0
        }
    }

    impl<'de> Deserialize<'de> for IssueLabelInput {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            Self::parse(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
    #[serde(transparent)]
    pub struct IssueLabelView(
        #[schemars(regex(pattern = r"^[a-z0-9][a-z0-9._-]{0,63}$"))] pub(crate) String,
    );

    impl IssueLabelView {
        pub fn as_str(&self) -> &str {
            &self.0
        }
    }

    impl<'de> Deserialize<'de> for IssueLabelView {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            let value = String::deserialize(deserializer)?;
            if label_grammar(&value, true) {
                Ok(Self(value))
            } else {
                Err(serde::de::Error::custom(
                    "normalized issue label must match [a-z0-9][a-z0-9._-]* and fit 64 bytes",
                ))
            }
        }
    }

    fn label_grammar(value: &str, lowercase_only: bool) -> bool {
        let mut bytes = value.bytes();
        let valid_letter =
            |byte: u8| byte.is_ascii_lowercase() || (!lowercase_only && byte.is_ascii_uppercase());
        bytes
            .next()
            .is_some_and(|byte| valid_letter(byte) || byte.is_ascii_digit())
            && value.len() <= 64
            && bytes.all(|byte| {
                valid_letter(byte) || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
            })
    }

    #[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueCreateRequest {
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub expected_issue_cursor: u64,
        #[schemars(length(min = 1, max = 512))]
        pub rows: Vec<IssueCreateRowInput>,
    }

    #[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueCreateRowInput {
        pub path: String,
        #[schemars(length(min = 1, max = 512))]
        pub title: String,
        #[schemars(length(min = 1, max = 16_384))]
        pub body: String,
        pub priority: IssuePriorityInput,
        #[schemars(length(max = 16))]
        pub labels: Vec<IssueLabelInput>,
        pub attributes: BTreeMap<String, Value>,
        #[schemars(length(max = 32))]
        pub references: Vec<IssueReferenceInput>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
    #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
    pub enum IssueReferenceInput {
        File {
            path: String,
            #[serde(
                default,
                deserialize_with = "deserialize_present_positive",
                skip_serializing_if = "Option::is_none"
            )]
            #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
            line_start: Option<u64>,
            #[serde(
                default,
                deserialize_with = "deserialize_present_positive",
                skip_serializing_if = "Option::is_none"
            )]
            #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
            line_end: Option<u64>,
        },
        Commit {
            #[schemars(regex(pattern = r"^(?:[0-9a-f]{40}|[0-9a-f]{64})$"))]
            object_id: String,
        },
        Issue {
            #[schemars(regex(pattern = UUID_V7_PATTERN))]
            issue_id: String,
        },
        Hierarchy {
            #[schemars(regex(
                pattern = r"^P(?:0[1-9]|[1-9][0-9]*)(?:/I(?:0[1-9]|[1-9][0-9]*)(?:/S(?:0[1-9]|[1-9][0-9]*)(?:/C(?:0[1-9]|[1-9][0-9]*)(?:/T(?:0[1-9]|[1-9][0-9]*))?)?)?)?$"
            ))]
            path: String,
        },
        Url {
            #[schemars(length(min = 9, max = 2_048))]
            #[schemars(regex(pattern = r"^https://\S+$"))]
            value: String,
        },
    }

    #[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueUpdateRequest {
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub expected_issue_cursor: u64,
        #[schemars(length(min = 1, max = 128))]
        pub rows: Vec<IssueUpdateRowInput>,
    }

    #[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueUpdateRowInput {
        #[schemars(regex(pattern = UUID_V7_PATTERN))]
        pub issue_id: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub expected_revision: u64,
        #[schemars(length(min = 1, max = 16))]
        pub actions: Vec<IssueUpdateActionInput>,
    }

    #[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
    #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
    pub enum IssueUpdateActionInput {
        Edit {
            #[serde(default, deserialize_with = "deserialize_present")]
            #[schemars(length(min = 1, max = 512))]
            title: Option<String>,
            #[serde(default, deserialize_with = "deserialize_present")]
            #[schemars(length(min = 1, max = 16_384))]
            body: Option<String>,
            #[serde(default, deserialize_with = "deserialize_present")]
            priority: Option<IssuePriorityInput>,
            #[serde(default, deserialize_with = "deserialize_present")]
            #[schemars(length(max = 16))]
            labels: Option<Vec<IssueLabelInput>>,
            #[serde(default, deserialize_with = "deserialize_present")]
            attributes: Option<BTreeMap<String, Value>>,
            #[serde(default, deserialize_with = "deserialize_present")]
            #[schemars(length(max = 32))]
            references: Option<Vec<IssueReferenceInput>>,
        },
        Comment {
            #[schemars(length(min = 1, max = 16_384))]
            body: String,
        },
        Transition {
            state: IssueStateInput,
            #[schemars(length(min = 1, max = 2_048))]
            reason: String,
        },
    }

    #[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueSearchRequest {
        pub scope: String,
        pub include_descendants: bool,
        #[serde(default, deserialize_with = "deserialize_present")]
        #[schemars(length(min = 1, max = 2_048))]
        pub query: Option<String>,
        #[serde(default, deserialize_with = "deserialize_present")]
        #[schemars(length(min = 1, max = 5))]
        pub states: Option<Vec<IssueStateInput>>,
        #[serde(default, deserialize_with = "deserialize_present")]
        #[schemars(length(min = 1, max = 4))]
        pub priorities: Option<Vec<IssuePriorityInput>>,
        #[serde(default, deserialize_with = "deserialize_present")]
        #[schemars(length(min = 1, max = 16))]
        pub labels_all: Option<Vec<IssueLabelInput>>,
        #[serde(default, deserialize_with = "deserialize_present")]
        #[schemars(length(min = 1, max = 16))]
        pub labels_any: Option<Vec<IssueLabelInput>>,
        #[serde(default, deserialize_with = "deserialize_present")]
        #[schemars(length(min = 1, max = 32))]
        pub attributes: Option<Vec<IssueAttributePredicateInput>>,
        pub sort: IssueSearchSortInput,
        #[serde(deserialize_with = "deserialize_issue_limit")]
        #[schemars(range(min = 1, max = 128))]
        pub limit: u16,
        #[serde(default, deserialize_with = "deserialize_present_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub issue_cursor: Option<u64>,
        #[serde(default, deserialize_with = "deserialize_present")]
        #[schemars(length(min = 1, max = 2_048))]
        pub after: Option<String>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum IssueSearchSortInput {
        Relevance,
        UpdatedDesc,
        CreatedAsc,
        PriorityDesc,
    }

    #[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
    #[serde(tag = "operator", rename_all = "snake_case", deny_unknown_fields)]
    pub enum IssueAttributePredicateInput {
        Equals {
            #[schemars(length(min = 1, max = 128))]
            key: String,
            value: IssueAttributeScalarInput,
        },
        ContainsAny {
            #[schemars(length(min = 1, max = 128))]
            key: String,
            #[schemars(length(min = 1, max = 128))]
            values: Vec<IssueAttributeScalarInput>,
        },
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(untagged)]
    pub enum IssueAttributeScalarInput {
        Null(()),
        Boolean(bool),
        Number(serde_json::Number),
        String(String),
    }

    impl From<IssueAttributeScalarInput> for Value {
        fn from(value: IssueAttributeScalarInput) -> Self {
            match value {
                IssueAttributeScalarInput::Null(()) => Self::Null,
                IssueAttributeScalarInput::Boolean(value) => Self::Bool(value),
                IssueAttributeScalarInput::Number(value) => Self::Number(value),
                IssueAttributeScalarInput::String(value) => Self::String(value),
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueReadRequest {
        #[schemars(regex(pattern = UUID_V7_PATTERN))]
        pub issue_id: String,
        #[serde(default, deserialize_with = "deserialize_present_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub activity_after: Option<u64>,
        #[serde(deserialize_with = "deserialize_issue_limit")]
        #[schemars(range(min = 1, max = 128))]
        pub limit: u16,
        #[serde(default, deserialize_with = "deserialize_present_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub issue_cursor: Option<u64>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum IssueCreateOperationInput {
        Created,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum IssueUpdateOperationInput {
        Updated,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueMutationItemView {
        #[schemars(length(min = 1, max = 512))]
        pub title: String,
        #[schemars(length(max = 512))]
        pub excerpt: String,
        pub state: IssueStateInput,
        pub priority: IssuePriorityInput,
        #[schemars(length(max = 16))]
        pub labels: Vec<IssueLabelView>,
        pub path: String,
        #[schemars(regex(pattern = UUID_V7_PATTERN))]
        pub issue_id: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub revision: u64,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub comment_count: u64,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub expected_revision: u64,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueCreateItemView {
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 511))]
        pub input_index: u64,
        #[serde(flatten)]
        pub summary: IssueMutationItemView,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueCreateResult {
        pub operation: IssueCreateOperationInput,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub issue_cursor: u64,
        #[schemars(length(min = 1, max = 512))]
        pub items: Vec<IssueCreateItemView>,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueUpdateResult {
        pub operation: IssueUpdateOperationInput,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub issue_cursor: u64,
        #[schemars(length(min = 1, max = 128))]
        pub items: Vec<IssueMutationItemView>,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueView {
        #[schemars(regex(pattern = UUID_V7_PATTERN))]
        pub issue_id: String,
        pub path: String,
        #[schemars(length(min = 1, max = 512))]
        pub title: String,
        #[schemars(length(min = 1, max = 16_384))]
        pub body: String,
        pub priority: IssuePriorityInput,
        pub state: IssueStateInput,
        #[schemars(length(max = 16))]
        pub labels: Vec<IssueLabelView>,
        pub attributes: BTreeMap<String, Value>,
        #[schemars(length(max = 32))]
        pub references: Vec<IssueReferenceInput>,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub revision: u64,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub comment_count: u64,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueMutationGuardView {
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub expected_issue_cursor: u64,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub expected_revision: u64,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
    pub enum IssueActivityEventView {
        Created {
            #[schemars(length(min = 1, max = 512))]
            title: String,
            #[schemars(length(min = 1, max = 16_384))]
            body: String,
            priority: IssuePriorityInput,
            #[schemars(length(max = 16))]
            labels: Vec<IssueLabelView>,
            attributes: BTreeMap<String, Value>,
            #[schemars(length(max = 32))]
            references: Vec<IssueReferenceInput>,
        },
        Edited {
            #[schemars(length(min = 1, max = 512))]
            title: Option<String>,
            #[schemars(length(min = 1, max = 16_384))]
            body: Option<String>,
            priority: Option<IssuePriorityInput>,
            #[schemars(length(max = 16))]
            labels: Option<Vec<IssueLabelView>>,
            attributes: Option<BTreeMap<String, Value>>,
            #[schemars(length(max = 32))]
            references: Option<Vec<IssueReferenceInput>>,
        },
        Commented {
            #[schemars(length(min = 1, max = 16_384))]
            body: String,
        },
        Transitioned {
            from: IssueStateInput,
            to: IssueStateInput,
            #[schemars(length(min = 1, max = 2_048))]
            reason: String,
        },
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueActivityView {
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub revision: u64,
        pub event: IssueActivityEventView,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueReadNextView {
        #[schemars(regex(pattern = UUID_V7_PATTERN))]
        pub issue_id: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub activity_after: u64,
        #[serde(deserialize_with = "deserialize_issue_limit")]
        #[schemars(range(min = 1, max = 128))]
        pub limit: u16,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub issue_cursor: u64,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueReadResult {
        pub issue: IssueView,
        pub mutation_guard: IssueMutationGuardView,
        #[schemars(length(max = 128))]
        pub activity: Vec<IssueActivityView>,
        pub next: Option<IssueReadNextView>,
    }
}

/// Direct P/I/S/C/T reopen wire contracts. Authored requests are normalized
/// into the private `reopen_contracts` owner before any lifecycle mutation.
pub(super) mod direct_reopen_contract {
    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};

    use super::{AssignmentStateInput, deserialize_public_cursor, deserialize_public_positive};

    pub(crate) const MAX_REOPEN_REASON_BYTES: usize = 2_048;
    pub(crate) const MAX_REOPEN_CLOSURE_ROWS: usize = 4_096;
    pub(crate) const MAX_REOPEN_PAYLOAD_BYTES: usize = 1_048_576;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CoordinatorReopenRequest {
        pub(crate) path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) expected_generation: u64,
        #[schemars(length(min = 1, max = 2_048))]
        pub(crate) reason: String,
    }

    #[derive(
        Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
    )]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum DirectReopenKind {
        Project,
        Initiative,
        Sequence,
        Cycle,
        Task,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum DirectReopenOperation {
        Reopened,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum ReconciliationState {
        OpenReconciliation,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum ReseededActionState {
        Pending,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct OpenedReconciliationView {
        pub(crate) path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) document_generation: u64,
        pub(crate) state: ReconciliationState,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct InvalidatedReviewView {
        pub(crate) path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) action_generation: u64,
        pub(crate) action_id: String,
        #[schemars(required)]
        pub(crate) receipt_id: Option<String>,
        pub(crate) prior_state: AssignmentStateInput,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct ReseededActionView {
        pub(crate) path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) action_generation: u64,
        pub(crate) action_id: String,
        pub(crate) state: ReseededActionState,
        #[schemars(length(max = 4_096))]
        pub(crate) waits_for: Vec<String>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CoordinatorReopenResult {
        pub(crate) operation: DirectReopenOperation,
        pub(crate) path: String,
        pub(crate) kind: DirectReopenKind,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) from_generation: u64,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) to_generation: u64,
        pub(crate) project_path: String,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) workspace_cursor: u64,
        #[schemars(length(max = 4_096))]
        pub(crate) opened_reconciliation: Vec<OpenedReconciliationView>,
        #[schemars(length(max = 4_096))]
        pub(crate) invalidated_reviews: Vec<InvalidatedReviewView>,
        #[schemars(length(max = 4_096))]
        pub(crate) reseeded_actions: Vec<ReseededActionView>,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) retained_sibling_receipt_count: u64,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CurrentReconciliationView {
        pub(crate) selected_path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) selected_generation: u64,
        #[schemars(length(max = 4_096))]
        pub(crate) opened_reconciliation: Vec<OpenedReconciliationView>,
        #[schemars(length(max = 4_096))]
        pub(crate) affected_pending_actions: Vec<ReseededActionView>,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) retained_sibling_receipt_count: u64,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum ReopenFailureCode {
        InvalidInput,
        CoordinationRejected,
        StaleGeneration,
        ReopenUnavailable,
        RequestTooLarge,
        ResponseTooLarge,
        BackendError,
        CorruptLedger,
    }
}

/// Final P09 central-loop wire contracts. These authored request and receipt
/// shapes are intentionally separate from the private normalized, frozen, and
/// affordance models in `control_contracts`; later routing tasks consume them
/// without making transport input authoritative.
#[expect(
    dead_code,
    reason = "closed C05 wire contracts precede route and lifecycle consumers in later tasks"
)]
pub(super) mod control_contract {
    use std::borrow::Cow;

    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};

    use crate::coordination::closure::CycleCleanupOutcome;

    use super::{
        ActionInput, AssignmentStateInput, CoordinatorCreateKind, CoordinatorCreateReference,
        FindingSeverityInput, FrozenSpecificationSectionTarget, LifecycleStageInput,
        RepositoryBasisView, RoleInput, WorkspaceProvenanceKey, deserialize_public_cursor,
        deserialize_public_positive, deserialize_required_option,
    };

    pub(crate) const MAX_PUBLIC_PAYLOAD_BYTES: usize = 1_048_576;
    pub(crate) const MAX_STATUS_PROJECTS: usize = 99;
    pub(crate) const MAX_SCOPE_ACTIONS: usize = 256;
    pub(crate) const MAX_SCOPE_DEPENDENCIES: usize = 1_024;
    pub(crate) const MAX_CURRENT_FINDINGS: usize = 128;
    pub(crate) const MAX_PAGE_ITEMS: u16 = 128;
    pub(crate) const MAX_INVENTORY_ITEMS: usize = 256;
    pub(crate) const MAX_PREDECESSOR_PUBLICATIONS: usize = 256;
    pub(crate) const MAX_AUTHORED_LIST_ITEMS: usize = 128;
    pub(crate) const MAX_ASSIGNMENT_EXCERPT_BYTES: usize = 1_024;
    pub(crate) const MAX_CONTROL_TEXT_BYTES: usize = 2_048;
    pub(crate) const MAX_FINDINGS: usize = 64;
    pub(crate) const MAX_FINDING_SUMMARY_BYTES: usize = 512;
    pub(crate) const MAX_FINDING_DETAIL_BYTES: usize = 16_384;

    fn deserialize_page_limit<'de, D>(deserializer: D) -> Result<u16, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = u16::deserialize(deserializer)?;
        if (1..=MAX_PAGE_ITEMS).contains(&value) {
            Ok(value)
        } else {
            Err(serde::de::Error::custom("page limit must be in 1..=128"))
        }
    }

    fn deserialize_nonempty_findings<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
    where
        D: serde::Deserializer<'de>,
        T: Deserialize<'de>,
    {
        let findings = Vec::<T>::deserialize(deserializer)?;
        if (1..=MAX_FINDINGS).contains(&findings.len()) {
            Ok(findings)
        } else {
            Err(serde::de::Error::custom(
                "changes_requested findings must contain 1..=64 rows",
            ))
        }
    }

    fn deserialize_present_page<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
    where
        D: serde::Deserializer<'de>,
        T: Deserialize<'de>,
    {
        T::deserialize(deserializer).map(Some)
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(untagged)]
    pub enum CoordinatorStatusRequest {
        Workspace(WorkspaceStatusRequest),
        Scope(ScopeStatusRequest),
        ReviewRecords(ReviewRecordsStatusRequest),
        Recovery(RecoveryStatusRequest),
    }

    #[derive(JsonSchema)]
    #[schemars(untagged)]
    enum CoordinatorStatusRequestSchema {
        Workspace(WorkspaceStatusRequest),
        Scope(ScopeStatusRequest),
        ReviewRecords(ReviewRecordsStatusRequest),
        Recovery(RecoveryStatusRequest),
    }

    impl JsonSchema for CoordinatorStatusRequest {
        fn schema_name() -> Cow<'static, str> {
            Cow::Borrowed("CoordinatorStatusRequest")
        }

        fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
            let mut schema = CoordinatorStatusRequestSchema::json_schema(generator);
            schema
                .as_object_mut()
                .expect("derived status union schema is an object")
                .insert(
                    "type".to_owned(),
                    serde_json::Value::String("object".to_owned()),
                );
            schema
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct WorkspaceStatusRequest {
        pub(crate) concern: WorkspaceConcern,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum WorkspaceConcern {
        Workspace,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct ScopeStatusRequest {
        pub(crate) concern: ScopeConcern,
        pub(crate) path: String,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum ScopeConcern {
        Scope,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct ReviewRecordsStatusRequest {
        pub(crate) concern: ReviewRecordsConcern,
        pub(crate) path: String,
        #[serde(default, deserialize_with = "deserialize_present_page")]
        #[schemars(with = "ReviewRecordsPageInput")]
        pub(crate) page: Option<ReviewRecordsPageInput>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum ReviewRecordsConcern {
        ReviewRecords,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct RecoveryStatusRequest {
        pub(crate) concern: RecoveryConcern,
        pub(crate) path: String,
        #[serde(default, deserialize_with = "deserialize_present_page")]
        #[schemars(with = "RecoveryPageInput")]
        pub(crate) page: Option<RecoveryPageInput>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum RecoveryConcern {
        Recovery,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct ReviewRecordsPageInput {
        #[serde(deserialize_with = "deserialize_required_option")]
        #[schemars(required, range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) review_cursor: Option<u64>,
        #[serde(deserialize_with = "deserialize_required_option")]
        #[schemars(required)]
        pub(crate) finding_after: Option<String>,
        #[serde(deserialize_with = "deserialize_required_option")]
        #[schemars(required)]
        pub(crate) evidence_after: Option<String>,
        #[serde(deserialize_with = "deserialize_page_limit")]
        #[schemars(range(min = 1, max = 128))]
        pub(crate) limit: u16,
    }

    impl Default for ReviewRecordsPageInput {
        fn default() -> Self {
            Self {
                review_cursor: None,
                finding_after: None,
                evidence_after: None,
                limit: MAX_PAGE_ITEMS,
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct RecoveryPageInput {
        #[serde(deserialize_with = "deserialize_required_option")]
        #[schemars(required, range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) recovery_cursor: Option<u64>,
        #[serde(deserialize_with = "deserialize_required_option")]
        #[schemars(required, range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) after: Option<u64>,
        #[serde(deserialize_with = "deserialize_page_limit")]
        #[schemars(range(min = 1, max = 128))]
        pub(crate) limit: u16,
    }

    impl Default for RecoveryPageInput {
        fn default() -> Self {
            Self {
                recovery_cursor: None,
                after: None,
                limit: MAX_PAGE_ITEMS,
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
    pub(crate) enum CoordinatorNextRequest {
        Inspect {
            scope: String,
        },
        Checkout {
            scope: String,
            selection: CheckoutSelectionInput,
        },
    }

    #[derive(JsonSchema)]
    #[schemars(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
    enum CoordinatorNextRequestSchema {
        Inspect {
            scope: String,
        },
        Checkout {
            scope: String,
            selection: CheckoutSelectionInput,
        },
    }

    impl JsonSchema for CoordinatorNextRequest {
        fn schema_name() -> Cow<'static, str> {
            Cow::Borrowed("CoordinatorNextRequest")
        }

        fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
            let mut schema = CoordinatorNextRequestSchema::json_schema(generator);
            schema
                .as_object_mut()
                .expect("derived next union schema is an object")
                .insert(
                    "type".to_owned(),
                    serde_json::Value::String("object".to_owned()),
                );
            schema
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CheckoutSelectionInput {
        pub(crate) path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        pub(crate) role: RoleInput,
        pub(crate) action: ActionInput,
        pub(crate) eligibility_digest: String,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) affordance_cursor: u64,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum CheckoutDisposition {
        Inspected,
        Existing,
        Reserved,
        Resumed,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum CheckoutReason {
        InspectionOnly,
        ActiveAssignment,
        SelectedActionReserved,
        SelectedBlockedResumed,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CheckoutView {
        pub(crate) disposition: CheckoutDisposition,
        pub(crate) reason: CheckoutReason,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CheckoutAffordanceView {
        pub(crate) path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        pub(crate) role: RoleInput,
        pub(crate) action: ActionInput,
        pub(crate) eligibility_digest: String,
        pub(crate) checkout_request: CheckoutRequestView,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CheckoutRequestView {
        pub(crate) mode: CheckoutMode,
        pub(crate) scope: String,
        pub(crate) selection: CheckoutSelectionInput,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum CheckoutMode {
        Checkout,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct AvailableCycleView {
        pub(crate) path: String,
        #[schemars(length(min = 1, max = 2_048))]
        pub(crate) title: String,
        #[schemars(length(min = 1, max = 2_048))]
        pub(crate) outcome: String,
        #[schemars(length(min = 1, max = 2_048))]
        pub(crate) repository: String,
        #[schemars(length(min = 1, max = 128))]
        pub(crate) specification_sections: Vec<FrozenSpecificationSectionTarget>,
        #[schemars(length(min = 1, max = 128))]
        pub(crate) entry_conditions: Vec<String>,
        #[schemars(length(min = 1, max = 128))]
        pub(crate) exit_evidence: Vec<String>,
        #[schemars(length(min = 1, max = 2_048))]
        pub(crate) handoff: String,
        pub(crate) sequence_path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) sequence_generation: u64,
        pub(crate) sequence_digest: String,
        #[schemars(length(max = 256))]
        pub(crate) predecessor_publications: Vec<PredecessorPublicationInput>,
        pub(crate) availability_digest: String,
        pub(crate) materialize_request: MaterializeCycleRequestView,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CoordinatorNextResult {
        mode: NextMode,
        checkout: CheckoutView,
        #[schemars(required)]
        assignment: Option<AssignmentSummaryView>,
        #[schemars(required)]
        prompt_request: Option<PromptRequestGuard>,
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        affordance_cursor: u64,
        #[schemars(required)]
        scope_action: Option<CheckoutAffordanceView>,
        #[schemars(length(max = 256))]
        eligible_tasks: Vec<CheckoutAffordanceView>,
        #[schemars(length(max = 256))]
        available_cycles: Vec<AvailableCycleView>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum CoordinatorNextOutcome {
        Inspected {
            assignment: Option<AssignmentSummaryView>,
        },
        Existing {
            assignment: AssignmentSummaryView,
            prompt_request: PromptRequestGuard,
        },
        Reserved {
            assignment: AssignmentSummaryView,
            prompt_request: PromptRequestGuard,
        },
        Resumed {
            assignment: AssignmentSummaryView,
            prompt_request: PromptRequestGuard,
        },
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CheckoutResultAuthority {
        pub(crate) disposition: CheckoutDisposition,
        pub(crate) assignment: AssignmentSummaryView,
        pub(crate) prompt_request: PromptRequestGuard,
        pub(crate) affordance_cursor: u64,
    }

    impl CheckoutResultAuthority {
        pub(crate) fn new(
            disposition: CheckoutDisposition,
            assignment: AssignmentSummaryView,
            prompt_request: PromptRequestGuard,
            affordance_cursor: u64,
        ) -> Self {
            Self {
                disposition,
                assignment,
                prompt_request,
                affordance_cursor,
            }
        }
    }

    impl CoordinatorNextResult {
        pub(crate) fn from_outcome(
            outcome: CoordinatorNextOutcome,
            affordance_cursor: u64,
            scope_action: Option<CheckoutAffordanceView>,
            eligible_tasks: Vec<CheckoutAffordanceView>,
            available_cycles: Vec<AvailableCycleView>,
        ) -> Self {
            let (mode, disposition, reason, assignment, prompt_request) = match outcome {
                CoordinatorNextOutcome::Inspected { assignment } => (
                    NextMode::Inspect,
                    CheckoutDisposition::Inspected,
                    CheckoutReason::InspectionOnly,
                    assignment,
                    None,
                ),
                CoordinatorNextOutcome::Existing {
                    assignment,
                    prompt_request,
                } => (
                    NextMode::Checkout,
                    CheckoutDisposition::Existing,
                    CheckoutReason::ActiveAssignment,
                    Some(assignment),
                    Some(prompt_request),
                ),
                CoordinatorNextOutcome::Reserved {
                    assignment,
                    prompt_request,
                } => (
                    NextMode::Checkout,
                    CheckoutDisposition::Reserved,
                    CheckoutReason::SelectedActionReserved,
                    Some(assignment),
                    Some(prompt_request),
                ),
                CoordinatorNextOutcome::Resumed {
                    assignment,
                    prompt_request,
                } => (
                    NextMode::Checkout,
                    CheckoutDisposition::Resumed,
                    CheckoutReason::SelectedBlockedResumed,
                    Some(assignment),
                    Some(prompt_request),
                ),
            };
            Self {
                mode,
                checkout: CheckoutView {
                    disposition,
                    reason,
                },
                assignment,
                prompt_request,
                affordance_cursor,
                scope_action,
                eligible_tasks,
                available_cycles,
            }
        }

        pub(crate) fn validate_checkout_authority(
            &self,
            expected: &CheckoutResultAuthority,
        ) -> Result<(), &'static str> {
            let expected_reason = match expected.disposition {
                CheckoutDisposition::Existing => CheckoutReason::ActiveAssignment,
                CheckoutDisposition::Reserved => CheckoutReason::SelectedActionReserved,
                CheckoutDisposition::Resumed => CheckoutReason::SelectedBlockedResumed,
                CheckoutDisposition::Inspected => {
                    return Err("checkout receipt authority cannot describe inspection");
                }
            };
            if self.mode != NextMode::Checkout
                || self.checkout.disposition != expected.disposition
                || self.checkout.reason != expected_reason
                || self.assignment.as_ref() != Some(&expected.assignment)
                || self.prompt_request.as_ref() != Some(&expected.prompt_request)
                || self.affordance_cursor != expected.affordance_cursor
            {
                return Err("checkout receipt result diverges from its authoritative outcome");
            }
            Ok(())
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum NextMode {
        Inspect,
        Checkout,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct AssignmentSummaryView {
        pub(crate) path: String,
        pub(crate) title: String,
        #[schemars(length(max = 1_024))]
        pub(crate) objective_excerpt: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        pub(crate) role: RoleInput,
        pub(crate) action: ActionInput,
        pub(crate) stage: LifecycleStageInput,
        pub(crate) state: AssignmentStateInput,
        pub(crate) context_digest: String,
        pub(crate) planning_snapshot_digest: String,
        pub(crate) repository_basis: RepositoryBasisView,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct PredecessorPublicationInput {
        pub(crate) cycle_path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) cycle_generation: u64,
        pub(crate) publication_receipt_id: String,
        pub(crate) remote: String,
        pub(crate) remote_main_commit: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct AvailableCycleInput {
        pub(crate) path: String,
        pub(crate) title: String,
        pub(crate) outcome: String,
        pub(crate) repository: String,
        pub(crate) specification_sections: Vec<FrozenSpecificationSectionTarget>,
        pub(crate) entry_conditions: Vec<String>,
        pub(crate) exit_evidence: Vec<String>,
        pub(crate) handoff: String,
        pub(crate) sequence_path: String,
        pub(crate) sequence_generation: u64,
        pub(crate) sequence_digest: String,
        pub(crate) predecessor_publications: Vec<PredecessorPublicationInput>,
        pub(crate) expected_workspace_cursor: u64,
        pub(crate) authorization: CoordinatorCreateReference,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
    pub(crate) enum CoordinatorCreateRequest {
        Allocate {
            parent: Option<String>,
            title: String,
            #[serde(deserialize_with = "deserialize_public_cursor")]
            expected_workspace_cursor: u64,
            authorization: Option<CoordinatorCreateReference>,
        },
        MaterializeCycle {
            path: String,
            #[serde(deserialize_with = "deserialize_public_cursor")]
            expected_workspace_cursor: u64,
            authorization: CoordinatorCreateReference,
            sequence_path: String,
            #[serde(deserialize_with = "deserialize_public_positive")]
            sequence_generation: u64,
            sequence_digest: String,
            predecessor_publications: Vec<PredecessorPublicationInput>,
            availability_digest: String,
        },
    }

    #[derive(JsonSchema)]
    #[schemars(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
    enum CoordinatorCreateRequestSchema {
        Allocate {
            parent: Option<String>,
            #[schemars(length(min = 1, max = 2_048))]
            title: String,
            #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
            expected_workspace_cursor: u64,
            authorization: Option<CoordinatorCreateReference>,
        },
        MaterializeCycle {
            path: String,
            #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
            expected_workspace_cursor: u64,
            authorization: CoordinatorCreateReference,
            sequence_path: String,
            #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
            sequence_generation: u64,
            sequence_digest: String,
            #[schemars(length(max = 256))]
            predecessor_publications: Vec<PredecessorPublicationInput>,
            availability_digest: String,
        },
    }

    impl JsonSchema for CoordinatorCreateRequest {
        fn schema_name() -> Cow<'static, str> {
            Cow::Borrowed("CoordinatorCreateRequest")
        }

        fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
            let mut schema = CoordinatorCreateRequestSchema::json_schema(generator);
            schema
                .as_object_mut()
                .expect("derived create union schema is an object")
                .insert(
                    "type".to_owned(),
                    serde_json::Value::String("object".to_owned()),
                );
            schema
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct MaterializeCycleRequestView {
        pub(crate) operation: MaterializeCycleOperation,
        pub(crate) path: String,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) expected_workspace_cursor: u64,
        pub(crate) authorization: CoordinatorCreateReference,
        pub(crate) sequence_path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) sequence_generation: u64,
        pub(crate) sequence_digest: String,
        #[schemars(length(max = 256))]
        pub(crate) predecessor_publications: Vec<PredecessorPublicationInput>,
        pub(crate) availability_digest: String,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum MaterializeCycleOperation {
        MaterializeCycle,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(untagged)]
    pub(crate) enum CoordinatorCreateResult {
        Allocated(AllocationReceipt),
        CycleMaterialized(CycleMaterializedReceipt),
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct AllocationReceipt {
        pub(crate) kind: CoordinatorCreateKind,
        pub(crate) path: String,
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) workspace_cursor: u64,
        pub(crate) actor_workspace: WorkspaceProvenanceKey,
        pub(crate) target_workspace: WorkspaceProvenanceKey,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CycleMaterializedReceipt {
        pub(crate) operation: CycleMaterializedOperation,
        pub(crate) kind: CycleMaterializedKind,
        pub(crate) path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) workspace_cursor: u64,
        pub(crate) actor_workspace: WorkspaceProvenanceKey,
        pub(crate) target_workspace: WorkspaceProvenanceKey,
        pub(crate) sequence_path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) sequence_generation: u64,
        pub(crate) sequence_digest: String,
        #[schemars(length(max = 256))]
        pub(crate) predecessor_publications: Vec<PredecessorPublicationInput>,
        pub(crate) availability_digest: String,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum CycleMaterializedOperation {
        CycleMaterialized,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum CycleMaterializedKind {
        Cycle,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum VerificationState {
        Passed,
        Failed,
        NotApplicable,
        Incomplete,
        UnsafeCleanup,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct VerificationReceipt {
        pub(crate) state: VerificationState,
        pub(crate) path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        pub(crate) context_digest: String,
        pub(crate) evidence_digest: String,
        pub(crate) cleanup_safe: bool,
        pub(crate) evidence: VerificationEvidenceView,
        #[schemars(length(max = 256))]
        pub(crate) reusable_guards: Vec<VerificationGuardView>,
        #[schemars(required)]
        pub(crate) submission: Option<PromptRequestGuard>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct VerificationEvidenceView {
        pub(crate) role: RoleInput,
        pub(crate) stage: LifecycleStageInput,
        pub(crate) verification_profile: String,
        pub(crate) planning_snapshot_digest: String,
        pub(crate) policy_blob: String,
        pub(crate) policy_digest: String,
        pub(crate) workflow_contract_digest: String,
        pub(crate) repository_basis: RepositoryBasisView,
        #[schemars(length(max = 256))]
        pub(crate) results: Vec<super::CheckResult>,
        #[schemars(length(max = 256))]
        pub(crate) omitted_checks: Vec<super::OmittedCheck>,
        pub(crate) required_check_count: u32,
        pub(crate) bundle_digest: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct VerificationGuardView {
        pub(crate) name: String,
        pub(crate) digest: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct PromptSubmissionContract {
        pub(crate) allowed_outcomes: Vec<SubmissionDisposition>,
        pub(crate) generation: u64,
        pub(crate) context_digest: String,
        pub(crate) rules: Vec<SubmissionFieldRule>,
    }

    /// Concise prompt output has no structured semantic mirror. The renderer is
    /// the sole constructor and this private field prevents accidental JSON
    /// construction by later routes.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct ConcisePromptResult(String);

    impl ConcisePromptResult {
        pub(crate) fn new(rendered: String) -> Result<Self, &'static str> {
            if rendered.is_empty() || rendered.len() > MAX_PUBLIC_PAYLOAD_BYTES {
                Err("concise prompt must fit 1..=1 MiB UTF-8 bytes")
            } else {
                Ok(Self(rendered))
            }
        }

        pub(crate) fn as_str(&self) -> &str {
            &self.0
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum SubmissionFieldRule {
        SummaryRequired,
        SummaryForbidden,
        ReportRequired,
        ReportForbidden,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum SubmissionDisposition {
        Blocked,
        ReturnedAssignment,
        Completed,
        Accepted,
        ChangesRequested,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(untagged)]
    pub(crate) enum SubmissionOutcomeInput {
        Blocked(BlockedSubmissionInput),
        ReturnedAssignment(ReturnedAssignmentInput),
        Completed(CompletedSubmissionInput),
        CycleCleanup(CycleCleanupSubmissionInput),
        Sprawl(SprawlSubmissionInput),
        Accepted(AcceptedSubmissionInput),
        ChangesRequested(ChangesRequestedSubmissionInput),
        PlanningSession(PlanningSessionSubmitOutcome),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum PlanningSessionSubmitOutcome {
        WithdrawCandidate,
        ReturnPlanningSession,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CoordinatorSubmitRequest {
        pub(crate) path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(required)]
        pub(crate) session_id: Option<String>,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        pub(crate) context_digest: String,
        pub(crate) outcome: SubmissionOutcomeInput,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct PlanningSessionSubmissionReceipt {
        pub(crate) project_path: String,
        pub(crate) session_id: String,
        pub(crate) generation: u64,
        pub(crate) context_digest: String,
        pub(crate) state: super::PlanningSessionStateInput,
        pub(crate) workspace_cursor: u64,
        pub(crate) detail: String,
    }

    macro_rules! disposition_token {
        ($name:ident, $variant:ident) => {
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
            #[serde(rename_all = "snake_case")]
            pub(crate) enum $name {
                $variant,
            }
        };
    }

    disposition_token!(BlockedDisposition, Blocked);
    disposition_token!(ReturnedAssignmentDisposition, ReturnedAssignment);
    disposition_token!(CompletedDisposition, Completed);
    disposition_token!(CycleCleanupDisposition, CycleCleanup);
    disposition_token!(SprawlDisposition, Sprawl);
    disposition_token!(AcceptedDisposition, Accepted);
    disposition_token!(ChangesRequestedDisposition, ChangesRequested);
    disposition_token!(PlanningKind, Planning);
    disposition_token!(BoundaryKind, Boundary);
    disposition_token!(CleanDisposition, Clean);

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct BlockedSubmissionInput {
        pub(crate) disposition: BlockedDisposition,
        #[schemars(length(min = 1, max = 2_048))]
        pub(crate) summary: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct ReturnedAssignmentInput {
        pub(crate) disposition: ReturnedAssignmentDisposition,
        #[schemars(length(min = 1, max = 2_048))]
        pub(crate) summary: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CompletedSubmissionInput {
        pub(crate) disposition: CompletedDisposition,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum CycleCleanupResultInput {
        Accepted,
        Blocked,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CycleCleanupPublicationInput {
        pub(crate) publication_id: String,
        pub(crate) publication_digest: String,
        pub(crate) remote_readback_sha: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CycleCleanupProcessAuditInput {
        pub(crate) all_owned_processes_closed: bool,
        #[schemars(length(min = 1, max = 65_536))]
        pub(crate) evidence: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(tag = "disposition", rename_all = "snake_case", deny_unknown_fields)]
    pub(crate) enum CycleCleanupRootInput {
        Cleaned {
            authority_root: String,
            cargo_invocation: String,
            succeeded: bool,
            #[schemars(length(min = 1, max = 65_536))]
            outcome_evidence: String,
        },
        NotApplicable {
            authority_root: String,
            #[schemars(length(min = 1, max = 65_536))]
            repository_kind_evidence: String,
        },
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct CycleCleanupSubmissionInput {
        pub(crate) disposition: CycleCleanupDisposition,
        pub(crate) result: CycleCleanupResultInput,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) attempt_generation: u64,
        pub(crate) publication: CycleCleanupPublicationInput,
        pub(crate) process_audit: CycleCleanupProcessAuditInput,
        #[schemars(length(min = 1, max = 128))]
        pub(crate) authority_roots: Vec<CycleCleanupRootInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(required, length(min = 1, max = 2_048))]
        pub(crate) failure_summary: Option<String>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum SprawlVerdictInput {
        Clean,
        Report,
        ReportWithEscalations,
        Blocked,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct SprawlSubmissionInput {
        pub(crate) disposition: SprawlDisposition,
        pub(crate) verdict: SprawlVerdictInput,
        #[schemars(length(min = 1, max = 65_536))]
        pub(crate) normalized_result: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct AcceptedSubmissionInput {
        pub(crate) disposition: AcceptedDisposition,
        pub(crate) report: CleanReviewReportInput,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct ChangesRequestedSubmissionInput {
        pub(crate) disposition: ChangesRequestedDisposition,
        pub(crate) report: ChangesRequestedReviewReportInput,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(untagged)]
    pub(crate) enum CleanReviewReportInput {
        Planning(PlanningCleanReportInput),
        Boundary(BoundaryCleanReportInput),
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(untagged)]
    pub(crate) enum ChangesRequestedReviewReportInput {
        Planning(PlanningChangesReportInput),
        Boundary(BoundaryChangesReportInput),
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct PlanningCleanReportInput {
        pub(crate) kind: PlanningKind,
        pub(crate) disposition: CleanDisposition,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct BoundaryCleanReportInput {
        pub(crate) kind: BoundaryKind,
        pub(crate) disposition: CleanDisposition,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct PlanningChangesReportInput {
        pub(crate) kind: PlanningKind,
        pub(crate) disposition: ChangesRequestedDisposition,
        #[serde(deserialize_with = "deserialize_nonempty_findings")]
        #[schemars(length(min = 1, max = 64))]
        pub(crate) findings: Vec<PlanningFindingInput>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct BoundaryChangesReportInput {
        pub(crate) kind: BoundaryKind,
        pub(crate) disposition: ChangesRequestedDisposition,
        #[serde(deserialize_with = "deserialize_nonempty_findings")]
        #[schemars(length(min = 1, max = 64))]
        pub(crate) findings: Vec<BoundaryFindingInput>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct PlanningFindingInput {
        pub(crate) revision_path: String,
        pub(crate) section_id: String,
        pub(crate) severity: FindingSeverityInput,
        #[schemars(length(min = 1, max = 512))]
        pub(crate) summary: String,
        #[schemars(length(min = 1, max = 16_384))]
        pub(crate) detail: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct BoundaryFindingInput {
        pub(crate) task_path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) task_generation: u64,
        pub(crate) severity: FindingSeverityInput,
        #[schemars(length(min = 1, max = 512))]
        pub(crate) summary: String,
        #[schemars(length(min = 1, max = 16_384))]
        pub(crate) detail: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct SubmissionReceipt {
        pub(crate) operation: SubmittedOperation,
        pub(crate) path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        pub(crate) assignment_id: String,
        pub(crate) outcome: SubmissionDisposition,
        pub(crate) before: AssignmentStateView,
        pub(crate) after: AssignmentStateView,
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) workspace_cursor: u64,
        #[schemars(required)]
        pub(crate) review_receipt: Option<ReviewReceiptView>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub(crate) cycle_cleanup: Option<CycleCleanupOutcome>,
        #[schemars(length(max = 4_096))]
        pub(crate) invalidated: Vec<InvalidatedReviewView>,
        #[schemars(length(max = 4_096))]
        pub(crate) reseeded: Vec<ReseededActionView>,
        #[schemars(required)]
        pub(crate) prompt_request: Option<PromptRequestGuard>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(untagged)]
    pub(crate) enum CoordinatorSubmitResult {
        Assignment(Box<SubmissionReceipt>),
        PlanningSession(PlanningSessionSubmissionReceipt),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum SubmittedOperation {
        Submitted,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct AssignmentStateView {
        pub(crate) role: RoleInput,
        pub(crate) action: ActionInput,
        pub(crate) stage: LifecycleStageInput,
        pub(crate) state: AssignmentStateInput,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct PromptRequestGuard {
        pub(crate) path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) generation: u64,
        pub(crate) context_digest: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct ReviewReceiptView {
        pub(crate) kind: ReviewReceiptKind,
        pub(crate) disposition: ReviewReceiptDisposition,
        pub(crate) frozen_basis_digest: String,
        pub(crate) evidence_id: String,
        pub(crate) finding_ids: Vec<String>,
        pub(crate) finding_targets: Vec<String>,
        pub(crate) invalidated: Vec<InvalidatedReviewView>,
        pub(crate) reseeded: Vec<ReseededActionView>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum ReviewReceiptKind {
        Planning,
        Boundary,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum ReviewReceiptDisposition {
        Clean,
        ChangesRequested,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct InvalidatedReviewView {
        pub(crate) path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) action_generation: u64,
        pub(crate) action_id: String,
        #[schemars(required)]
        pub(crate) receipt_id: Option<String>,
        pub(crate) prior_state: AssignmentStateInput,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct ReseededActionView {
        pub(crate) path: String,
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) action_generation: u64,
        pub(crate) action_id: String,
        pub(crate) state: PendingState,
        pub(crate) waits_for: Vec<String>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum PendingState {
        Pending,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct RecoveryStatusResult {
        pub(crate) path: String,
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        pub(crate) recovery_cursor: u64,
        #[schemars(length(max = 128))]
        pub(crate) items: Vec<RecoveryRecordView>,
        #[schemars(required)]
        pub(crate) next: Option<RecoveryContinuationRequest>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct RecoveryContinuationRequest {
        pub(crate) concern: RecoveryConcern,
        pub(crate) path: String,
        pub(crate) page: RecoveryPageInput,
    }

    impl RecoveryContinuationRequest {
        pub(crate) fn new(path: String, page: RecoveryPageInput) -> Self {
            Self {
                concern: RecoveryConcern::Recovery,
                path,
                page,
            }
        }
    }

    /// Workspace, scope, and review-record status are concise-only. Recovery is
    /// the sole structured status shape.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum CoordinatorStatusResult {
        Workspace(ConciseStatusResult),
        Scope(ConciseStatusResult),
        ReviewRecords(ConciseStatusResult),
        Recovery(RecoveryStatusResult),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct ConciseStatusResult(String);

    impl ConciseStatusResult {
        pub(crate) fn new(rendered: String) -> Result<Self, &'static str> {
            if rendered.is_empty() || rendered.len() > MAX_PUBLIC_PAYLOAD_BYTES {
                Err("concise status must fit 1..=1 MiB UTF-8 bytes")
            } else {
                Ok(Self(rendered))
            }
        }

        pub(crate) fn as_str(&self) -> &str {
            &self.0
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
    #[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
    pub(crate) enum RecoveryRecordView {
        Generation {
            path: String,
            detail: String,
        },
        Publication {
            path: String,
            detail: String,
        },
        Reconciliation {
            #[serde(flatten)]
            reconciliation: super::direct_reopen_contract::CurrentReconciliationView,
        },
    }
}

pub use control_contract::CoordinatorStatusRequest as StatusRequest;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorEditRequest {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(required)]
    pub planning_session: Option<CoordinatorCreateReference>,
    pub expected_generation: u64,
    /// Ordered document edits sharing the same live generation and transaction
    /// as any sequence edits.
    #[serde(default)]
    pub document_operations: Vec<DocumentEditInput>,
    /// Legacy task-only dependency edits. A nonempty list is inapplicable to
    /// sequence authoring and is rejected atomically with no writes.
    #[serde(default)]
    pub dependency_operations: Vec<DependencyEditInput>,
    /// Ordered sequence-authoring edits. They apply only to a sequence path and
    /// never create cycle entities, documents, actions, assignments, or files.
    #[serde(default)]
    #[schemars(length(min = 1, max = 128))]
    pub sequence_operations: Vec<SequenceEditInput>,
    /// Exact workspace allocation cursor. Required when the sequence batch
    /// declares at least one cycle and otherwise omitted.
    #[serde(default, deserialize_with = "deserialize_optional_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_workspace_cursor: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct SequenceTextInput(#[schemars(length(min = 1, max = 2_048))] String);

impl SequenceTextInput {
    pub(super) fn into_string(self) -> String {
        self.0
    }
}

/// Authored current-document target for a sequence declaration. Transaction-owned
/// guards are resolved by the server and cannot be supplied by the client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecificationSectionInput {
    pub path: String,
    pub section_id: String,
}

/// Frozen immutable specification target exposed after candidate publication.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrozenSpecificationSectionTarget {
    pub revision_path: String,
    pub section_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub(crate) path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub(crate) document_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub(crate) generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub(crate) basis_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub(crate) section_digest: Option<String>,
}

impl FrozenSpecificationSectionTarget {
    pub(crate) fn frozen(revision_path: String, section_id: String) -> Self {
        Self {
            revision_path,
            section_id,
            path: None,
            document_id: None,
            generation: None,
            basis_digest: None,
            section_digest: None,
        }
    }

    pub(crate) fn clear_binding(&mut self) {
        self.path = None;
        self.document_id = None;
        self.generation = None;
        self.basis_digest = None;
        self.section_digest = None;
    }

    pub(crate) fn has_binding(&self) -> bool {
        self.path.is_some()
            && self.document_id.is_some()
            && self.generation.is_some()
            && self.basis_digest.is_some()
            && self.section_digest.is_some()
    }

    pub(crate) fn has_any_binding(&self) -> bool {
        self.path.is_some()
            || self.document_id.is_some()
            || self.generation.is_some()
            || self.basis_digest.is_some()
            || self.section_digest.is_some()
    }
}

impl PartialEq for FrozenSpecificationSectionTarget {
    fn eq(&self, other: &Self) -> bool {
        self.revision_path == other.revision_path && self.section_id == other.section_id
    }
}

impl Eq for FrozenSpecificationSectionTarget {}

impl PartialOrd for FrozenSpecificationSectionTarget {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FrozenSpecificationSectionTarget {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (&self.revision_path, &self.section_id).cmp(&(&other.revision_path, &other.section_id))
    }
}

/// Authored sequence edits. The operation is normalized into the private
/// sequence model before any graph can be constructed or mutated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum SequenceEditInput {
    DeclareCycle {
        title: SequenceTextInput,
        outcome: SequenceTextInput,
        repository: SequenceTextInput,
        #[schemars(length(min = 1, max = 128))]
        specification_sections: Vec<SpecificationSectionInput>,
        #[schemars(length(min = 1, max = 128))]
        entry_conditions: Vec<SequenceTextInput>,
        #[schemars(length(min = 1, max = 128))]
        exit_evidence: Vec<SequenceTextInput>,
        handoff: SequenceTextInput,
    },
    ReviseCycle {
        path: String,
        title: SequenceTextInput,
        outcome: SequenceTextInput,
        repository: SequenceTextInput,
        #[schemars(length(min = 1, max = 128))]
        specification_sections: Vec<SpecificationSectionInput>,
        #[schemars(length(min = 1, max = 128))]
        entry_conditions: Vec<SequenceTextInput>,
        #[schemars(length(min = 1, max = 128))]
        exit_evidence: Vec<SequenceTextInput>,
        handoff: SequenceTextInput,
    },
    RemoveCycle {
        path: String,
    },
    AddPredecessor {
        cycle_path: String,
        depends_on: String,
    },
    RemovePredecessor {
        cycle_path: String,
        depends_on: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentEditInput {
    Insert {
        parent_section_id: Option<String>,
        ordinal: u32,
        heading: String,
        body: String,
        section_kind: SectionKindInput,
    },
    Replace {
        section_id: String,
        heading: String,
        body: String,
        section_kind: SectionKindInput,
    },
    Move {
        section_id: String,
        parent_section_id: Option<String>,
        ordinal: u32,
    },
    Archive {
        section_id: String,
    },
    Restore {
        section_id: String,
        parent_section_id: Option<String>,
        ordinal: u32,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SectionKindInput {
    Purpose,
    Objective,
    Scope,
    Constraint,
    Acceptance,
    Evidence,
    Dependency,
    ReturnContract,
    Narrative,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DependencyEditInput {
    Add { depends_on: String },
    Remove { depends_on: String },
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorPublishRequest {
    pub command: CoordinatorPublishOperation,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoordinatorPublishOperation {
    DocumentRevision {
        path: String,
        expected_generation: u64,
    },
    PlanningSnapshot {
        path: String,
        session_id: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        generation: u64,
        context_digest: String,
        repository_basis_digest: String,
        revisions: Vec<String>,
    },
    PlanningResolution {
        path: String,
        link_id: String,
        planning: AcceptedPlanningReferenceInput,
        source_evidence_id: String,
        source_evidence_digest: String,
        #[schemars(length(min = 1, max = 64))]
        targets: Vec<PlanningResolutionTargetInput>,
    },
    PublicationPrepare {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
    },
    PublicationAttestation {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
        expected_head: String,
        prepared_operation_digest: String,
        one_use_proof: String,
    },
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptedPlanningReferenceInput {
    pub project_path: String,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub project_generation: u64,
    pub snapshot_id: String,
    pub snapshot_digest: String,
    pub review_receipt_id: String,
    pub review_receipt_digest: String,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanningResolutionTargetKindInput {
    New,
    Changed,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningResolutionTargetInput {
    pub path: String,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
    pub target_kind: PlanningResolutionTargetKindInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LifecycleStageInput(LifecycleStage);

#[cfg_attr(
    test,
    expect(
        non_upper_case_globals,
        reason = "compatibility names preserve existing request and view construction sites"
    )
)]
impl LifecycleStageInput {
    pub(super) const fn from_stage(stage: LifecycleStage) -> Self {
        Self(stage)
    }

    #[cfg(test)]
    pub(crate) const AuthoredPlanning: Self = Self(LifecycleStage::AuthoredPlanning);
    #[cfg(test)]
    pub(crate) const PlanningReview: Self = Self(LifecycleStage::PlanningReview);
    #[cfg(test)]
    pub(crate) const Implementation: Self = Self(LifecycleStage::Implementation);
    #[cfg(test)]
    pub(crate) const Complete: Self = Self(LifecycleStage::Complete);
}

impl JsonSchema for LifecycleStageInput {
    fn inline_schema() -> bool {
        LifecycleStage::inline_schema()
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("LifecycleStageInput")
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        LifecycleStage::json_schema(generator)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
pub enum PublicationTargetInput {
    Push { remote: String, destination: String },
    Fsck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GenerationMode {
    Preview,
    Apply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GenerationDriftKind {
    Added,
    Modified,
    Deleted,
    Unexpected,
}

impl GenerationDriftKind {
    pub(super) const fn code(self) -> char {
        match self {
            Self::Added => 'A',
            Self::Modified => 'M',
            Self::Deleted => 'D',
            Self::Unexpected => '?',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationDriftFact {
    pub kind: GenerationDriftKind,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationApplyBasis {
    pub snapshot_digest: String,
    pub candidate_digest: String,
    pub drift_digest: String,
    pub drift: Vec<GenerationDriftFact>,
}

#[derive(Debug, Clone, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct CoordinatorGenerateRequest {
    pub path: String,
    pub mode: GenerationMode,
    pub basis: Option<GenerationApplyBasis>,
}

impl CoordinatorGenerateRequest {
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    pub(super) const fn mode(&self) -> GenerationMode {
        self.mode
    }

    pub(super) const fn apply_basis(&self) -> Option<&GenerationApplyBasis> {
        self.basis.as_ref()
    }
}

impl<'de> Deserialize<'de> for CoordinatorGenerateRequest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct WireRequest {
            path: String,
            mode: GenerationMode,
            basis: Option<GenerationApplyBasis>,
        }

        let request = WireRequest::deserialize(deserializer)?;
        match (request.mode, request.basis.is_some()) {
            (GenerationMode::Preview, false) | (GenerationMode::Apply, true) => Ok(Self {
                path: request.path,
                mode: request.mode,
                basis: request.basis,
            }),
            (GenerationMode::Preview, true) => Err(serde::de::Error::custom(
                "generation preview must omit apply basis",
            )),
            (GenerationMode::Apply, false) => Err(serde::de::Error::custom(
                "generation apply requires exact preview basis",
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionOutcome {
    Blocked,
    Returned,
    Completed,
    Accepted,
}

impl SubmissionOutcome {
    pub(super) const fn terminally_advances(self) -> bool {
        matches!(self, Self::Completed | Self::Accepted)
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorSubmitRequest {
    /// Canonical P/I/S/C/T assignment path. Never append a Vxx document revision.
    pub path: String,
    pub generation: u64,
    pub context_digest: String,
    pub outcome: SubmissionOutcome,
    pub summary: Option<String>,
    pub review_report: Option<PlanningReviewReportInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReviewReportInput {
    pub disposition: PlanningReviewDispositionInput,
    #[schemars(length(max = 64))]
    pub findings: Vec<PlanningReviewFindingInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReviewFindingInput {
    pub revision_path: String,
    pub section_id: String,
    pub severity: FindingSeverityInput,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyRequest {
    /// Canonical P/I/S/C/T assignment path. Never append a Vxx document revision.
    pub path: String,
    pub generation: u64,
    pub context_digest: String,
    pub check_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceRequest {
    /// Canonical P/I/S/C/T evidence scope.
    pub path: String,
    pub aggregation: GitEvidenceAggregation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 128))]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<GitEvidenceContinuationInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceContinuationInput {
    pub snapshot_digest: String,
    #[schemars(length(max = 128))]
    pub span_ids: Vec<String>,
    #[schemars(range(min = 0, max = 512))]
    pub next_commit_index: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentReadRequest {
    /// Canonical document or immutable revision path.
    pub path: String,
    pub offset: Option<u32>,
    pub limit: Option<u32>,
    pub body_limit_bytes: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentReadInput {
    pub selection: DocumentReadSelectionInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<DocumentSearchArchivedInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 128))]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<DocumentReadContinuationInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentReadSelectionInput {
    Outline {
        source: DocumentSourceInput,
    },
    Sections {
        #[schemars(length(min = 1, max = 128))]
        items: Vec<DocumentReadItemInput>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentReadItemInput {
    pub source: DocumentSourceInput,
    #[serde(rename = "section_id")]
    #[schemars(rename = "section_id")]
    pub locator: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentReadContinuationInput {
    pub read_basis_digest: String,
    #[schemars(range(max = 9_223_372_036_854_775_807_u64))]
    pub next_item_index: u64,
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required)]
    pub body: Option<DocumentBodyContinuationInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentBodyContinuationInput {
    pub source: DocumentSourceInput,
    #[serde(rename = "section_id")]
    #[schemars(rename = "section_id")]
    pub locator: String,
    pub body_digest: String,
    #[schemars(range(max = 9_223_372_036_854_775_807_u64))]
    pub next_utf8_byte_offset: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentSearchInput {
    pub basis: DocumentSearchBasisInput,
    pub scope: String,
    pub query: DocumentSearchQueryInput,
    #[schemars(length(min = 1, max = 3))]
    pub fields: Vec<DocumentSearchFieldInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 9))]
    pub section_kinds: Option<Vec<SectionKindInput>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<DocumentSearchArchivedInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 128))]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<DocumentSearchContinuationInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentSearchBasisInput {
    Assignment {
        path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        generation: u64,
        context_digest: String,
    },
    Accepted {
        project_path: String,
        snapshot_id: String,
        snapshot_digest: String,
    },
    Candidate {
        project_path: String,
        snapshot_id: String,
        snapshot_digest: String,
    },
    Drafts {
        scope: String,
    },
    ExplicitRevisions {
        #[schemars(length(min = 1, max = 128))]
        revision_paths: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentSearchQueryInput {
    Literal {
        #[schemars(length(min = 1, max = 256))]
        value: String,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DocumentSearchFieldInput {
    Title,
    Heading,
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentSearchArchivedInput {
    Exclude,
    Include,
    Only,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentSourceInput {
    Revision {
        revision_path: String,
    },
    Draft {
        path: String,
        #[schemars(range(max = 9_223_372_036_854_775_807_u64))]
        generation: u64,
        basis_digest: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentSearchContinuationInput {
    pub request_digest: String,
    pub basis_digest: String,
    pub after: DocumentSearchPositionInput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentSearchPositionInput {
    #[schemars(range(max = 4))]
    pub rank: u8,
    pub source: DocumentSourceInput,
    #[serde(rename = "section_id")]
    #[schemars(rename = "section_id")]
    pub locator: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminCorrectionRequest {
    pub correction: AdminCorrectionOperation,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum AdminCorrectionOperation {
    ReturnAssignment {
        path: String,
        generation: u64,
        context_digest: String,
        reason: String,
    },
    ReopenAccepted {
        path: String,
        generation: u64,
        context_digest: String,
        reason: String,
    },
    ResolveFinding {
        path: String,
        generation: u64,
        context_digest: String,
        finding_id: String,
        reason: String,
    },
    ReleaseReservation {
        path: String,
        generation: u64,
        reason: String,
    },
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminImportRequest {
    /// Exact normalized repository-relative plans/Pxx-* bootstrap project folder.
    pub project_folder: String,
    /// Exact current workspace allocation cursor; zero is the only bootstrap value.
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_workspace_cursor: u64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminPurgeRequest {
    /// Canonical project path used to resolve the owning workspace.
    pub path: String,
    /// Exact preview-bound confirmation. Omit for preview.
    pub confirmation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationResult {
    pub path: String,
    pub operation: String,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    pub context_digest: Option<String>,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_report: Option<PlanningReviewReceiptView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publication_preparation: Option<PublicationPreparationView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentRevisionPublishResult {
    #[serde(flatten)]
    pub result: OperationResult,
    pub revision_path: String,
}

/// Closed publication receipt union. Immutable document publication returns
/// the exact allocated revision path; every other operation returns the
/// ordinary operation receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum CoordinatorPublishResult {
    DocumentRevision(DocumentRevisionPublishResult),
    Operation(OperationResult),
}

impl From<DocumentRevisionPublishResult> for CoordinatorPublishResult {
    fn from(result: DocumentRevisionPublishResult) -> Self {
        Self::DocumentRevision(result)
    }
}

impl From<OperationResult> for CoordinatorPublishResult {
    fn from(result: OperationResult) -> Self {
        Self::Operation(result)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentSectionReceipt {
    pub path: String,
    pub section_id: String,
    #[schemars(range(max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentEditResult {
    #[serde(flatten)]
    pub result: OperationResult,
    #[schemars(length(max = 128))]
    pub section_receipts: Vec<DocumentSectionReceipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SequenceEditResult {
    pub operation: String,
    pub path: String,
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    #[schemars(length(max = 128))]
    pub allocated_paths: Vec<String>,
    pub sequence_digest: String,
}

/// Closed edit receipt union. Sequence authoring returns exactly the
/// `sequence_edited` receipt; document and legacy task-dependency authoring
/// returns exactly the ordinary operation receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum CoordinatorEditResult {
    Sequence(SequenceEditResult),
    Document(DocumentEditResult),
}

impl From<SequenceEditResult> for CoordinatorEditResult {
    fn from(result: SequenceEditResult) -> Self {
        Self::Sequence(result)
    }
}

impl From<DocumentEditResult> for CoordinatorEditResult {
    fn from(result: DocumentEditResult) -> Self {
        Self::Document(result)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReviewReceiptView {
    pub evidence_id: String,
    pub snapshot_id: String,
    pub disposition: PlanningReviewDispositionInput,
    #[schemars(length(max = 64))]
    pub finding_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PublicationPreparationView {
    pub prepared_operation_digest: String,
    pub expected_head: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignmentView {
    pub path: String,
    pub generation: u64,
    pub role: RoleInput,
    pub action: ActionInput,
    pub stage: LifecycleStageInput,
    pub state: AssignmentStateInput,
    pub context_digest: String,
    pub planning_snapshot_digest: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequence_candidates: Vec<SequenceReviewCandidateView>,
    pub check_policy_blob: String,
    pub check_policy_digest: String,
    pub repository: RepositoryBasisView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SequenceReviewCandidateView {
    pub sequence_path: String,
    pub generation: u64,
    pub revision_path: String,
    pub sequence_digest: String,
    pub markdown: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoleInput {
    Coordinator,
    Worker,
    Reviewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionInput {
    Implement,
    Review,
    Verify,
    Generate,
    Publish,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentStateInput {
    Pending,
    CheckedOut,
    Blocked,
    Completed,
    Accepted,
    Returned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepositoryBasisView {
    pub repository_root: String,
    pub worktree_root: String,
    pub branch: String,
    pub base_commit: String,
    pub base_tree: String,
    pub status_digest: String,
    pub authorized_write_paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitEvidenceAggregation {
    Direct,
    Recursive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitCommitView {
    pub commit_id: String,
    pub tree_id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub changes: Vec<GitPathChangeView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitPathChangeView {
    pub kind: super::git_span::GitPathChangeKind,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitSpanView {
    pub path: String,
    pub repository_basis: RepositoryBasisView,
    pub head_commit: String,
    pub commit_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceSetView {
    pub aggregation: GitEvidenceAggregation,
    pub spans: Vec<GitSpanView>,
    pub commits: Vec<GitCommitView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceView {
    pub path: String,
    pub direct: GitEvidenceSetView,
    pub recursive: GitEvidenceSetView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct GitEvidenceReadView {
    #[serde(skip)]
    #[schemars(skip)]
    pub(super) concise: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptSection {
    pub revision_path: String,
    pub section_id: String,
    pub kind: SectionKindInput,
    pub heading: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptCheck {
    pub id: String,
    pub disposition: CheckDispositionInput,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckDispositionInput {
    Required,
    Advisory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReturnContract {
    pub required_fields: Vec<String>,
    pub rejects_authored_commit_sha: bool,
    pub exact_generation: u64,
    pub exact_context_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CycleCleanupPublicationView {
    pub publication_id: String,
    pub publication_digest: String,
    pub remote_readback_sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptEnvelope {
    pub path: String,
    pub role: RoleInput,
    pub action: ActionInput,
    pub stage: LifecycleStageInput,
    pub context_digest: String,
    pub objective: String,
    pub constraints: Vec<String>,
    pub acceptance: Vec<String>,
    pub relevant_sections: Vec<PromptSection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequence_candidates: Vec<SequenceReviewCandidateView>,
    pub dependencies: Vec<String>,
    pub cycle_cleanup_publication: Option<CycleCleanupPublicationView>,
    pub repository_basis: RepositoryBasisView,
    pub git_evidence: Option<GitEvidenceSetView>,
    pub checks: Vec<PromptCheck>,
    pub required_skills: Vec<String>,
    pub profile: String,
    pub return_contract: ReturnContract,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreationContext {
    pub authorization: CoordinatorCreateReference,
    pub target_workspace: WorkspaceProvenanceKey,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_workspace_cursor: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanningSessionStateInput {
    Drafting,
    CandidateReview,
    Accepted,
    Returned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReopenAuthorityView {
    pub receipt_id: String,
    pub result_digest: String,
    pub selected_path: String,
    pub selected_generation: u64,
    pub closure_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningSessionView {
    pub session_id: String,
    pub project_path: String,
    pub generation: u64,
    pub context_digest: String,
    pub state: PlanningSessionStateInput,
    pub opened_stage: LifecycleStageInput,
    pub accepted_snapshot: Option<SnapshotBasisView>,
    pub candidate_snapshot: Option<SnapshotBasisView>,
    pub repository_basis_digest: String,
    pub allocation_cursor: u64,
    #[schemars(required)]
    pub reopen_authority: Option<Box<PlanningReopenAuthorityView>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoordinatorPromptResult {
    Assignment {
        prompt: Box<PromptEnvelope>,
        #[schemars(required)]
        creation_context: Option<CoordinatorCreationContext>,
    },
    Planning {
        session: Box<PlanningSessionView>,
        lifecycle_state: LifecycleStageInput,
        blockers: Vec<String>,
        workspace: Box<WorkspaceStatusView>,
        creation_authority: Box<CoordinatorCreationContext>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationBundle {
    pub workspace_id: String,
    pub path: String,
    pub generation: u64,
    pub context_digest: String,
    pub planning_snapshot_digest: String,
    pub policy_blob: String,
    pub policy_digest: String,
    pub workflow_contract_digest: String,
    pub verification_profile: String,
    pub repository_basis: RepositoryBasisView,
    pub role: RoleInput,
    pub stage: LifecycleStageInput,
    pub results: Vec<CheckResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted_checks: Vec<OmittedCheck>,
    pub selected_passed: bool,
    pub required_check_count: u32,
    pub required_gate: RequiredGateOutcome,
    pub bundle_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OmittedCheck {
    pub id: String,
    pub disposition: CheckDispositionInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequiredGateOutcome {
    NotApplicable,
    Incomplete,
    Passed,
    Failed,
}

impl RequiredGateOutcome {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::NotApplicable => "not_applicable",
            Self::Incomplete => "incomplete",
            Self::Passed => "passed",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckResult {
    pub id: String,
    pub disposition: CheckDispositionInput,
    pub class: CheckResultClass,
    #[serde(
        default,
        skip_serializing_if = "VerificationCleanupState::is_not_applicable"
    )]
    pub cleanup: VerificationCleanupState,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output_truncated: bool,
    pub stdout: String,
    pub stderr: String,
    pub stdout_digest: String,
    pub stderr_digest: String,
    pub command: ProcessInvocation,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerificationCleanupState {
    #[default]
    NotApplicable,
    Complete,
    Incomplete,
}

impl VerificationCleanupState {
    const fn is_not_applicable(&self) -> bool {
        matches!(self, Self::NotApplicable)
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::NotApplicable => "not_applicable",
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckResultClass {
    Passed,
    Failed,
    TimedOut,
    SpawnFailed,
    InvalidWorkingDirectory,
    RejectedExecutable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProcessInvocation {
    pub provider: String,
    pub executable: String,
    pub arguments: Vec<String>,
    pub working_directory: String,
    pub accepted_blob_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentView {
    pub path: String,
    pub revision_path: Option<String>,
    pub title: String,
    pub generation: Option<u64>,
    pub total_sections: u32,
    pub sections: Vec<DocumentSectionView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_candidate: Option<SequenceReviewCandidateView>,
    pub planning: Option<PlanningReadbackView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentSectionView {
    pub section_id: String,
    pub parent_section_id: Option<String>,
    pub heading: String,
    pub body: String,
    pub kind: SectionKindInput,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentSearchView {
    #[serde(skip)]
    #[schemars(skip)]
    pub(super) concise: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentReadView {
    #[serde(skip)]
    #[schemars(skip)]
    pub(super) concise: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotBasisView {
    pub snapshot_id: String,
    pub snapshot_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningStatusView {
    pub accepted: Option<SnapshotBasisView>,
    pub candidate: Option<SnapshotBasisView>,
    pub interrupted_stage: Option<LifecycleStageInput>,
    #[schemars(required)]
    pub session: Option<PlanningSessionView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SprawlVerdictStatusInput {
    Clean,
    Report,
    ReportWithEscalations,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceBasisStatusView {
    pub repository_digest: String,
    pub planning_digest: String,
    pub workflow_digest: String,
    pub checks_digest: String,
    pub constraints_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SprawlStatusView {
    pub result_id: String,
    pub initiative_path: String,
    pub initiative_generation: u64,
    pub action_generation: u64,
    pub verdict: SprawlVerdictStatusInput,
    pub result_digest: String,
    pub correctness_receipt_id: String,
    pub correctness_receipt_digest: String,
    pub basis: EvidenceBasisStatusView,
    pub context_digest: String,
    pub recorded_sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanningResolutionStateInput {
    Open,
    Resolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanningResolutionTargetKindStatusInput {
    Changed,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningResolutionTargetStatusView {
    pub path: String,
    pub generation: u64,
    pub target_kind: PlanningResolutionTargetKindStatusInput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningResolutionStatusView {
    pub link_id: String,
    pub source_evidence_id: String,
    pub source_evidence_digest: String,
    pub source_initiative_path: String,
    pub source_initiative_generation: u64,
    pub planning_snapshot_id: String,
    pub planning_snapshot_digest: String,
    pub planning_review_receipt_id: String,
    pub planning_review_receipt_digest: String,
    pub link_digest: String,
    pub state: PlanningResolutionStateInput,
    #[schemars(length(max = 64))]
    pub targets: Vec<PlanningResolutionTargetStatusView>,
    pub recorded_sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CycleCleanupStateInput {
    Accepted,
    Blocked,
    Invalidated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CycleCleanupStatusView {
    pub attempt_id: String,
    pub cycle_path: String,
    pub cycle_generation: u64,
    pub action_generation: u64,
    pub publication_id: String,
    pub publication_digest: String,
    pub remote_readback_sha: String,
    pub state: CycleCleanupStateInput,
    pub result_digest: String,
    pub recorded_sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VersionClassificationStatusInput {
    Major,
    Minor,
    Patch,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VersionDecisionStatusView {
    pub decision_id: String,
    pub classification: VersionClassificationStatusInput,
    pub prior_version: String,
    pub result_version: String,
    pub decision_digest: String,
    pub basis: EvidenceBasisStatusView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectFinalizationStatusView {
    pub finalization_id: String,
    pub project_path: String,
    pub project_generation: u64,
    pub git_span_id: String,
    pub version_path: String,
    pub changed_paths: Vec<String>,
    pub closure_evidence: Vec<String>,
    pub version_decision: VersionDecisionStatusView,
    pub version_files_digest: String,
    pub lockfile_digest: String,
    pub plugin_manifest_digest: String,
    pub generated_plan_digest: String,
    pub git_integrity_digest: String,
    pub finalization_digest: String,
    pub recorded_sequence: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClosureStatusView {
    #[schemars(length(max = 256))]
    pub sprawl: Vec<SprawlStatusView>,
    #[schemars(length(max = 256))]
    pub resolutions: Vec<PlanningResolutionStatusView>,
    #[schemars(length(max = 256))]
    pub cleanup: Vec<CycleCleanupStatusView>,
    #[schemars(required)]
    pub finalization: Option<ProjectFinalizationStatusView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DependencyEdgeView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precedent: Option<String>,
    pub dependent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReadbackView {
    pub selected_snapshot: Option<SnapshotBasisView>,
    pub planning: PlanningStatusView,
    pub dependencies: Vec<DependencyEdgeView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceStatusView {
    pub registered: bool,
    pub workspace_key: WorkspaceProvenanceKey,
    #[schemars(required, range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub cursor: Option<u64>,
    pub project_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReservationStatusView {
    pub active: bool,
    pub worktree_root: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PersistedGateView {
    pub verification_profile: String,
    pub planning_snapshot_digest: String,
    pub policy_digest: String,
    pub workflow_contract_digest: String,
    pub repository_basis: RepositoryBasisView,
    pub bundle_digest: String,
    pub required_gate: RequiredGateOutcome,
    pub git_observation_digest: String,
    pub recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActionStatusView {
    pub path: String,
    pub generation: u64,
    pub role: RoleInput,
    pub action: ActionInput,
    pub stage: LifecycleStageInput,
    pub state: AssignmentStateInput,
    pub selected_snapshot: Option<SnapshotBasisView>,
    pub dependencies: Vec<String>,
    pub assignment: Option<AssignmentView>,
    pub reservation: Option<ReservationStatusView>,
    pub persisted_gate: Option<PersistedGateView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingKindInput {
    Planning,
    Implementation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverityInput {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingDispositionInput {
    Open,
    Resolved,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewPageInput {
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required)]
    pub finding_after: Option<String>,
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required)]
    pub evidence_after: Option<String>,
    #[schemars(range(min = 1, max = 128))]
    pub limit: u16,
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required, range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub review_cursor: Option<u64>,
}

impl Default for ReviewPageInput {
    fn default() -> Self {
        Self {
            finding_after: None,
            evidence_after: None,
            limit: 128,
            review_cursor: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewRecordStateInput {
    Current,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanningReviewDispositionInput {
    Clean,
    ChangesRequested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewFindingView {
    pub finding_id: String,
    pub path: String,
    pub kind: FindingKindInput,
    #[schemars(required)]
    pub assignment_id: Option<String>,
    #[schemars(required)]
    pub evidence_id: Option<String>,
    pub severity: FindingSeverityInput,
    pub summary: String,
    pub detail: String,
    pub disposition: FindingDispositionInput,
    pub recorded_sequence: u64,
    pub state: ReviewRecordStateInput,
    #[schemars(required)]
    pub invalidated_sequence: Option<u64>,
    #[schemars(required)]
    pub snapshot_id: Option<String>,
    #[schemars(required)]
    pub revision_path: Option<String>,
    #[schemars(required)]
    pub section_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewEvidenceView {
    pub evidence_id: String,
    pub snapshot_id: String,
    pub disposition: PlanningReviewDispositionInput,
    pub recorded_sequence: u64,
    pub state: ReviewRecordStateInput,
    pub matching_finding_ids: Vec<String>,
    #[schemars(required)]
    pub invalidated_sequence: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewFindingPageView {
    pub items: Vec<ReviewFindingView>,
    pub total: u64,
    #[schemars(required)]
    pub next_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewEvidencePageView {
    pub items: Vec<ReviewEvidenceView>,
    pub total: u64,
    #[schemars(required)]
    pub next_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewRecordsView {
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub review_cursor: u64,
    pub findings: ReviewFindingPageView,
    pub evidence: ReviewEvidencePageView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindingStatusView {
    pub finding_id: String,
    pub path: String,
    pub kind: FindingKindInput,
    pub severity: FindingSeverityInput,
    pub summary: String,
    pub disposition: FindingDispositionInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitOperationKindInput {
    GeneratedPlans,
    Publication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitOperationStateInput {
    Prepared,
    GitCommitted,
    ExternalApplied,
    FailedNoMutation,
    Recorded,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicationAttestationStateInput {
    Available,
    Consuming,
    Retryable,
    Consumed,
    Cancelled,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryStateInput {
    Complete,
    Resume,
    Retry,
    AwaitAttestation,
    InspectExternal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitOperationStatusView {
    pub kind: GitOperationKindInput,
    pub state: GitOperationStateInput,
    pub recovery: RecoveryStateInput,
    pub prepared_digest: String,
    pub expected_head: String,
    pub resulting_commit: Option<String>,
    pub snapshot_digest: String,
    pub target: Option<PublicationTargetInput>,
    pub failure: Option<String>,
    pub attestation_state: Option<PublicationAttestationStateInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScopedStatusView {
    pub scope: String,
    pub lifecycle_stage: LifecycleStageInput,
    #[schemars(required)]
    pub reconciliation: Option<direct_reopen_contract::CurrentReconciliationView>,
    pub planning: PlanningStatusView,
    pub closure: ClosureStatusView,
    pub actions: Vec<ActionStatusView>,
    pub findings: Vec<FindingStatusView>,
    pub finding_count: u64,
    pub findings_truncated: bool,
    pub current_clean_evidence_count: u64,
    pub current_changes_requested_evidence_count: u64,
    pub review_records: ReviewRecordsView,
    pub git_evidence: GitEvidenceView,
    pub generated_operation: Option<GitOperationStatusView>,
    pub publication: Option<GitOperationStatusView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConcernScopeStatusView {
    pub(super) scope: String,
    pub(super) lifecycle_stage: LifecycleStageInput,
    pub(super) reconciliation: Option<direct_reopen_contract::CurrentReconciliationView>,
    pub(super) planning: PlanningStatusView,
    pub(super) closure: ClosureStatusView,
    pub(super) actions: Vec<ActionStatusView>,
    pub(super) dependency_edges: Vec<DependencyEdgeView>,
    pub(super) findings: Vec<FindingStatusView>,
    pub(super) finding_count: u64,
    pub(super) findings_truncated: bool,
    pub(super) current_clean_evidence_count: u64,
    pub(super) current_changes_requested_evidence_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusView {
    pub workspace: WorkspaceStatusView,
    pub scope: Option<ScopedStatusView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationResult {
    pub path: String,
    pub mode: GenerationMode,
    pub snapshot_digest: String,
    pub candidate_digest: String,
    pub clean: bool,
    pub drift: Vec<GenerationDriftFact>,
    pub resulting_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportResult {
    pub workspace: WorkspaceProvenanceKey,
    pub project_path: String,
    pub packet_digest: String,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    pub document_count: u32,
    pub retired_allocation_count: u32,
}

fn deserialize_public_cursor<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = u64::deserialize(deserializer)?;
    if value > i64::MAX as u64 {
        return Err(serde::de::Error::custom(
            "workspace cursor exceeds the public integer bound",
        ));
    }
    Ok(value)
}

fn deserialize_optional_public_cursor<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_public_cursor(deserializer).map(Some)
}

fn deserialize_public_positive<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = deserialize_public_cursor(deserializer)?;
    if value == 0 {
        return Err(serde::de::Error::custom(
            "positive issue value must be at least one",
        ));
    }
    Ok(value)
}

fn deserialize_issue_limit<'de, D>(deserializer: D) -> Result<u16, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = u16::deserialize(deserializer)?;
    if !(1..=128).contains(&value) {
        return Err(serde::de::Error::custom(
            "issue page limit must be between 1 and 128",
        ));
    }
    Ok(value)
}

fn deserialize_required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PurgePreview {
    pub workspace: String,
    pub incarnation: String,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub cursor: u64,
    pub project_paths: Vec<String>,
    pub confirmation: String,
    pub purged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DashboardOpenResult {
    pub dashboard: DashboardInfo,
    pub project_path: Option<String>,
}
