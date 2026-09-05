//! Optional transport-schema support shared by authoritative DTO modules.
//!
//! Core-owned DTOs derive schemas on their real fields or delegate to their
//! existing constructor-backed Serde wire beside that wire. Only the external
//! `pisct-git` value graph needs the small shape adapters below.

#![allow(dead_code)]

use schemars::JsonSchema;

macro_rules! impl_json_schema_via_wire {
    ($actual:ty, $wire:ty, $name:literal) => {
        impl schemars::JsonSchema for $actual {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                $name.into()
            }

            fn schema_id() -> std::borrow::Cow<'static, str> {
                concat!(module_path!(), "::", $name).into()
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                <$wire>::json_schema(generator)
            }
        }
    };
}

pub(crate) use impl_json_schema_via_wire;

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum ObjectFormatSchema {
    Sha1,
    Sha256,
}

#[derive(JsonSchema)]
#[schemars(transparent)]
pub(crate) struct ObjectIdSchema(
    #[schemars(regex(pattern = r"^(?:[0-9a-f]{40}|[0-9a-f]{64})$"))] pub(crate) String,
);

#[derive(JsonSchema)]
#[schemars(transparent)]
pub(crate) struct ReferenceNameSchema(#[schemars(regex(pattern = r"^refs/.+$"))] pub(crate) String);

#[derive(JsonSchema)]
#[schemars(transparent)]
pub(crate) struct RepoPathSchema(#[schemars(length(min = 1))] pub(crate) String);

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct ChangeScopeSchema {
    pub(crate) kind: ChangeScopeKindSchema,
    pub(crate) selectors: Vec<PathSelectorSchema>,
}

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum ChangeScopeKindSchema {
    EntireRepository,
    Paths,
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct PathSelectorSchema {
    pub(crate) kind: PathSelectorKindSchema,
    pub(crate) path: RepoPathSchema,
}

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum PathSelectorKindSchema {
    Subtree,
    Exact,
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct CommitEvidenceSchema {
    pub(crate) object: ObjectIdSchema,
    pub(crate) tree: ObjectIdSchema,
    pub(crate) parents: Vec<ObjectIdSchema>,
    #[schemars(regex(pattern = r"^[^\r\n]*$"))]
    pub(crate) subject: String,
    pub(crate) parent_diffs: Vec<ParentDiffSchema>,
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct ParentDiffSchema {
    pub(crate) parent: Option<ObjectIdSchema>,
    pub(crate) changes: Vec<PathChangeSchema>,
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct PathChangeSchema {
    pub(crate) kind: PathChangeKindSchema,
    pub(crate) path: RepoPathSchema,
    pub(crate) before: Option<TreeEntryStateSchema>,
    pub(crate) after: Option<TreeEntryStateSchema>,
}

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum PathChangeKindSchema {
    Added,
    Modified,
    Deleted,
    TypeChanged,
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct TreeEntryStateSchema {
    pub(crate) mode: TreeEntryModeSchema,
    pub(crate) object: ObjectIdSchema,
}

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum TreeEntryModeSchema {
    Regular,
    Executable,
    Symlink,
    Gitlink,
}

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum BlobModeSchema {
    Regular,
    Executable,
    Symlink,
}

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum BlobRequirementSchema {
    Any,
    Regular,
    Executable,
    Symlink,
}

#[derive(JsonSchema)]
#[schemars(rename_all = "snake_case")]
pub(crate) enum SymlinkPolicySchema {
    Reject,
    AllowInternal,
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct FileReferenceObservationSchema {
    pub(crate) requested: RepoPathSchema,
    pub(crate) resolved: RepoPathSchema,
    pub(crate) followed_symlink: bool,
    pub(crate) bytes: u64,
}
