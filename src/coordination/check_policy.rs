use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::sha256;

use super::{
    domain::{
        CargoOperation, ContentDigest, CoordinationRole, GeneratedPlansMode, GitIntegrityOperation,
        GitObjectId, RepositoryRelativePath,
    },
    path::{EntityKind, HierarchyPath},
    workflow::{VerificationProfileId, active_workflow},
};

pub(super) const CHECK_POLICY_PATH: &str = ".pisct/checks.json";
const MAX_CHECKS: usize = 128;
const MAX_CHECK_ID_BYTES: usize = 64;
const MAX_ARGUMENTS: usize = 64;
const MAX_ARGUMENT_BYTES: usize = 512;
const MAX_LINT_LEVELS: usize = 128;
const MAX_LINT_NAME_BYTES: usize = 128;
const MIN_TIMEOUT_MS: u64 = 100;
const MAX_TIMEOUT_MS: u64 = 30 * 60 * 1_000;
const MIN_OUTPUT_BYTES: u64 = 256;
const MAX_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum CheckPolicyError {
    Join(tokio::task::JoinError),
    Open(String),
    Missing,
    NotBlob,
    InvalidUtf8,
    Parse(serde_json::Error),
    Invalid(&'static str),
    DuplicateId(String),
    Model(super::domain::ModelError),
}

impl fmt::Display for CheckPolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Join(error) => write!(formatter, "check-policy Git read failed: {error}"),
            Self::Open(error) => write!(formatter, "check-policy Git read failed: {error}"),
            Self::Missing => write!(
                formatter,
                "accepted Git tree is missing the regular UTF-8 blob '{CHECK_POLICY_PATH}'"
            ),
            Self::NotBlob => write!(
                formatter,
                "accepted Git tree entry '{CHECK_POLICY_PATH}' is not a regular blob"
            ),
            Self::InvalidUtf8 => formatter.write_str("check policy is not valid UTF-8"),
            Self::Parse(error) => write!(formatter, "check policy schema is invalid: {error}"),
            Self::Invalid(field) => write!(formatter, "check policy {field} is invalid"),
            Self::DuplicateId(id) => write!(formatter, "check policy ID '{id}' is duplicated"),
            Self::Model(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for CheckPolicyError {}

impl From<super::domain::ModelError> for CheckPolicyError {
    fn from(error: super::domain::ModelError) -> Self {
        Self::Model(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckPolicy {
    schema: u32,
    checks: Vec<CheckDefinition>,
}

impl CheckPolicy {
    pub fn parse(bytes: &[u8]) -> Result<Self, CheckPolicyError> {
        std::str::from_utf8(bytes).map_err(|_| CheckPolicyError::InvalidUtf8)?;
        let policy: Self = serde_json::from_slice(bytes).map_err(CheckPolicyError::Parse)?;
        policy.validate()?;
        Ok(policy)
    }

    fn validate(&self) -> Result<(), CheckPolicyError> {
        if self.schema != 2 {
            return Err(CheckPolicyError::Invalid("schema version"));
        }
        if self.checks.is_empty() || self.checks.len() > MAX_CHECKS {
            return Err(CheckPolicyError::Invalid("check count"));
        }
        let mut ids = BTreeSet::new();
        for check in &self.checks {
            check.validate()?;
            if !ids.insert(check.id.clone()) {
                return Err(CheckPolicyError::DuplicateId(check.id.clone()));
            }
        }
        Ok(())
    }

    pub(super) fn canonical_bytes(&self) -> Result<Vec<u8>, CheckPolicyError> {
        serde_json::to_vec(self).map_err(CheckPolicyError::Parse)
    }

    #[cfg(test)]
    pub(super) fn checks(&self) -> &[CheckDefinition] {
        &self.checks
    }

    pub(super) fn applicable(
        &self,
        role: CoordinationRole,
        stage: super::domain::LifecycleStage,
        target_kind: EntityKind,
    ) -> Result<Vec<&CheckDefinition>, CheckPolicyError> {
        let workflow =
            active_workflow().map_err(|_| CheckPolicyError::Invalid("workflow definition"))?;
        let profile = workflow
            .action_verification_profile(stage, target_kind)
            .map_err(|_| CheckPolicyError::Invalid("workflow profile"))?;
        Ok(self.applicable_profile(role, profile))
    }

    pub(super) fn applicable_profile(
        &self,
        role: CoordinationRole,
        profile: VerificationProfileId,
    ) -> Vec<&CheckDefinition> {
        let mut selected = self
            .checks
            .iter()
            .filter(|check| {
                check.roles.contains(&role)
                    && check
                        .profiles
                        .iter()
                        .any(|candidate| candidate == profile.as_str())
            })
            .collect::<Vec<_>>();
        selected.sort_by(|left, right| left.id.as_bytes().cmp(right.id.as_bytes()));
        selected
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AcceptedCheckPolicy {
    blob_id: GitObjectId,
    digest: ContentDigest,
    policy: CheckPolicy,
}

impl AcceptedCheckPolicy {
    pub(super) const fn blob_id(&self) -> &GitObjectId {
        &self.blob_id
    }

    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }

    pub(super) const fn policy(&self) -> &CheckPolicy {
        &self.policy
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckDefinition {
    id: String,
    provider: CheckProvider,
    roles: Vec<CoordinationRole>,
    profiles: Vec<String>,
    disposition: CheckDisposition,
    working_directory: WorkingDirectory,
    timeout_ms: u64,
    output_limit_bytes: u64,
}

impl CheckDefinition {
    fn validate(&self) -> Result<(), CheckPolicyError> {
        if self.id.is_empty()
            || self.id.len() > MAX_CHECK_ID_BYTES
            || !self.id.bytes().enumerate().all(|(index, byte)| {
                if index == 0 {
                    byte.is_ascii_lowercase()
                } else {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_' | b'.')
                }
            })
        {
            return Err(CheckPolicyError::Invalid("check ID"));
        }
        if self.roles.is_empty()
            || self.profiles.is_empty()
            || !all_unique(&self.roles)
            || !all_unique_refs(&self.profiles)
        {
            return Err(CheckPolicyError::Invalid("role/profile applicability"));
        }
        let workflow =
            active_workflow().map_err(|_| CheckPolicyError::Invalid("workflow definition"))?;
        if self.profiles.iter().any(|profile| {
            workflow
                .executable_verification_profile_named(profile)
                .is_none()
        }) {
            return Err(CheckPolicyError::Invalid("verification profile"));
        }
        if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&self.timeout_ms) {
            return Err(CheckPolicyError::Invalid("timeout"));
        }
        if !(MIN_OUTPUT_BYTES..=MAX_OUTPUT_BYTES).contains(&self.output_limit_bytes) {
            return Err(CheckPolicyError::Invalid("output limit"));
        }
        self.provider.validate()?;
        self.provider.validate_disposition(self.disposition)?;
        self.working_directory.validate()
    }

    pub(super) fn id(&self) -> &str {
        &self.id
    }

    pub(super) const fn provider(&self) -> &CheckProvider {
        &self.provider
    }

    pub(super) const fn disposition(&self) -> CheckDisposition {
        self.disposition
    }

    pub(super) const fn working_directory(&self) -> &WorkingDirectory {
        &self.working_directory
    }

    pub(super) const fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    pub(super) const fn output_limit_bytes(&self) -> u64 {
        self.output_limit_bytes
    }

    #[cfg(test)]
    pub(super) fn profiles(&self) -> &[String] {
        &self.profiles
    }
}

fn all_unique<T: Ord + Copy>(values: &[T]) -> bool {
    values.iter().copied().collect::<BTreeSet<_>>().len() == values.len()
}

fn all_unique_refs(values: &[String]) -> bool {
    values.iter().collect::<BTreeSet<_>>().len() == values.len()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CheckDisposition {
    Required,
    Advisory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum WorkingDirectory {
    RepositoryRoot,
    Relative { path: RepositoryRelativePath },
}

impl WorkingDirectory {
    fn validate(&self) -> Result<(), CheckPolicyError> {
        if let Self::Relative { path } = self
            && path.as_str() == CHECK_POLICY_PATH
        {
            return Err(CheckPolicyError::Invalid("working directory"));
        }
        Ok(())
    }

    pub(super) fn resolve(&self, root: &Path) -> Result<PathBuf, CheckPolicyError> {
        let resolved = match self {
            Self::RepositoryRoot => root.to_path_buf(),
            Self::Relative { path } => root.join(path.as_str()),
        };
        if !root.is_absolute() || !resolved.starts_with(root) {
            return Err(CheckPolicyError::Invalid("working directory"));
        }
        Ok(resolved)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum CargoTargetSelector {
    AllTargets,
    Library,
    Binary { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CargoProfile {
    Dev,
    Release,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum LintLevel {
    Allow,
    Warn,
    Deny,
    Forbid,
}

impl LintLevel {
    pub(super) const fn flag(self) -> &'static str {
        match self {
            Self::Allow => "-A",
            Self::Warn => "-W",
            Self::Deny => "-D",
            Self::Forbid => "-F",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ClippyLintLevel {
    lint: String,
    level: LintLevel,
}

impl ClippyLintLevel {
    fn validate(&self) -> Result<(), CheckPolicyError> {
        if !valid_lint_name(&self.lint) {
            return Err(CheckPolicyError::Invalid("Clippy lint name"));
        }
        Ok(())
    }

    pub(super) fn lint(&self) -> &str {
        &self.lint
    }

    pub(super) const fn level(&self) -> LintLevel {
        self.level
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum CheckProvider {
    Cargo {
        operation: CargoOperation,
        target: CargoTargetSelector,
        profile: CargoProfile,
        offline: bool,
        locked: bool,
        deny_warnings: bool,
        forbid_unsafe: bool,
        lint_levels: Vec<ClippyLintLevel>,
    },
    Rustfmt {
        check: bool,
    },
    RepositoryTask {
        executable: RepositoryRelativePath,
        arguments: Vec<String>,
    },
    GeneratedPlans {
        project: HierarchyPath,
        mode: GeneratedPlansMode,
    },
    GitIntegrity {
        operation: GitIntegrityOperation,
    },
}

impl CheckProvider {
    pub(super) const fn name(&self) -> &'static str {
        match self {
            Self::Cargo { .. } => "cargo",
            Self::Rustfmt { .. } => "rustfmt",
            Self::RepositoryTask { .. } => "repository_task",
            Self::GeneratedPlans { .. } => "generated_plans",
            Self::GitIntegrity { .. } => "git_integrity",
        }
    }

    fn validate(&self) -> Result<(), CheckPolicyError> {
        match self {
            Self::Cargo {
                operation,
                target,
                deny_warnings,
                forbid_unsafe,
                lint_levels,
                ..
            } => {
                if let CargoTargetSelector::Binary { name } = target
                    && !valid_binary_name(name)
                {
                    return Err(CheckPolicyError::Invalid("Cargo binary target"));
                }
                if (*deny_warnings || *forbid_unsafe || !lint_levels.is_empty())
                    && *operation != CargoOperation::Clippy
                {
                    return Err(CheckPolicyError::Invalid("Cargo lint flags"));
                }
                if lint_levels.len() > MAX_LINT_LEVELS {
                    return Err(CheckPolicyError::Invalid("Clippy lint-level count"));
                }
                let mut lint_names = BTreeSet::new();
                for lint_level in lint_levels {
                    lint_level.validate()?;
                    if !lint_names.insert(lint_level.lint.as_str()) {
                        return Err(CheckPolicyError::Invalid("duplicate Clippy lint level"));
                    }
                }
                if (*deny_warnings && lint_names.contains("warnings"))
                    || (*forbid_unsafe && lint_names.contains("unsafe-code"))
                {
                    return Err(CheckPolicyError::Invalid("conflicting Cargo lint flags"));
                }
            }
            Self::Rustfmt { check, .. } => {
                if !check {
                    return Err(CheckPolicyError::Invalid("rustfmt check mode"));
                }
            }
            Self::RepositoryTask {
                executable,
                arguments,
            } => {
                if executable.as_str().starts_with('-')
                    || arguments.len() > MAX_ARGUMENTS
                    || arguments.iter().any(|argument| {
                        argument.len() > MAX_ARGUMENT_BYTES
                            || argument.contains('\0')
                            || argument.chars().any(char::is_control)
                    })
                {
                    return Err(CheckPolicyError::Invalid("repository task arguments"));
                }
            }
            Self::GeneratedPlans { project, .. } => {
                if project.kind() != super::path::EntityKind::Project {
                    return Err(CheckPolicyError::Invalid("generated-plans project"));
                }
            }
            Self::GitIntegrity { .. } => {}
        }
        Ok(())
    }

    fn validate_disposition(&self, disposition: CheckDisposition) -> Result<(), CheckPolicyError> {
        let Self::Cargo {
            deny_warnings,
            forbid_unsafe,
            lint_levels,
            ..
        } = self
        else {
            return Ok(());
        };
        match disposition {
            CheckDisposition::Required => {
                if lint_levels
                    .iter()
                    .any(|setting| matches!(setting.level, LintLevel::Allow | LintLevel::Warn))
                {
                    return Err(CheckPolicyError::Invalid(
                        "Required Clippy lint-level weakening",
                    ));
                }
            }
            CheckDisposition::Advisory => {
                if *deny_warnings
                    || *forbid_unsafe
                    || lint_levels
                        .iter()
                        .any(|setting| matches!(setting.level, LintLevel::Deny | LintLevel::Forbid))
                {
                    return Err(CheckPolicyError::Invalid(
                        "Advisory Clippy lint-level escalation",
                    ));
                }
            }
        }
        Ok(())
    }
}

fn valid_binary_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn valid_lint_name(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_LINT_NAME_BYTES {
        return false;
    }
    let mut segments = value.split("::");
    let Some(first) = segments.next() else {
        return false;
    };
    valid_lint_segment(first)
        && segments.next().is_none_or(valid_lint_segment)
        && segments.next().is_none()
}

fn valid_lint_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.bytes().enumerate().all(|(index, byte)| {
            if index == 0 {
                byte.is_ascii_lowercase()
            } else {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
            }
        })
}

pub(super) async fn load_accepted_policy(
    worktree_root: impl AsRef<Path>,
    commit: GitObjectId,
) -> Result<AcceptedCheckPolicy, CheckPolicyError> {
    let worktree_root = worktree_root.as_ref().to_path_buf();
    tokio::task::spawn_blocking(move || load_accepted_policy_blocking(&worktree_root, &commit))
        .await
        .map_err(CheckPolicyError::Join)?
}

fn load_accepted_policy_blocking(
    worktree_root: &Path,
    commit: &GitObjectId,
) -> Result<AcceptedCheckPolicy, CheckPolicyError> {
    let repository = gix::open_opts(
        worktree_root,
        gix::open::Options::isolated()
            .strict_config(true)
            .bail_if_untrusted(true),
    )
    .map_err(|error| CheckPolicyError::Open(error.to_string()))?;
    let commit_id = repository
        .rev_parse_single(commit.as_str())
        .map_err(|error| CheckPolicyError::Open(error.to_string()))?;
    let commit = commit_id
        .object()
        .map_err(|error| CheckPolicyError::Open(error.to_string()))?
        .try_into_commit()
        .map_err(|error| CheckPolicyError::Open(error.to_string()))?;
    let tree = commit
        .tree()
        .map_err(|error| CheckPolicyError::Open(error.to_string()))?;
    let entry = tree
        .lookup_entry_by_path(CHECK_POLICY_PATH)
        .map_err(|error| CheckPolicyError::Open(error.to_string()))?
        .ok_or(CheckPolicyError::Missing)?;
    if !entry.mode().is_blob() {
        return Err(CheckPolicyError::NotBlob);
    }
    let blob_id =
        GitObjectId::parse(entry.object_id().to_string()).map_err(CheckPolicyError::Model)?;
    let blob = entry
        .object()
        .map_err(|error| CheckPolicyError::Open(error.to_string()))?
        .try_into_blob()
        .map_err(|_| CheckPolicyError::NotBlob)?;
    let policy = CheckPolicy::parse(&blob.data)?;
    let canonical = policy.canonical_bytes()?;
    let digest =
        ContentDigest::parse(sha256::digest_hex(&canonical)).map_err(CheckPolicyError::Model)?;
    Ok(AcceptedCheckPolicy {
        blob_id,
        digest,
        policy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema_two_policy(profile: &str) -> Vec<u8> {
        format!(
            r#"{{
              "schema": 2,
              "checks": [{{
                "id": "fixture-check",
                "provider": {{
                  "kind": "git_integrity",
                  "operation": "object_connectivity"
                }},
                "roles": ["worker"],
                "profiles": ["{profile}"],
                "disposition": "required",
                "working_directory": {{"kind": "repository_root"}},
                "timeout_ms": 1000,
                "output_limit_bytes": 1024
              }}]
            }}"#
        )
        .into_bytes()
    }

    #[test]
    fn schema_two_check_policy_accepts_declared_profiles() {
        let policy = CheckPolicy::parse(&schema_two_policy("task_focused"))
            .expect("schema 2 declared verification profile");
        assert_eq!(policy.checks()[0].profiles(), ["task_focused"]);
    }

    #[test]
    fn schema_two_check_policy_rejects_unknown_profile() {
        assert!(matches!(
            CheckPolicy::parse(&schema_two_policy("missing_profile")),
            Err(CheckPolicyError::Invalid("verification profile"))
        ));
    }

    #[test]
    fn schema_two_check_policy_rejects_none_profile() {
        assert!(matches!(
            CheckPolicy::parse(&schema_two_policy("none")),
            Err(CheckPolicyError::Invalid("verification profile"))
        ));
    }

    #[test]
    fn cycle_publication_selects_cycle_profile_checks() {
        let policy = CheckPolicy::parse(
            br#"{
              "schema": 2,
              "checks": [
                {
                  "id": "cycle-check",
                  "provider": {
                    "kind": "git_integrity",
                    "operation": "object_connectivity"
                  },
                  "roles": ["coordinator"],
                  "profiles": ["cycle_unit"],
                  "disposition": "required",
                  "working_directory": {"kind": "repository_root"},
                  "timeout_ms": 1000,
                  "output_limit_bytes": 1024
                },
                {
                  "id": "project-check",
                  "provider": {
                    "kind": "git_integrity",
                    "operation": "object_connectivity"
                  },
                  "roles": ["coordinator"],
                  "profiles": ["project_finalization"],
                  "disposition": "required",
                  "working_directory": {"kind": "repository_root"},
                  "timeout_ms": 1000,
                  "output_limit_bytes": 1024
                }
              ]
            }"#,
        )
        .expect("publication profile policy");

        let selected = policy
            .applicable(
                CoordinationRole::Coordinator,
                super::super::domain::LifecycleStage::AuthorizedPublication,
                super::super::path::EntityKind::Cycle,
            )
            .expect("cycle publication checks");
        assert_eq!(
            selected
                .into_iter()
                .map(CheckDefinition::id)
                .collect::<Vec<_>>(),
            ["cycle-check"]
        );
    }

    #[test]
    fn repository_check_policy_uses_schema_two_declared_profiles() {
        let policy = CheckPolicy::parse(include_bytes!("../../.pisct/checks.json"))
            .expect("repository schema 2 check policy");
        assert!(
            policy
                .checks()
                .iter()
                .all(|check| { check.profiles().iter().all(|profile| profile != "none") })
        );
    }

    #[test]
    fn repository_policy_reserves_all_targets_for_initiative_full() {
        let policy = CheckPolicy::parse(include_bytes!("../../.pisct/checks.json"))
            .expect("repository check policy");
        let workflow = active_workflow().expect("active workflow");
        let profile_names = ["task_focused", "cycle_unit", "initiative_full"];
        let roles = [
            CoordinationRole::Worker,
            CoordinationRole::Reviewer,
            CoordinationRole::Coordinator,
        ];

        for role in roles {
            let all_targets_selection = profile_names.map(|profile_name| {
                let profile = workflow
                    .executable_verification_profile_named(profile_name)
                    .expect("executable verification profile");
                policy
                    .applicable_profile(role, profile)
                    .iter()
                    .any(|check| check.id() == "rust-test-all-targets")
            });
            assert_eq!(
                all_targets_selection,
                [false, false, true],
                "all-targets applicability for {role:?}"
            );
        }

        let selected_for_reviewer = |profile_name| {
            let profile = workflow
                .executable_verification_profile_named(profile_name)
                .expect("executable verification profile");
            policy.applicable_profile(CoordinationRole::Reviewer, profile)
        };
        for profile_name in profile_names {
            let selected = selected_for_reviewer(profile_name);
            for preserved_check in ["rust-format", "rust-clippy-required", "git-integrity"] {
                assert!(
                    selected.iter().any(|check| check.id() == preserved_check),
                    "{profile_name} omitted preserved check {preserved_check}"
                );
            }
        }

        let initiative = selected_for_reviewer("initiative_full");
        let all_targets = initiative
            .iter()
            .find(|check| check.id() == "rust-test-all-targets")
            .expect("initiative full all-targets check");
        assert_eq!(
            all_targets.provider(),
            &CheckProvider::Cargo {
                operation: CargoOperation::Test,
                target: CargoTargetSelector::AllTargets,
                profile: CargoProfile::Dev,
                offline: true,
                locked: true,
                deny_warnings: false,
                forbid_unsafe: false,
                lint_levels: Vec::new(),
            }
        );
        assert_eq!(all_targets.disposition(), CheckDisposition::Required);
        assert_eq!(
            all_targets.working_directory(),
            &WorkingDirectory::RepositoryRoot
        );
        assert_eq!(all_targets.timeout_ms(), 600_000);
        assert_eq!(all_targets.output_limit_bytes(), 1_048_576);
    }
}
