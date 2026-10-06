//! Git diff analysis for LOC changes between commits and working directory.
//!
//! This module provides functionality to compute LOC differences between:
//! - Two git commits via a revspec string (using [`diff_revspec`]) — accepts
//!   a single revspec like `<rev>`, `<a>..<b>`, or `<a>...<b>`.
//! - Working directory and HEAD or index (using [`diff_workdir`]).
//! - Every commit a revspec selects and its first parent (using
//!   [`diff_by_commit`]), one [`CommitDiffStats`] record per commit.
//!
//! All entry points return a [`DiffResult`], which downstream code lifts
//! into a [`crate::query::DiffQuerySet`] for sorting, truncation, and
//! threshold filtering. Threshold predicates on a diff query set evaluate
//! against the net change per row (added − removed).
//!
//! Added and deleted files count every classified source line. Modified files
//! classify both versions of the file, but only record lines that the textual
//! diff marks as changed. A package role change also records unchanged lines
//! whose classification moves between code and tests.
//!
//! ## Design Principle
//!
//! **Filtering (glob patterns, crate names) is done centrally using `FilterConfig`
//! and `WorkspaceInfo`, not re-implemented here.** This module:
//!
//! 1. Gets changed file paths from git
//! 2. Delegates to `FilterConfig::matches()` for glob filtering
//! 3. Uses `WorkspaceInfo::crate_for_path()` for crate mapping
//! 4. Applies crate filter via workspace's existing mechanisms

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use imara_diff::intern::InternedInput;
use imara_diff::{Algorithm, diff};
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::error::LocError;
use crate::query::options::{Aggregation, LineTypes};
use crate::source::filter::FilterConfig;
use crate::source::project::{AnalysisWarning, ProjectClassification};
use crate::source::workspace::WorkspaceInfo;

use super::backend::{BackendRegistry, FileAnalysis, LanguageName, LineClass};
use super::stats::Locs;

/// Lines of code diff (added vs removed).
///
/// Tracks additions and removals for each of the 6 line types.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocsDiff {
    /// Lines added
    pub added: Locs,
    /// Lines removed
    pub removed: Locs,
}

/// Exact signed subtraction across the complete unsigned count range.
///
/// The inherited function name remains, but neither operand is clamped:
/// `i128` represents every possible difference of two `u64` counts.
///
/// This is the one net-of-two-counts rule in the codebase, and it is public so
/// that every net a reader can see is computed by it. The [`LocsDiff`] `net_*`
/// accessors are its in-library callers; the CLI's diff view uses it directly
/// for the cells and the non-Rust summary, whose added/removed pairs arrive on
/// the query set as bare `u64`s rather than a `LocsDiff`.
pub fn sat_sub_u64(a: u64, b: u64) -> i128 {
    i128::from(a) - i128::from(b)
}

impl LocsDiff {
    /// Create a new empty diff.
    pub fn new() -> Self {
        Self::default()
    }

    /// Net change for code lines.
    pub fn net_code(&self) -> i128 {
        sat_sub_u64(self.added.code, self.removed.code)
    }

    /// Net change for test lines.
    pub fn net_tests(&self) -> i128 {
        sat_sub_u64(self.added.tests, self.removed.tests)
    }

    /// Net change for example lines.
    pub fn net_examples(&self) -> i128 {
        sat_sub_u64(self.added.examples, self.removed.examples)
    }

    /// Net change for doc comment lines.
    pub fn net_docs(&self) -> i128 {
        sat_sub_u64(self.added.docs, self.removed.docs)
    }

    /// Net change for regular comment lines.
    pub fn net_comments(&self) -> i128 {
        sat_sub_u64(self.added.comments, self.removed.comments)
    }

    /// Net change for blank lines.
    pub fn net_blanks(&self) -> i128 {
        sat_sub_u64(self.added.blanks, self.removed.blanks)
    }

    /// Net change for total lines.
    pub fn net_total(&self) -> i128 {
        sat_sub_u64(self.added.total(), self.removed.total())
    }

    /// Return a filtered copy with only the specified line types included.
    pub fn filter(&self, types: LineTypes) -> Self {
        Self {
            added: self.added.filter(types),
            removed: self.removed.filter(types),
        }
    }
}

impl std::ops::Add for LocsDiff {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            added: self.added + other.added,
            removed: self.removed + other.removed,
        }
    }
}

impl std::ops::AddAssign for LocsDiff {
    fn add_assign(&mut self, other: Self) {
        self.added += other.added;
        self.removed += other.removed;
    }
}

/// Diff statistics for a single file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiffStats {
    /// Backend that classified this change, including deleted source.
    pub language: LanguageName,
    /// Path to the file (relative to repo root).
    pub path: PathBuf,
    /// The type of change.
    pub change_type: FileChangeType,
    /// LOC diff for this file.
    pub diff: LocsDiff,
}

impl FileDiffStats {
    /// Return a filtered copy with only the specified line types included.
    pub fn filter(&self, types: LineTypes) -> Self {
        Self {
            language: self.language,
            path: self.path.clone(),
            change_type: self.change_type,
            diff: self.diff.filter(types),
        }
    }
}

/// Type of file change in the diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileChangeType {
    /// File was added.
    Added,
    /// File was deleted.
    Deleted,
    /// File was modified.
    Modified,
}

/// Diff statistics for a crate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrateDiffStats {
    /// Name of the crate.
    pub name: String,
    /// Root path of the crate.
    pub path: PathBuf,
    /// Aggregated LOC diff.
    pub diff: LocsDiff,
    /// Per-file diff (optional, for detailed output).
    pub files: Vec<FileDiffStats>,
}

impl CrateDiffStats {
    /// Create new crate diff stats.
    pub fn new(name: String, path: PathBuf) -> Self {
        Self {
            name,
            path,
            diff: LocsDiff::new(),
            files: Vec::new(),
        }
    }

    /// Add file diff to this crate.
    pub fn add_file(&mut self, file_diff: FileDiffStats) {
        self.diff += file_diff.diff;
        self.files.push(file_diff);
    }

    /// Return a filtered copy with only the specified line types included.
    pub fn filter(&self, types: LineTypes) -> Self {
        Self {
            name: self.name.clone(),
            path: self.path.clone(),
            diff: self.diff.filter(types),
            files: self.files.iter().map(|f| f.filter(types)).collect(),
        }
    }
}

/// Diff statistics for one selected commit, compared with its first parent.
///
/// Produced only by [`diff_by_commit`]. The identity fields are already in
/// the shape the canonical per-commit row label needs; callers join them as
/// `"<hash> <subject>"` and treat the result as plain data, never as markup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitDiffStats {
    /// Classified file changes retained for language partitioning.
    pub files: Vec<FileDiffStats>,
    /// First eight lowercase hexadecimal characters of the commit ID.
    pub hash: String,
    /// The commit subject: the message's first logical line with
    /// line-breaking whitespace normalized to spaces, `(no subject)` when
    /// the message has none. See [`commit_subject`].
    pub subject: String,
    /// LOC diff of this commit against its first parent (the empty tree for
    /// a root commit). Zero for empty commits and commits whose changes the
    /// active filters skip — such commits still get a record.
    pub diff: LocsDiff,
}

impl CommitDiffStats {
    /// Return a filtered copy with only the specified line types included.
    pub fn filter(&self, types: LineTypes) -> Self {
        Self {
            files: self.files.iter().map(|file| file.filter(types)).collect(),
            hash: self.hash.clone(),
            subject: self.subject.clone(),
            diff: self.diff.filter(types),
        }
    }
}

/// Result of a diff operation between two commits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffResult {
    /// Root path of the repository analyzed.
    pub root: PathBuf,
    /// Base commit (from).
    pub from_commit: String,
    /// Target commit (to).
    pub to_commit: String,
    /// Total diff across all files.
    ///
    /// For [`diff_by_commit`] this is the sum of every per-commit diff —
    /// commit *churn*, not the endpoint tree difference: a line added in one
    /// selected commit and removed in another counts on both sides, and a
    /// merge commit's first-parent comparison can repeat changes its merged
    /// branch's commits also report.
    pub total: LocsDiff,
    /// Total number of analyzed source files changed. For [`diff_by_commit`],
    /// the number of *distinct* analyzed files the selected commits touch.
    pub file_count: usize,
    /// Per-crate diff breakdown.
    pub crates: Vec<CrateDiffStats>,
    /// Per-file diff (optional, for detailed output).
    pub files: Vec<FileDiffStats>,
    /// Per-commit diff breakdown, in topological descending-date order.
    /// Populated only by [`diff_by_commit`]; empty for every other entry point.
    #[serde(default)]
    pub commits: Vec<CommitDiffStats>,
    /// Lines added in files skipped by the active language selection.
    #[serde(default)]
    pub non_rust_added: u64,
    /// Lines removed in files skipped by the active language selection.
    #[serde(default)]
    pub non_rust_removed: u64,
    /// Include/exclude globs, as written, that matched none of the changed
    /// files this diff considered. Empty when every glob found something.
    #[serde(default)]
    pub unmatched_globs: Vec<String>,
    /// Explicit Cargo classification and membership fallback warnings.
    #[serde(default)]
    pub warnings: Vec<AnalysisWarning>,
}

impl DiffResult {
    /// Partition retained file changes by their original backend identity.
    /// Collect endpoint diffs with `ByFile`; history retains each commit's
    /// classified changes. No repository or source is read by this operation.
    pub fn split_by_language(&self) -> std::collections::BTreeMap<LanguageName, Self> {
        let mut results = std::collections::BTreeMap::new();
        for file in self
            .files
            .iter()
            .chain(self.commits.iter().flat_map(|c| &c.files))
        {
            let result = results.entry(file.language).or_insert_with(|| Self {
                root: self.root.clone(),
                from_commit: self.from_commit.clone(),
                to_commit: self.to_commit.clone(),
                total: LocsDiff::new(),
                file_count: 0,
                crates: vec![],
                files: vec![],
                commits: vec![],
                non_rust_added: 0,
                non_rust_removed: 0,
                unmatched_globs: vec![],
                warnings: vec![],
            });
            result.total += file.diff;
            result.files.push(file.clone());
        }
        for (&language, result) in &mut results {
            result.file_count = result
                .files
                .iter()
                .map(|f| &f.path)
                .collect::<std::collections::HashSet<_>>()
                .len();
            for owner in &self.crates {
                let mut part = CrateDiffStats::new(owner.name.clone(), owner.path.clone());
                for file in owner.files.iter().filter(|f| f.language == language) {
                    part.add_file(file.clone());
                }
                if !part.files.is_empty() {
                    result.crates.push(part);
                }
            }
            for commit in &self.commits {
                let files: Vec<_> = commit
                    .files
                    .iter()
                    .filter(|f| f.language == language)
                    .cloned()
                    .collect();
                let diff = files
                    .iter()
                    .fold(LocsDiff::new(), |sum, file| sum + file.diff);
                result.commits.push(CommitDiffStats {
                    hash: commit.hash.clone(),
                    subject: commit.subject.clone(),
                    diff,
                    files,
                });
            }
        }
        results
    }

    /// Return a filtered copy with only the specified line types included.
    pub fn filter(&self, types: LineTypes) -> Self {
        Self {
            root: self.root.clone(),
            from_commit: self.from_commit.clone(),
            to_commit: self.to_commit.clone(),
            total: self.total.filter(types),
            file_count: self.file_count,
            crates: self.crates.iter().map(|c| c.filter(types)).collect(),
            files: self.files.iter().map(|f| f.filter(types)).collect(),
            commits: self.commits.iter().map(|c| c.filter(types)).collect(),
            non_rust_added: self.non_rust_added,
            non_rust_removed: self.non_rust_removed,
            unmatched_globs: self.unmatched_globs.clone(),
            warnings: self.warnings.clone(),
        }
    }
}

/// Options for diff computation.
#[derive(Debug, Clone)]
pub struct DiffOptions {
    /// Crate names to include (empty = all crates).
    pub crate_filter: Vec<String>,
    /// File filter configuration.
    pub file_filter: FilterConfig,
    /// Aggregation level for results.
    pub aggregation: Aggregation,
    /// Which line types to include in results.
    pub line_types: LineTypes,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            crate_filter: Vec::new(),
            file_filter: FilterConfig::new(),
            aggregation: Aggregation::Total,
            line_types: LineTypes::default(),
        }
    }
}

impl DiffOptions {
    /// Create new default options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Filter to specific crates.
    pub fn crates(mut self, names: Vec<String>) -> Self {
        self.crate_filter = names;
        self
    }

    /// Set file filter.
    pub fn filter(mut self, config: FilterConfig) -> Self {
        self.file_filter = config;
        self
    }

    /// Set aggregation level.
    pub fn aggregation(mut self, level: Aggregation) -> Self {
        self.aggregation = level;
        self
    }

    /// Set which line types to include.
    pub fn line_types(mut self, types: LineTypes) -> Self {
        self.line_types = types;
        self
    }
}

/// Mode for working directory diff.
///
/// Each mode names the snapshot the new side of the diff is read from, and
/// Rust files are classified against the Cargo project that same snapshot
/// forms — so a `mod` declaration staged but not written to disk, or written
/// to disk but not staged, moves lines between code and tests in exactly one
/// of the two modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WorkdirDiffMode {
    /// Compare HEAD with working directory (all uncommitted changes).
    /// This is equivalent to `git diff HEAD`.
    #[default]
    All,
    /// Compare HEAD with the staging area/index (staged changes only).
    /// This is equivalent to `git diff --cached` or `git diff --staged`.
    Staged,
}

/// Compute LOC diff for working directory changes.
///
/// The old side is read from HEAD and the new side from the snapshot `mode`
/// names. Both sides classify their Rust files against the Cargo project of
/// the snapshot they came from, so a file whose test-only status changes with
/// the diff is counted as code on one side and as tests on the other.
pub fn diff_workdir(
    repo_path: impl AsRef<Path>,
    mode: WorkdirDiffMode,
    options: DiffOptions,
) -> Result<DiffResult> {
    let repo_path = repo_path.as_ref();

    // Open the git repository
    let repo = gix::discover(repo_path)
        .map_err(|e| LocError::GitError(format!("Failed to discover git repository: {}", e)))?;

    let repo_root = repo
        .workdir()
        .ok_or_else(|| LocError::GitError("Repository has no work directory".to_string()))?
        .to_path_buf();

    // Get HEAD commit and its tree
    let head_commit = repo
        .head_commit()
        .map_err(|e| LocError::GitError(format!("Failed to get HEAD commit: {}", e)))?;

    let head_tree = head_commit
        .tree()
        .map_err(|e| LocError::GitError(format!("Failed to get HEAD tree: {}", e)))?;

    // Get the index
    let index = repo
        .index()
        .map_err(|e| LocError::GitError(format!("Failed to read index: {}", e)))?;

    let committed_project = classify_tree(&repo, &head_tree)?;
    let new_project = match mode {
        WorkdirDiffMode::All => ProjectClassification::load(&repo_root),
        WorkdirDiffMode::Staged => classify_index(&repo, &index)?,
    };

    let (changes, non_rust_added, non_rust_removed) = match mode {
        WorkdirDiffMode::Staged => collect_staged_changes(
            &repo,
            &head_tree,
            &index,
            &options.file_filter,
            &committed_project,
            &new_project,
        )?,
        WorkdirDiffMode::All => collect_workdir_changes(
            &repo,
            &head_tree,
            &repo_root,
            &options.file_filter,
            &committed_project,
            &new_project,
        )?,
    };

    let mut warnings = Vec::new();
    let workspace = discover_diff_workspace(&repo_root, &options, &mut warnings)?;

    add_project_warnings(&mut warnings, &committed_project, "HEAD");
    add_project_warnings(&mut warnings, &new_project, "new snapshot");

    // Apply crate filter if specified
    let filtered_workspace = workspace.as_ref().map(|ws| {
        if options.crate_filter.is_empty() {
            ws.clone()
        } else {
            let names: Vec<&str> = options.crate_filter.iter().map(|s| s.as_str()).collect();
            ws.filter_by_names(&names)
        }
    });

    // Process changes
    let mut total = LocsDiff::new();
    let mut file_count = 0;
    let mut files = Vec::new();
    let mut crate_stats: HashMap<String, CrateDiffStats> = HashMap::new();
    // Every changed file a backend can analyze — what the globs get judged
    // against, since a glob that matches none of them narrowed nothing.
    let mut candidates: Vec<PathBuf> = Vec::new();

    // Determine what to include based on aggregation level
    let include_files = matches!(
        options.aggregation,
        Aggregation::ByFile | Aggregation::ByModule
    );
    let include_crates = matches!(
        options.aggregation,
        Aggregation::ByCrate | Aggregation::ByModule | Aggregation::ByFile
    );

    for change in changes {
        let path = change.path.clone();

        // Collection already dropped the files no backend analyzes, so every
        // change reaching here is a candidate for the globs.
        candidates.push(path.clone());
        if let Some(old) = &change.old_path {
            candidates.push(old.clone());
        }

        // Apply glob filter
        if !options.file_filter.matches(&path)
            && !change
                .old_path
                .as_ref()
                .is_some_and(|old| options.file_filter.matches(old))
        {
            continue;
        }

        // Determine which crate this file belongs to
        let crate_info = filtered_workspace.as_ref().and_then(|ws| {
            ws.crate_for_path(&path).or_else(|| {
                change
                    .old_path
                    .as_ref()
                    .and_then(|old| ws.crate_for_path(old))
            })
        });

        // If crate filter is active and file doesn't belong to a filtered crate, skip
        if !options.crate_filter.is_empty() && crate_info.is_none() {
            continue;
        }

        // Compute file diff
        let file_diff = compute_workdir_file_diff(
            &change,
            &path,
            &committed_project,
            &new_project,
            &options.file_filter,
        )?;
        if change.old_content == change.new_content
            && file_diff.iter().all(|file| file.diff == LocsDiff::new())
        {
            continue;
        }

        let split_languages = renames_between_backends(change.old_path.as_deref(), &path);
        let mut counted = false;
        for file_diff in file_diff {
            let crate_info = if split_languages {
                filtered_workspace
                    .as_ref()
                    .and_then(|ws| ws.crate_for_path(&file_diff.path))
            } else {
                crate_info
            };
            if !options.crate_filter.is_empty() && crate_info.is_none() {
                continue;
            }
            total += file_diff.diff;
            counted = true;
            // Aggregate into crate stats if applicable
            if include_crates && let Some(crate_info) = crate_info {
                let crate_stats_entry =
                    crate_stats
                        .entry(crate_info.name.clone())
                        .or_insert_with(|| {
                            CrateDiffStats::new(crate_info.name.clone(), crate_info.root.clone())
                        });

                if include_files {
                    crate_stats_entry.add_file(file_diff.clone());
                } else {
                    crate_stats_entry.diff += file_diff.diff;
                }
            }

            // Collect file stats if requested
            if include_files {
                files.push(file_diff);
            }
        }
        file_count += usize::from(counted);
    }

    // Convert crate stats map to vec
    let crates: Vec<CrateDiffStats> = crate_stats.into_values().collect();

    // Build result and apply line type filter
    let (from_label, to_label) = match mode {
        WorkdirDiffMode::All => ("HEAD", "working tree"),
        WorkdirDiffMode::Staged => ("HEAD", "index"),
    };

    let result = DiffResult {
        root: repo_root,
        from_commit: from_label.to_string(),
        to_commit: to_label.to_string(),
        total,
        file_count,
        crates,
        files,
        commits: Vec::new(),
        warnings,
        non_rust_added,
        non_rust_removed,
        unmatched_globs: options
            .file_filter
            .unmatched_globs(candidates.iter().map(PathBuf::as_path)),
    };

    Ok(result.filter(options.line_types))
}

/// Internal representation of a working directory file change
#[derive(Clone)]
struct WorkdirFileChange {
    path: PathBuf,
    old_path: Option<PathBuf>,
    change_type: FileChangeType,
    old_content: Option<String>,
    new_content: Option<String>,
}

/// Pair pending renames before language, glob, or crate selection. The memory
/// object store lets gix compare working files without writing Git objects.
fn select_pending_changes(
    repo: &gix::Repository,
    changes: Vec<WorkdirFileChange>,
    filter: &FilterConfig,
) -> Result<(Vec<WorkdirFileChange>, u64, u64)> {
    let changes = pair_pending_renames(repo, changes)?;
    let mut selected = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for change in changes {
        let old_path = change.old_path.as_deref().unwrap_or(&change.path);
        if filter.supports(&change.path)
            || (change.old_content.is_some() && filter.supports(old_path))
        {
            selected.push(change);
        } else {
            let old = change.old_content.as_deref().map(count_lines).unwrap_or(0);
            let new = change.new_content.as_deref().map(count_lines).unwrap_or(0);
            added += new.saturating_sub(old);
            removed += old.saturating_sub(new);
        }
    }
    Ok((selected, added, removed))
}

#[derive(Clone)]
struct PendingRewrite {
    position: usize,
    id: gix::ObjectId,
    kind: gix::diff::rewrites::tracker::ChangeKind,
}

impl gix::diff::rewrites::tracker::Change for PendingRewrite {
    fn id(&self) -> &gix::hash::oid {
        &self.id
    }
    fn relation(&self) -> Option<gix::diff::tree::visit::Relation> {
        None
    }
    fn kind(&self) -> gix::diff::rewrites::tracker::ChangeKind {
        self.kind
    }
    fn entry_mode(&self) -> gix::objs::tree::EntryMode {
        gix::objs::tree::EntryKind::Blob.into()
    }
    fn id_and_entry_mode(&self) -> (&gix::hash::oid, gix::objs::tree::EntryMode) {
        (self.id(), self.entry_mode())
    }
}

struct PendingObjects<'a> {
    repo: &'a gix::Repository,
    blobs: HashMap<gix::ObjectId, &'a [u8]>,
}

impl gix::objs::Find for PendingObjects<'_> {
    fn try_find<'a>(
        &self,
        id: &gix::hash::oid,
        buffer: &'a mut Vec<u8>,
    ) -> std::result::Result<Option<gix::objs::Data<'a>>, gix::objs::find::Error> {
        if let Some(bytes) = self.blobs.get(id) {
            buffer.clear();
            buffer.extend_from_slice(bytes);
            Ok(Some(gix::objs::Data {
                kind: gix::objs::Kind::Blob,
                data: buffer,
            }))
        } else {
            gix::objs::Find::try_find(&self.repo.objects, id, buffer)
        }
    }
}

impl gix::objs::FindHeader for PendingObjects<'_> {
    fn try_header(
        &self,
        id: &gix::hash::oid,
    ) -> std::result::Result<Option<gix::objs::Header>, gix::objs::find::Error> {
        if let Some(bytes) = self.blobs.get(id) {
            Ok(Some(gix::objs::Header {
                kind: gix::objs::Kind::Blob,
                size: bytes.len() as u64,
            }))
        } else {
            gix::objs::FindHeader::try_header(&self.repo.objects, id)
        }
    }
}

fn pair_pending_renames(
    repo: &gix::Repository,
    changes: Vec<WorkdirFileChange>,
) -> Result<Vec<WorkdirFileChange>> {
    use gix::diff::rewrites::tracker::{ChangeKind, visit::SourceKind};
    let (configured, explicit) = gix::diff::new_rewrites(repo.config_snapshot().plumbing(), false)
        .map_err(|error| LocError::GitError(format!("Invalid rename configuration: {error}")))?;
    let Some(mut rewrites) = configured.or_else(|| (!explicit).then(gix::diff::Rewrites::default))
    else {
        return Ok(changes);
    };
    // Copies remain additions. Only deleted sources can reduce textual churn.
    rewrites.copies = None;
    let mut tracker = gix::diff::rewrites::Tracker::new(rewrites);
    let mut objects = PendingObjects {
        repo,
        blobs: HashMap::new(),
    };
    let mut output = Vec::new();
    for (position, change) in changes.iter().enumerate() {
        let (kind, content) = match change.change_type {
            FileChangeType::Added => (ChangeKind::Addition, change.new_content.as_deref()),
            FileChangeType::Deleted => (ChangeKind::Deletion, change.old_content.as_deref()),
            FileChangeType::Modified => {
                output.push(change.clone());
                continue;
            }
        };
        let bytes = content.unwrap_or_default().as_bytes();
        let id = gix::objs::compute_hash(repo.object_hash(), gix::objs::Kind::Blob, bytes)
            .map_err(|error| LocError::GitError(format!("Failed to hash pending blob: {error}")))?;
        objects.blobs.insert(id, bytes);
        let item = PendingRewrite { position, id, kind };
        if tracker
            .try_push_change(item, &gix::path::into_bstr(change.path.as_path()))
            .is_some()
        {
            output.push(change.clone());
        }
    }
    let mut cache = repo.diff_resource_cache_for_tree_diff().map_err(|error| {
        LocError::GitError(format!("Failed to prepare rename comparison: {error}"))
    })?;
    tracker
        .emit(
            |destination, source| {
                let mut change = changes[destination.change.position].clone();
                if let Some(source) = source
                    && source.kind == SourceKind::Rename
                {
                    let original = &changes[source.change.position];
                    change.old_path = Some(original.path.clone());
                    change.old_content = original.old_content.clone();
                    change.change_type = FileChangeType::Modified;
                }
                output.push(change);
                gix::diff::tree::visit::Action::Continue(())
            },
            &mut cache,
            &objects,
            |_| Ok::<(), std::io::Error>(()),
        )
        .map_err(|error| {
            LocError::GitError(format!("Failed to compare pending renames: {error}"))
        })?;
    Ok(output)
}

/// Collect staged changes (HEAD vs index)
fn collect_staged_changes(
    repo: &gix::Repository,
    head_tree: &gix::Tree<'_>,
    index: &gix::worktree::Index,
    filter: &FilterConfig,
    old_project: &ProjectClassification,
    new_project: &ProjectClassification,
) -> Result<(Vec<WorkdirFileChange>, u64, u64)> {
    use std::collections::HashSet;

    let mut changes = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    // Build a map of HEAD tree entries
    let mut head_entries: HashMap<PathBuf, gix::ObjectId> = HashMap::new();
    collect_tree_entries(repo, head_tree, PathBuf::new(), &mut head_entries)?;

    // Check each entry in the index against HEAD
    reject_unmerged_index(index)?;
    for entry in index.entries() {
        if !matches!(
            entry.mode,
            gix::index::entry::Mode::FILE | gix::index::entry::Mode::FILE_EXECUTABLE
        ) {
            continue;
        }
        let path = PathBuf::from(gix::path::from_bstr(entry.path(index)));

        seen_paths.insert(path.clone());
        let index_oid = entry.id;

        if let Some(&head_oid) = head_entries.get(&path) {
            if head_oid != index_oid || old_project.role_reclassifies(new_project, &path) {
                let old_content = read_blob(repo, head_oid)?;
                let new_content = read_blob(repo, index_oid)?;
                changes.push(WorkdirFileChange {
                    path,
                    old_path: None,
                    change_type: FileChangeType::Modified,
                    old_content: Some(old_content),
                    new_content: Some(new_content),
                });
            }
        } else {
            let new_content = read_blob(repo, index_oid)?;
            changes.push(WorkdirFileChange {
                path,
                old_path: None,
                change_type: FileChangeType::Added,
                old_content: None,
                new_content: Some(new_content),
            });
        }
    }

    // Check for deleted files
    for (path, head_oid) in head_entries {
        if !seen_paths.contains(&path) {
            let old_content = read_blob(repo, head_oid)?;
            changes.push(WorkdirFileChange {
                path,
                old_path: None,
                change_type: FileChangeType::Deleted,
                old_content: Some(old_content),
                new_content: None,
            });
        }
    }

    select_pending_changes(repo, changes, filter)
}

/// Collect all uncommitted changes (HEAD vs working directory)
fn collect_workdir_changes(
    repo: &gix::Repository,
    head_tree: &gix::Tree<'_>,
    repo_root: &Path,
    filter: &FilterConfig,
    old_project: &ProjectClassification,
    new_project: &ProjectClassification,
) -> Result<(Vec<WorkdirFileChange>, u64, u64)> {
    use std::collections::HashSet;

    let mut changes = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    // Build a map of HEAD tree entries
    let mut head_entries: HashMap<PathBuf, gix::ObjectId> = HashMap::new();
    collect_tree_entries(repo, head_tree, PathBuf::new(), &mut head_entries)?;

    // Get tracked files from index
    let index = repo
        .index()
        .map_err(|e| LocError::GitError(format!("Failed to read index: {}", e)))?;
    let tracked_paths: HashSet<PathBuf> = index
        .entries()
        .iter()
        .map(|e| PathBuf::from(gix::path::from_bstr(e.path(&index))))
        .collect();

    let worktree = repo
        .worktree()
        .ok_or_else(|| LocError::GitError("Repository has no work directory".to_string()))?;
    let mut excludes = worktree
        .excludes(None)
        .map_err(|error| LocError::GitError(format!("Failed to load Git ignore rules: {error}")))?;
    let tracked_directories: HashSet<PathBuf> = tracked_paths
        .iter()
        .chain(head_entries.keys())
        .flat_map(|path| path.ancestors().skip(1).map(Path::to_path_buf))
        .collect();
    let mut walker = walkdir::WalkDir::new(repo_root).into_iter();
    while let Some(entry) = walker.next() {
        let entry = entry.map_err(|error| {
            LocError::GitError(format!("Failed to traverse working tree: {error}"))
        })?;
        let abs_path = entry.path();
        let rel_path = abs_path
            .strip_prefix(repo_root)
            .map_err(|error| LocError::GitError(format!("Invalid working-tree path: {error}")))?
            .to_path_buf();
        if entry.file_type().is_dir() {
            if entry.depth() == 0 {
                continue;
            }
            let administrative =
                entry.file_name() == ".git" || abs_path.starts_with(repo.git_dir());
            let ignored = !tracked_directories.contains(&rel_path)
                && excludes
                    .at_path(&rel_path, Some(gix::index::entry::Mode::DIR))?
                    .is_excluded();
            if administrative || ignored {
                walker.skip_current_dir();
            }
            continue;
        }
        if !entry.file_type().is_file()
            || entry.file_name() == ".git"
            || abs_path.starts_with(repo.git_dir())
        {
            continue;
        }
        let tracked = tracked_paths.contains(&rel_path) || head_entries.contains_key(&rel_path);
        if !tracked && excludes.at_path(&rel_path, None)?.is_excluded() {
            continue;
        }
        seen_paths.insert(rel_path.clone());
        let workdir_content = if is_analyzed_source_path(abs_path, filter) {
            std::fs::read_to_string(abs_path).map_err(|source| LocError::FileRead {
                path: abs_path.to_path_buf(),
                source,
            })?
        } else {
            let bytes = std::fs::read(abs_path).map_err(|source| LocError::FileRead {
                path: abs_path.to_path_buf(),
                source,
            })?;
            String::from_utf8_lossy(&bytes).into_owned()
        };

        if let Some(&head_oid) = head_entries.get(&rel_path) {
            let head_content = read_blob(repo, head_oid)?;
            if head_content != workdir_content
                || old_project.role_reclassifies(new_project, &rel_path)
            {
                changes.push(WorkdirFileChange {
                    path: rel_path,
                    old_path: None,
                    change_type: FileChangeType::Modified,
                    old_content: Some(head_content),
                    new_content: Some(workdir_content),
                });
            }
        } else {
            changes.push(WorkdirFileChange {
                path: rel_path,
                old_path: None,
                change_type: FileChangeType::Added,
                old_content: None,
                new_content: Some(workdir_content),
            });
        }
    }

    // Check for deleted files
    for (path, head_oid) in head_entries {
        if !seen_paths.contains(&path) {
            let old_content = read_blob(repo, head_oid)?;
            changes.push(WorkdirFileChange {
                path,
                old_path: None,
                change_type: FileChangeType::Deleted,
                old_content: Some(old_content),
                new_content: None,
            });
        }
    }

    select_pending_changes(repo, changes, filter)
}

/// Recursively collect all blob entries from a tree
fn collect_tree_entries(
    repo: &gix::Repository,
    tree: &gix::Tree<'_>,
    prefix: PathBuf,
    entries: &mut HashMap<PathBuf, gix::ObjectId>,
) -> Result<()> {
    for entry in tree.iter() {
        let entry =
            entry.map_err(|e| LocError::GitError(format!("Failed to read tree entry: {}", e)))?;

        let name = gix::path::from_bstr(entry.filename());
        let path = prefix.join(name);

        if entry.mode().is_blob() {
            entries.insert(path, entry.oid().to_owned());
        } else if entry.mode().is_tree() {
            let subtree = repo
                .find_object(entry.oid())
                .map_err(|e| LocError::GitError(format!("Failed to find tree: {}", e)))?
                .try_into_tree()
                .map_err(|_| LocError::GitError("Object is not a tree".to_string()))?;
            collect_tree_entries(repo, &subtree, path, entries)?;
        }
    }
    Ok(())
}

/// Classify the complete immutable tree, propagating export/object failures.
fn classify_tree(repo: &gix::Repository, tree: &gix::Tree<'_>) -> Result<ProjectClassification> {
    let mut entries: HashMap<PathBuf, gix::ObjectId> = HashMap::new();
    collect_tree_entries(repo, tree, PathBuf::new(), &mut entries)?;
    classify_blobs(repo, &entries)
}

/// Classify the unconflicted index as a complete immutable snapshot.
fn classify_index(
    repo: &gix::Repository,
    index: &gix::worktree::Index,
) -> Result<ProjectClassification> {
    reject_unmerged_index(index)?;
    let entries: HashMap<PathBuf, gix::ObjectId> = index
        .entries()
        .iter()
        .filter(|entry| {
            matches!(
                entry.mode,
                gix::index::entry::Mode::FILE | gix::index::entry::Mode::FILE_EXECUTABLE
            )
        })
        .map(|entry| {
            (
                PathBuf::from(gix::path::from_bstr(entry.path(index))),
                entry.id,
            )
        })
        .collect();
    classify_blobs(repo, &entries)
}

fn classify_blobs(
    repo: &gix::Repository,
    entries: &HashMap<PathBuf, gix::ObjectId>,
) -> Result<ProjectClassification> {
    if !entries.contains_key(Path::new("Cargo.toml")) {
        return Ok(ProjectClassification::empty());
    }
    let export = tempfile::tempdir()?;
    let result = export_blobs(repo, entries, export.path())
        .map(|()| ProjectClassification::load(export.path()));
    export.close()?;
    result
}

fn reject_unmerged_index(index: &gix::worktree::Index) -> Result<()> {
    if let Some(entry) = index
        .entries()
        .iter()
        .find(|entry| entry.stage() != gix::index::entry::Stage::Unconflicted)
    {
        return Err(LocError::GitError(format!(
            "Cannot analyze an unmerged index; resolve staged conflicts first: {}",
            gix::path::from_bstr(entry.path(index)).display()
        )));
    }
    if index.is_sparse() {
        return Err(LocError::GitError(
            "Cannot analyze a sparse index; expand it before comparing staged changes".to_string(),
        ));
    }
    Ok(())
}

fn discover_diff_workspace(
    root: &Path,
    options: &DiffOptions,
    warnings: &mut Vec<AnalysisWarning>,
) -> Result<Option<WorkspaceInfo>> {
    match WorkspaceInfo::discover(root) {
        Ok(workspace) => {
            for name in &options.crate_filter {
                if !workspace.crates.iter().any(|member| member.name == *name) {
                    return Err(LocError::UnknownCrate(name.clone()));
                }
            }
            Ok(Some(workspace))
        }
        Err(error) if !options.crate_filter.is_empty() => Err(LocError::CargoMetadata(format!(
            "cannot resolve crate selection: {error}"
        ))),
        Err(LocError::CargoTomlNotFound(_)) => Ok(None),
        Err(error) => {
            warnings.push(AnalysisWarning {
                code: "cargo_membership_unavailable".to_string(),
                message: format!("Cargo membership unavailable; directory-only fallback: {error}"),
            });
            Ok(None)
        }
    }
}

fn add_project_warnings(
    warnings: &mut Vec<AnalysisWarning>,
    project: &ProjectClassification,
    context: &str,
) {
    for warning in project.warnings() {
        let warning = AnalysisWarning {
            code: warning.code.clone(),
            message: format!("{context}: {}", warning.message),
        };
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }
}

fn first_parent_tree<'repo>(
    repo: &'repo gix::Repository,
    parent: gix::ObjectId,
    child: &str,
) -> Result<gix::Tree<'repo>> {
    repo.find_object(parent)
        .map_err(|error| LocError::GitError(format!(
            "Failed to read first parent {} of commit {}: {} (missing parents can come from a shallow clone)",
            short_hex(&parent), child, error
        )))?
        .peel_to_commit()
        .map_err(|error| LocError::GitError(format!("First parent of commit {child} is not a commit: {error}")))?
        .tree()
        .map_err(|error| LocError::GitError(format!("Failed to read first-parent tree of commit {child}: {error}")))
}

/// Write each blob of `entries` under `dest`, preserving its path.
fn export_blobs(
    repo: &gix::Repository,
    entries: &HashMap<PathBuf, gix::ObjectId>,
    dest: &Path,
) -> Result<()> {
    for (path, oid) in entries {
        if path.as_os_str().is_empty()
            || !path
                .components()
                .all(|component| matches!(component, std::path::Component::Normal(_)))
        {
            return Err(LocError::GitError(format!(
                "Invalid snapshot path: {}",
                path.display()
            )));
        }
        let object = repo
            .find_object(*oid)
            .map_err(|e| LocError::GitError(format!("Failed to find object {}: {}", oid, e)))?;
        let blob = object
            .try_into_blob()
            .map_err(|_| LocError::GitError(format!("Object {} is not a blob", oid)))?;

        let target = dest.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, &blob.data)?;
    }

    Ok(())
}

/// Compute the LOC diff for a working directory file change.
///
/// Each side is classified against the project it belongs to: an added file
/// only exists in the working project, a deleted one only in the committed
/// project, and a modified one is read once per side.
fn compute_workdir_file_diff(
    change: &WorkdirFileChange,
    path: &Path,
    old_project: &ProjectClassification,
    new_project: &ProjectClassification,
    filter: &FilterConfig,
) -> Result<Vec<FileDiffStats>> {
    let registry = BackendRegistry::new();
    let old_path = change.old_path.as_deref().unwrap_or(path);
    let old_language = change
        .old_content
        .as_ref()
        .filter(|_| filter.supports(old_path))
        .and_then(|_| registry.language_for_path(old_path));
    let new_language = change
        .new_content
        .as_ref()
        .filter(|_| filter.supports(path))
        .and_then(|_| registry.language_for_path(path));
    if let (Some(old), Some(new)) = (old_language, new_language)
        && old != new
    {
        return Ok(vec![
            FileDiffStats {
                language: old,
                path: old_path.to_path_buf(),
                change_type: FileChangeType::Deleted,
                diff: LocsDiff {
                    added: Locs::new(),
                    removed: analyze_content_stats(
                        old_path,
                        change.old_content.as_ref().unwrap(),
                        old_project,
                    )?,
                },
            },
            FileDiffStats {
                language: new,
                path: path.to_path_buf(),
                change_type: FileChangeType::Added,
                diff: LocsDiff {
                    added: analyze_content_stats(
                        path,
                        change.new_content.as_ref().unwrap(),
                        new_project,
                    )?,
                    removed: Locs::new(),
                },
            },
        ]);
    }
    let diff = match change.change_type {
        FileChangeType::Added => {
            let stats =
                analyze_content_stats(path, change.new_content.as_ref().unwrap(), new_project)?;
            compute_locs_diff(&Locs::new(), &stats)
        }
        FileChangeType::Deleted => {
            let stats =
                analyze_content_stats(path, change.old_content.as_ref().unwrap(), old_project)?;
            compute_locs_diff(&stats, &Locs::new())
        }
        FileChangeType::Modified => {
            let old_path = change.old_path.as_deref().unwrap_or(path);
            let old = change.old_content.as_ref().unwrap();
            let new = change.new_content.as_ref().unwrap();
            match (filter.supports(old_path), filter.supports(path)) {
                (true, true) if old_path == path => {
                    compute_modified_locs_diff(path, old, new, old_project, new_project)?
                }
                (true, true) => compute_modified_locs_diff_paths(
                    old_path,
                    path,
                    old,
                    new,
                    old_project,
                    new_project,
                )?,
                (true, false) => compute_locs_diff(
                    &analyze_content_stats(old_path, old, old_project)?,
                    &Locs::new(),
                ),
                (false, true) => compute_locs_diff(
                    &Locs::new(),
                    &analyze_content_stats(path, new, new_project)?,
                ),
                (false, false) => LocsDiff::new(),
            }
        }
    };

    Ok(vec![FileDiffStats {
        language: new_language
            .or(old_language)
            .expect("selected source has a backend"),
        path: if new_language.is_none() {
            old_path
        } else {
            path
        }
        .to_path_buf(),
        change_type: change.change_type,
        diff,
    }])
}

/// Compute LOC diff from a git revision specification.
///
/// Accepts the same revspec syntax as `git rev-parse` / `git diff`:
/// - `<rev>` — diff from the named commit to `HEAD`
/// - `<a>..<b>` — diff from `<a>` to `<b>`
/// - `<a>...<b>` — diff from merge-base(`<a>`, `<b>`) to `<b>`
///
/// `<rev>` is any form `git rev-parse` accepts: tags (annotated or lightweight),
/// branches, short or full hashes, `HEAD~N`, `@{-N}`, `:/regex`, and so on.
/// Tag objects are peeled to their target commit transparently.
///
/// Revision resolution, tree/blob reads, and comparisons use gix directly.
/// Unsupported revision syntax produces an explicit error; no external Git
/// executable or fallback is required.
pub fn diff_revspec(
    repo_path: impl AsRef<Path>,
    revspec: &str,
    options: DiffOptions,
) -> Result<DiffResult> {
    let repo_path = repo_path.as_ref();

    // Open the git repository
    let repo = gix::discover(repo_path)
        .map_err(|e| LocError::GitError(format!("Failed to discover git repository: {}", e)))?;

    let repo_root = repo
        .workdir()
        .ok_or_else(|| LocError::GitError("Repository has no work directory".to_string()))?
        .to_path_buf();

    // Resolve the revspec into two commit endpoints + display labels
    let resolved = resolve_revspec(&repo, revspec)?;

    // Get the trees for both commits
    let from_tree = resolved.from.tree().map_err(|e| {
        LocError::GitError(format!(
            "Failed to get tree for '{}': {}",
            resolved.from_label, e
        ))
    })?;
    let to_tree = resolved.to.tree().map_err(|e| {
        LocError::GitError(format!(
            "Failed to get tree for '{}': {}",
            resolved.to_label, e
        ))
    })?;

    diff_trees(
        &repo,
        &repo_root,
        &from_tree,
        &to_tree,
        resolved.from_label,
        resolved.to_label,
        options,
    )
}

/// Compare one commit with its first parent, or the empty tree for a root.
pub fn diff_commit(
    repo_path: impl AsRef<Path>,
    revision: &str,
    options: DiffOptions,
) -> Result<DiffResult> {
    let repo = gix::discover(repo_path.as_ref()).map_err(|error| {
        LocError::GitError(format!("Failed to discover git repository: {error}"))
    })?;
    let root = repo
        .workdir()
        .ok_or_else(|| LocError::GitError("Repository has no work directory".to_string()))?;
    let id = repo
        .rev_parse_single(revision)
        .map_err(|error| revspec_resolve_error(revision, &error.to_string()))?
        .detach();
    let commit = peel_oid_to_commit(&repo, id, revision)?;
    let to_tree = commit
        .tree()
        .map_err(|error| LocError::GitError(format!("Failed to read commit tree: {error}")))?;
    let (from_tree, from_label) = match commit.parent_ids().next() {
        Some(parent) => (
            first_parent_tree(&repo, parent.detach(), &short_hex(&id))?,
            format!("{}^1", revision),
        ),
        None => (repo.empty_tree(), "empty tree".to_string()),
    };
    diff_trees(
        &repo,
        root,
        &from_tree,
        &to_tree,
        from_label,
        revision.to_string(),
        options,
    )
}

fn diff_trees(
    repo: &gix::Repository,
    repo_root: &Path,
    from_tree: &gix::Tree<'_>,
    to_tree: &gix::Tree<'_>,
    from_label: String,
    to_label: String,
    options: DiffOptions,
) -> Result<DiffResult> {
    // A `mod` declaration can move between revisions, so each endpoint is
    // classified against its own complete tree rather than against the
    // checkout the command happens to run in.
    let from_project = classify_tree(repo, from_tree)?;
    let to_project = classify_tree(repo, to_tree)?;
    let changes =
        compute_classified_tree_diff(repo, from_tree, to_tree, &from_project, &to_project)?;

    // Try to discover workspace info
    let mut warnings = Vec::new();
    let workspace = discover_diff_workspace(repo_root, &options, &mut warnings)?;

    add_project_warnings(&mut warnings, &from_project, &from_label);
    add_project_warnings(&mut warnings, &to_project, &to_label);

    // Apply crate filter
    let filtered_workspace = workspace.as_ref().map(|ws| {
        if options.crate_filter.is_empty() {
            ws.clone()
        } else {
            let names: Vec<&str> = options.crate_filter.iter().map(|s| s.as_str()).collect();
            ws.filter_by_names(&names)
        }
    });

    // Process changes
    let mut total = LocsDiff::new();
    let mut file_count = 0;
    let mut files = Vec::new();
    let mut crate_stats: HashMap<String, CrateDiffStats> = HashMap::new();
    let mut non_rust_added: u64 = 0;
    let mut non_rust_removed: u64 = 0;
    // Every changed file a backend can analyze — what the globs get judged
    // against, since a glob that matches none of them narrowed nothing.
    let mut candidates: Vec<PathBuf> = Vec::new();

    let include_files = matches!(
        options.aggregation,
        Aggregation::ByFile | Aggregation::ByModule
    );
    let include_crates = matches!(
        options.aggregation,
        Aggregation::ByCrate | Aggregation::ByModule | Aggregation::ByFile
    );

    for change in changes {
        let path = change.path.clone();

        // Track source lines outside the command's active language set.
        if !is_analyzed_source_path(&path, &options.file_filter)
            && !(change.old_oid.is_some()
                && change
                    .old_path
                    .as_ref()
                    .is_some_and(|old| is_analyzed_source_path(old, &options.file_filter)))
        {
            let old_lines = change
                .old_oid
                .map(|oid| read_blob(repo, oid).map(|content| count_lines(&content)))
                .transpose()?
                .unwrap_or(0);
            let new_lines = change
                .new_oid
                .map(|oid| read_blob(repo, oid).map(|content| count_lines(&content)))
                .transpose()?
                .unwrap_or(0);
            non_rust_added += new_lines.saturating_sub(old_lines);
            non_rust_removed += old_lines.saturating_sub(new_lines);
            continue;
        }

        candidates.push(path.clone());
        if let Some(old) = &change.old_path {
            candidates.push(old.clone());
        }

        if !options.file_filter.matches(&path)
            && !change
                .old_path
                .as_ref()
                .is_some_and(|old| options.file_filter.matches(old))
        {
            continue;
        }

        let crate_info = filtered_workspace.as_ref().and_then(|ws| {
            ws.crate_for_path(&path).or_else(|| {
                change
                    .old_path
                    .as_ref()
                    .and_then(|old| ws.crate_for_path(old))
            })
        });

        if !options.crate_filter.is_empty() && crate_info.is_none() {
            continue;
        }

        let file_diff = compute_file_diff(
            repo,
            &change,
            &path,
            &from_project,
            &to_project,
            &options.file_filter,
        )?;
        if change.old_oid == change.new_oid
            && file_diff.iter().all(|file| file.diff == LocsDiff::new())
        {
            continue;
        }

        let split_languages = renames_between_backends(change.old_path.as_deref(), &path);
        let mut counted = false;
        for file_diff in file_diff {
            let crate_info = if split_languages {
                filtered_workspace
                    .as_ref()
                    .and_then(|ws| ws.crate_for_path(&file_diff.path))
            } else {
                crate_info
            };
            if !options.crate_filter.is_empty() && crate_info.is_none() {
                continue;
            }
            total += file_diff.diff;
            counted = true;
            if include_crates && let Some(crate_info) = crate_info {
                let crate_stats_entry =
                    crate_stats
                        .entry(crate_info.name.clone())
                        .or_insert_with(|| {
                            CrateDiffStats::new(crate_info.name.clone(), crate_info.root.clone())
                        });

                if include_files {
                    crate_stats_entry.add_file(file_diff.clone());
                } else {
                    crate_stats_entry.diff += file_diff.diff;
                }
            }

            if include_files {
                files.push(file_diff);
            }
        }
        file_count += usize::from(counted);
    }

    let crates: Vec<CrateDiffStats> = crate_stats.into_values().collect();

    let result = DiffResult {
        root: repo_root.to_path_buf(),
        from_commit: from_label,
        to_commit: to_label,
        total,
        file_count,
        crates,
        files,
        commits: Vec::new(),
        warnings,
        non_rust_added,
        non_rust_removed,
        unmatched_globs: options
            .file_filter
            .unmatched_globs(candidates.iter().map(PathBuf::as_path)),
    };

    Ok(result.filter(options.line_types))
}

/// Compute the LOC diff of every commit a revspec selects, one record per
/// commit, each compared with its first parent.
///
/// The revspec accepts the same forms as [`diff_revspec`] and selects commits
/// the way `git diff` reads the corresponding endpoints:
///
/// - `<a>..<b>` — commits reachable from `<b>` but not from `<a>`
/// - `<a>...<b>` — commits from merge-base(`<a>`, `<b>`) through `<b>`
///   (following `git diff a...b`, not `git log`'s symmetric selection)
/// - `<rev>` — commits reachable from `HEAD` but not from `<rev>`
///
/// The left endpoint is excluded. Every selected commit produces a
/// [`CommitDiffStats`] record — merge commits (still a first-parent
/// comparison), root commits (compared with the empty tree), empty commits,
/// and commits whose changes the language/glob/crate filters skip (a zero
/// record). Records arrive in topological descending-date order, equivalent
/// to `git rev-list --date-order`: children precede parents, and independent
/// branches use descending commit timestamps.
///
/// [`DiffResult::total`] sums the per-commit diffs (churn, not the endpoint
/// difference), [`DiffResult::file_count`] counts distinct analyzed files the
/// selected commits touch, and the skipped-change counters accumulate across
/// commits. `options.aggregation` is ignored: this entry point always fills
/// [`DiffResult::commits`] and leaves the crate/file breakdowns empty.
///
/// Project classification is cached per tree object, so adjacent comparisons
/// that share a tree (the common linear-history case) classify it once.
///
/// Like [`diff_revspec`], revision resolution and enumeration use gix.
/// A selected commit whose
/// first parent object is missing (a shallow clone's history boundary) is an
/// error, never a silently dropped row.
pub fn diff_by_commit(
    repo_path: impl AsRef<Path>,
    revspec: &str,
    options: DiffOptions,
) -> Result<DiffResult> {
    use std::collections::HashSet;
    use std::rc::Rc;

    let repo_path = repo_path.as_ref();

    let repo = gix::discover(repo_path)
        .map_err(|e| LocError::GitError(format!("Failed to discover git repository: {}", e)))?;

    let repo_root = repo
        .workdir()
        .ok_or_else(|| LocError::GitError("Repository has no work directory".to_string()))?
        .to_path_buf();

    // The same endpoint resolution as diff_revspec, so `a...b` excludes the
    // merge base gix computed and a single rev is measured to HEAD.
    let resolved = resolve_revspec(&repo, revspec)?;
    let from_id = resolved.from.id().detach();
    let to_id = resolved.to.id().detach();
    let commit_ids = native_rev_list(&repo, &to_id, &from_id)?;

    let mut warnings = Vec::new();
    let workspace = discover_diff_workspace(&repo_root, &options, &mut warnings)?;
    let filtered_workspace = workspace.as_ref().map(|ws| {
        if options.crate_filter.is_empty() {
            ws.clone()
        } else {
            let names: Vec<&str> = options.crate_filter.iter().map(|s| s.as_str()).collect();
            ws.filter_by_names(&names)
        }
    });

    // Classification per unique tree: adjacent comparisons share trees (a
    // commit's first-parent tree is usually the next record's own tree), so
    // the cache is what keeps runtime proportional to unique trees rather
    // than to two full classifications per row.
    let mut classifications: HashMap<gix::ObjectId, Rc<ProjectClassification>> = HashMap::new();
    let mut classify_cached =
        |repo: &gix::Repository, tree: &gix::Tree<'_>| -> Result<Rc<ProjectClassification>> {
            if let Some(project) = classifications.get(&tree.id) {
                return Ok(project.clone());
            }
            let project = Rc::new(classify_tree(repo, tree)?);
            classifications.insert(tree.id, project.clone());
            Ok(project)
        };

    let mut total = LocsDiff::new();
    let mut touched: HashSet<PathBuf> = HashSet::new();
    // Every changed file a backend can analyze, across all selected commits —
    // what the globs get judged against.
    let mut candidates: HashSet<PathBuf> = HashSet::new();
    let mut non_rust_added: u64 = 0;
    let mut non_rust_removed: u64 = 0;
    let mut commits = Vec::with_capacity(commit_ids.len());

    for oid in commit_ids {
        let commit = peel_oid_to_commit(&repo, oid, revspec)?;
        let hash = short_hex(&oid);
        let subject = commit_subject(&String::from_utf8_lossy(commit.message_raw_sloppy()));

        let to_tree = commit.tree().map_err(|e| {
            LocError::GitError(format!("Failed to get tree for commit {}: {}", hash, e))
        })?;
        // First-parent comparison for every commit, merges included; a root
        // commit diffs against the empty tree. A recorded parent whose object
        // is absent (a shallow clone's boundary) must error, not skip: the
        // selection already includes this commit and a silent omission would
        // misreport the range.
        let from_tree = match commit.parent_ids().next() {
            Some(parent_id) => first_parent_tree(&repo, parent_id.detach(), &hash)?,
            None => repo.empty_tree(),
        };
        let from_project = classify_cached(&repo, &from_tree)?;
        let to_project = classify_cached(&repo, &to_tree)?;
        add_project_warnings(
            &mut warnings,
            &from_project,
            &format!("tree {}", short_hex(&from_tree.id)),
        );
        add_project_warnings(
            &mut warnings,
            &to_project,
            &format!("tree {}", short_hex(&to_tree.id)),
        );

        let mut commit_diff = LocsDiff::new();
        let mut commit_files = Vec::new();
        for change in
            compute_classified_tree_diff(&repo, &from_tree, &to_tree, &from_project, &to_project)?
        {
            let path = change.path.clone();

            // Track source lines outside the command's active language set.
            if !is_analyzed_source_path(&path, &options.file_filter)
                && !(change.old_oid.is_some()
                    && change
                        .old_path
                        .as_ref()
                        .is_some_and(|old| is_analyzed_source_path(old, &options.file_filter)))
            {
                let old_lines = change
                    .old_oid
                    .map(|oid| read_blob(&repo, oid).map(|content| count_lines(&content)))
                    .transpose()?
                    .unwrap_or(0);
                let new_lines = change
                    .new_oid
                    .map(|oid| read_blob(&repo, oid).map(|content| count_lines(&content)))
                    .transpose()?
                    .unwrap_or(0);
                non_rust_added += new_lines.saturating_sub(old_lines);
                non_rust_removed += old_lines.saturating_sub(new_lines);
                continue;
            }

            candidates.insert(path.clone());
            if let Some(old) = &change.old_path {
                candidates.insert(old.clone());
            }

            if !options.file_filter.matches(&path)
                && !change
                    .old_path
                    .as_ref()
                    .is_some_and(|old| options.file_filter.matches(old))
            {
                continue;
            }

            let crate_info = filtered_workspace.as_ref().and_then(|ws| {
                ws.crate_for_path(&path).or_else(|| {
                    change
                        .old_path
                        .as_ref()
                        .and_then(|old| ws.crate_for_path(old))
                })
            });
            if !options.crate_filter.is_empty() && crate_info.is_none() {
                continue;
            }

            let file_diff = compute_file_diff(
                &repo,
                &change,
                &path,
                &from_project,
                &to_project,
                &options.file_filter,
            )?;
            if change.old_oid == change.new_oid
                && file_diff.iter().all(|file| file.diff == LocsDiff::new())
            {
                continue;
            }
            let split_languages = renames_between_backends(change.old_path.as_deref(), &path);
            let mut counted = false;
            for file in file_diff {
                if split_languages
                    && !options.crate_filter.is_empty()
                    && filtered_workspace
                        .as_ref()
                        .and_then(|ws| ws.crate_for_path(&file.path))
                        .is_none()
                {
                    continue;
                }
                commit_diff += file.diff;
                commit_files.push(file);
                counted = true;
            }
            if counted {
                touched.insert(path);
            }
        }

        total += commit_diff;
        commits.push(CommitDiffStats {
            files: commit_files,
            hash,
            subject,
            diff: commit_diff,
        });
    }

    let result = DiffResult {
        root: repo_root,
        from_commit: resolved.from_label,
        to_commit: resolved.to_label,
        total,
        file_count: touched.len(),
        crates: Vec::new(),
        files: Vec::new(),
        commits,
        warnings,
        non_rust_added,
        non_rust_removed,
        unmatched_globs: options
            .file_filter
            .unmatched_globs(candidates.iter().map(PathBuf::as_path)),
    };

    Ok(result.filter(options.line_types))
}

/// The commit subject, following `git log --format=%s`: the lines of the
/// message's first paragraph (leading blank lines skipped, ended by the next
/// blank line) joined by single spaces. An all-whitespace message yields
/// `(no subject)` so a row label never collapses to a bare hash.
fn commit_subject(message: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for line in message.lines() {
        let line = line.trim();
        if line.is_empty() {
            if parts.is_empty() {
                continue;
            }
            break;
        }
        parts.push(line);
    }

    if parts.is_empty() {
        "(no subject)".to_string()
    } else {
        parts.join(" ")
    }
}

/// Enumerate the right endpoint's ancestors, excluding the left side and
/// its ancestry. Children precede parents; independent branches use descending
/// commit dates, equivalent to Git's explicit `--date-order` traversal.
fn native_rev_list(
    repo: &gix::Repository,
    to: &gix::ObjectId,
    from: &gix::ObjectId,
) -> Result<Vec<gix::ObjectId>> {
    if to == from {
        return Ok(Vec::new());
    }
    let walk = gix::traverse::commit::topo::Builder::new(&repo.objects)
        .with_tips([*to])
        .with_ends([*from])
        .sorting(gix::traverse::commit::topo::Sorting::DateOrder)
        .build()
        .map_err(|error| history_error(to, from, &error))?;
    walk.map(|item| {
        item.map(|commit| commit.id)
            .map_err(|error| history_error(to, from, &error))
    })
    .collect()
}

fn history_error(
    to: &gix::ObjectId,
    from: &gix::ObjectId,
    error: &impl std::fmt::Display,
) -> LocError {
    LocError::GitError(format!(
        "Could not enumerate commits in '{}..{}': {} (missing history can come from a shallow clone)",
        short_hex(from),
        short_hex(to),
        error
    ))
}

/// Internal representation of a file change
struct FileChange {
    path: PathBuf,
    old_path: Option<PathBuf>,
    change_type: FileChangeType,
    old_oid: Option<gix::ObjectId>,
    new_oid: Option<gix::ObjectId>,
}

/// Two commit endpoints plus user-facing display labels resolved from a revspec.
struct ResolvedSpec<'repo> {
    from: gix::Commit<'repo>,
    to: gix::Commit<'repo>,
    from_label: String,
    to_label: String,
}

/// Resolve revision endpoints with gix's parser; no subprocess or fallback.
fn resolve_revspec<'repo>(
    repo: &'repo gix::Repository,
    revspec: &str,
) -> Result<ResolvedSpec<'repo>> {
    use gix::revision::plumbing::Spec;
    let spec = repo
        .rev_parse(revspec)
        .map_err(|error| revspec_resolve_error(revspec, &error.to_string()))?
        .detach();
    match spec {
        Spec::Include(from) => {
            let from = peel_oid_to_commit(repo, from, revspec)?;
            let head_id = repo
                .head_id()
                .map_err(|e| LocError::GitError(format!("Failed to resolve HEAD: {}", e)))?
                .detach();
            Ok(ResolvedSpec {
                from,
                to: peel_oid_to_commit(repo, head_id, "HEAD")?,
                from_label: revspec.to_string(),
                to_label: "HEAD".to_string(),
            })
        }
        Spec::Range { from, to } => {
            let (from_label, to_label) = range_labels(revspec, "..");
            Ok(ResolvedSpec {
                from: peel_oid_to_commit(repo, from, revspec)?,
                to: peel_oid_to_commit(repo, to, revspec)?,
                from_label,
                to_label,
            })
        }
        Spec::Merge { theirs, ours } => {
            let left = peel_oid_to_commit(repo, theirs, revspec)?;
            let right = peel_oid_to_commit(repo, ours, revspec)?;
            let base = repo
                .merge_base(left.id().detach(), right.id().detach())
                .map_err(|error| revspec_resolve_error(revspec, &error.to_string()))?
                .detach();
            let (left_label, right_label) = range_labels(revspec, "...");
            Ok(ResolvedSpec {
                from: peel_oid_to_commit(repo, base, revspec)?,
                to: right,
                from_label: format!("merge-base({}, {})", left_label, right_label),
                to_label: right_label,
            })
        }
        _ => Err(LocError::GitError(format!(
            "Revspec '{}' resolves to an unsupported form for diff. Use `<rev>`, `<a>..<b>`, or `<a>...<b>`.",
            revspec
        ))),
    }
}

fn range_labels(revspec: &str, separator: &str) -> (String, String) {
    let (left, right) = revspec.split_once(separator).unwrap_or(("HEAD", "HEAD"));
    (
        if left.is_empty() { "HEAD" } else { left }.to_string(),
        if right.is_empty() { "HEAD" } else { right }.to_string(),
    )
}

fn revspec_resolve_error(revspec: &str, detail: &str) -> LocError {
    LocError::GitError(format!(
        "Could not resolve revision '{}'.\n{}",
        revspec,
        detail.trim_end()
    ))
}

/// Peel a resolved object id (which may point at a tag) down to a commit.
fn peel_oid_to_commit<'repo>(
    repo: &'repo gix::Repository,
    oid: gix::ObjectId,
    revspec: &str,
) -> Result<gix::Commit<'repo>> {
    repo.find_object(oid)
        .map_err(|e| LocError::GitError(format!("Failed to find object for '{}': {}", revspec, e)))?
        .peel_to_commit()
        .map_err(|e| LocError::GitError(format!("'{}' does not point to a commit: {}", revspec, e)))
}

fn short_hex(oid: &gix::ObjectId) -> String {
    let s = oid.to_hex().to_string();
    s.chars().take(8).collect()
}

/// Include unchanged blobs whose package role changes their classification.
fn compute_classified_tree_diff(
    repo: &gix::Repository,
    from_tree: &gix::Tree<'_>,
    to_tree: &gix::Tree<'_>,
    old_project: &ProjectClassification,
    new_project: &ProjectClassification,
) -> Result<Vec<FileChange>> {
    let mut changes = compute_tree_diff(from_tree, to_tree)?;
    if old_project.has_same_roles(new_project) {
        return Ok(changes);
    }
    let mut old_entries = HashMap::new();
    let mut new_entries = HashMap::new();
    collect_tree_entries(repo, from_tree, PathBuf::new(), &mut old_entries)?;
    collect_tree_entries(repo, to_tree, PathBuf::new(), &mut new_entries)?;
    for (path, old_oid) in old_entries {
        if new_entries.get(&path) == Some(&old_oid)
            && old_project.role_reclassifies(new_project, &path)
        {
            changes.push(FileChange {
                path,
                old_path: None,
                change_type: FileChangeType::Modified,
                old_oid: Some(old_oid),
                new_oid: Some(old_oid),
            });
        }
    }
    changes.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(changes)
}

/// Compute the diff between two trees
fn compute_tree_diff(
    from_tree: &gix::Tree<'_>,
    to_tree: &gix::Tree<'_>,
) -> Result<Vec<FileChange>> {
    let mut changes = Vec::new();

    from_tree
        .changes()
        .map_err(|e| LocError::GitError(format!("Failed to get tree changes: {}", e)))?
        .for_each_to_obtain_tree(to_tree, |change| {
            use gix::object::tree::diff::Change;

            let file_change = match change {
                Change::Addition {
                    entry_mode,
                    id,
                    location,
                    ..
                } => {
                    if entry_mode.is_blob() {
                        Some(FileChange {
                            path: PathBuf::from(gix::path::from_bstr(location)),
                            old_path: None,
                            change_type: FileChangeType::Added,
                            old_oid: None,
                            new_oid: Some(id.detach()),
                        })
                    } else {
                        None
                    }
                }
                Change::Deletion {
                    entry_mode,
                    id,
                    location,
                    ..
                } => {
                    if entry_mode.is_blob() {
                        Some(FileChange {
                            path: PathBuf::from(gix::path::from_bstr(location)),
                            old_path: None,
                            change_type: FileChangeType::Deleted,
                            old_oid: Some(id.detach()),
                            new_oid: None,
                        })
                    } else {
                        None
                    }
                }
                Change::Modification {
                    previous_entry_mode,
                    entry_mode,
                    previous_id,
                    id,
                    location,
                    ..
                } => {
                    if entry_mode.is_blob() && previous_entry_mode.is_blob() {
                        Some(FileChange {
                            path: PathBuf::from(gix::path::from_bstr(location)),
                            old_path: None,
                            change_type: FileChangeType::Modified,
                            old_oid: Some(previous_id.detach()),
                            new_oid: Some(id.detach()),
                        })
                    } else {
                        None
                    }
                }
                Change::Rewrite {
                    source_location,
                    source_entry_mode,
                    source_id,
                    entry_mode,
                    location,
                    id,
                    copy,
                    ..
                } => {
                    if entry_mode.is_blob() && source_entry_mode.is_blob() {
                        Some(FileChange {
                            path: PathBuf::from(gix::path::from_bstr(location)),
                            old_path: Some(PathBuf::from(gix::path::from_bstr(source_location))),
                            change_type: if copy {
                                FileChangeType::Added
                            } else {
                                FileChangeType::Modified
                            },
                            old_oid: if copy { None } else { Some(source_id.detach()) },
                            new_oid: Some(id.detach()),
                        })
                    } else {
                        None
                    }
                }
            };

            if let Some(fc) = file_change {
                changes.push(fc);
            }
            Ok::<_, std::convert::Infallible>(std::ops::ControlFlow::Continue(()))
        })
        .map_err(|e| LocError::GitError(format!("Failed to compute tree diff: {}", e)))?;

    Ok(changes)
}

/// Compute the LOC diff for a single file.
///
/// `old_project` and `new_project` classify the `from` and `to` revisions:
/// an added file is only reachable in `new_project`, a deleted file only in
/// `old_project`, and a modified file is classified once against each.
fn compute_file_diff(
    repo: &gix::Repository,
    change: &FileChange,
    path: &Path,
    old_project: &ProjectClassification,
    new_project: &ProjectClassification,
    filter: &FilterConfig,
) -> Result<Vec<FileDiffStats>> {
    let change = WorkdirFileChange {
        path: path.to_path_buf(),
        old_path: change.old_path.clone(),
        change_type: change.change_type,
        old_content: change.old_oid.map(|oid| read_blob(repo, oid)).transpose()?,
        new_content: change.new_oid.map(|oid| read_blob(repo, oid)).transpose()?,
    };
    compute_workdir_file_diff(&change, path, old_project, new_project, filter)
}

/// Detect backend transitions independently of the active language selection.
fn renames_between_backends(old_path: Option<&Path>, path: &Path) -> bool {
    let registry = BackendRegistry::new();
    old_path.is_some_and(|old| registry.language_for_path(old) != registry.language_for_path(path))
}

/// Whether the command's language selection has a backend for this path.
///
/// A diff asks separately from [`FilterConfig::matches`] because an
/// unsupported changed file is not dropped: its lines land in the
/// skipped-changes summary.
fn is_analyzed_source_path(path: &Path, filter: &FilterConfig) -> bool {
    filter.supports(path)
}

fn analyze_content_stats(
    path: &Path,
    source: &str,
    project: &ProjectClassification,
) -> Result<Locs> {
    Ok(analyze_content(path, source, project)?.stats)
}

/// Classify one version of a file, then apply that revision's project context.
///
/// `project` carries both facts a file cannot see about itself: whether the
/// module graph reaches it only under `cfg(test)`, and whether its crate's
/// manifest declares `role = "tests"`.
fn analyze_content(
    path: &Path,
    source: &str,
    project: &ProjectClassification,
) -> Result<FileAnalysis> {
    let mut analysis = BackendRegistry::new()
        .analyze_source(path, source)?
        .unwrap_or_else(|| FileAnalysis {
            language: super::backend::LanguageId::Unknown,
            stats: Locs::new(),
            line_classes: Vec::new(),
        });
    if project.is_test_only(path) {
        analysis.reclassify_code_as_tests();
    }
    Ok(analysis)
}

fn compute_modified_locs_diff(
    path: &Path,
    old: &str,
    new: &str,
    old_project: &ProjectClassification,
    new_project: &ProjectClassification,
) -> Result<LocsDiff> {
    compute_modified_locs_diff_paths(path, path, old, new, old_project, new_project)
}

fn compute_modified_locs_diff_paths(
    old_path: &Path,
    new_path: &Path,
    old: &str,
    new: &str,
    old_project: &ProjectClassification,
    new_project: &ProjectClassification,
) -> Result<LocsDiff> {
    let old_analysis = analyze_content(old_path, old, old_project)?;
    let new_analysis = analyze_content(new_path, new, new_project)?;
    let mut line_diff = LocsDiff::new();
    // A move can change file-local test/example context as well as project roles.
    let reclassifies = old_path != new_path || old_project.role_reclassifies(new_project, new_path);
    let mut old_end = 0;
    let mut new_end = 0;
    let input = InternedInput::new(old, new);
    diff(
        Algorithm::Histogram,
        &input,
        |old_range: Range<u32>, new_range: Range<u32>| {
            if reclassifies {
                record_reclassified_context(
                    &old_analysis.line_classes[old_end..old_range.start as usize],
                    &new_analysis.line_classes[new_end..new_range.start as usize],
                    &mut line_diff,
                );
            }
            old_end = old_range.end as usize;
            new_end = new_range.end as usize;
            record_changed_classes(
                &old_analysis.line_classes,
                old_range,
                &mut line_diff.removed,
            );
            record_changed_classes(&new_analysis.line_classes, new_range, &mut line_diff.added);
        },
    );
    if reclassifies {
        record_reclassified_context(
            &old_analysis.line_classes[old_end..],
            &new_analysis.line_classes[new_end..],
            &mut line_diff,
        );
    }

    Ok(line_diff)
}

/// Equal text contributes churn only when its line classification changes.
fn record_reclassified_context(old: &[LineClass], new: &[LineClass], delta: &mut LocsDiff) {
    for (old_class, new_class) in old.iter().zip(new) {
        if old_class != new_class {
            old_class.record(&mut delta.removed);
            new_class.record(&mut delta.added);
        }
    }
}

fn record_changed_classes(classes: &[LineClass], range: Range<u32>, stats: &mut Locs) {
    let start = range.start as usize;
    let end = (range.end as usize).min(classes.len());
    if start >= end {
        return;
    }

    for class in &classes[start..end] {
        class.record(stats);
    }
}

/// Compute the diff between two Locs
fn compute_locs_diff(old: &Locs, new: &Locs) -> LocsDiff {
    let added = Locs {
        code: new.code.saturating_sub(old.code),
        tests: new.tests.saturating_sub(old.tests),
        examples: new.examples.saturating_sub(old.examples),
        docs: new.docs.saturating_sub(old.docs),
        comments: new.comments.saturating_sub(old.comments),
        blanks: new.blanks.saturating_sub(old.blanks),
        total: 0,
    };
    let removed = Locs {
        code: old.code.saturating_sub(new.code),
        tests: old.tests.saturating_sub(new.tests),
        examples: old.examples.saturating_sub(new.examples),
        docs: old.docs.saturating_sub(new.docs),
        comments: old.comments.saturating_sub(new.comments),
        blanks: old.blanks.saturating_sub(new.blanks),
        total: 0,
    };
    LocsDiff {
        added: Locs {
            total: added.code
                + added.tests
                + added.examples
                + added.docs
                + added.comments
                + added.blanks,
            ..added
        },
        removed: Locs {
            total: removed.code
                + removed.tests
                + removed.examples
                + removed.docs
                + removed.comments
                + removed.blanks,
            ..removed
        },
    }
}

/// Count lines in a text string.
fn count_lines(content: &str) -> u64 {
    content.lines().count() as u64
}

/// Read a blob's content as a UTF-8 string
fn read_blob(repo: &gix::Repository, oid: gix::ObjectId) -> Result<String> {
    let object = repo
        .find_object(oid)
        .map_err(|e| LocError::GitError(format!("Failed to find object {}: {}", oid, e)))?;

    let blob = object
        .try_into_blob()
        .map_err(|_| LocError::GitError(format!("Object {} is not a blob", oid)))?;

    String::from_utf8(blob.data.to_vec())
        .or_else(|e| Ok(String::from_utf8_lossy(&e.into_bytes()).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::sync::OnceLock;
    use tempfile::TempDir;

    /// The classification a caller with no Cargo project supplies: line
    /// classes come from the file's own syntax and nothing corrects them.
    fn file_local() -> ProjectClassification {
        ProjectClassification::empty()
    }

    /// Hermetic two-commit git fixture for diff_revspec round-trip tests.
    ///
    /// Earlier versions of `test_diff_revspec_same_commit_range` and
    /// `test_diff_revspec_short_hash` hard-coded `e3b2667`, a real
    /// rustloc commit hash — which doesn't exist when CI runs with the
    /// default shallow `fetch-depth: 1` checkout. The fixture below
    /// creates a fresh repo and returns its (tempdir, full commit hash)
    /// so those tests can pass a guaranteed-resolvable hash and a
    /// guaranteed-resolvable 7-char short hash.
    fn fixture_repo() -> &'static (TempDir, String) {
        static FIXTURE: OnceLock<(TempDir, String)> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            let dir = tempfile::Builder::new()
                .prefix("pisct_loc-diff-fixture-")
                .tempdir()
                .expect("tempdir");
            let p = dir.path();
            for args in [
                vec!["init", "--quiet", "--initial-branch=main"],
                vec!["config", "user.email", "pisct_loc-tests@example.invalid"],
                vec!["config", "user.name", "pisct_loc tests"],
                vec!["config", "commit.gpgsign", "false"],
            ] {
                let out = Command::new("git")
                    .args(&args)
                    .current_dir(p)
                    .output()
                    .expect("git spawn");
                assert!(out.status.success(), "git {:?} failed", args);
            }
            std::fs::write(p.join("a.rs"), "fn a() {}\n").unwrap();
            assert!(
                Command::new("git")
                    .args(["add", "a.rs"])
                    .current_dir(p)
                    .status()
                    .unwrap()
                    .success()
            );
            assert!(
                Command::new("git")
                    .args(["commit", "--quiet", "-m", "init"])
                    .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00Z")
                    .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00Z")
                    .current_dir(p)
                    .status()
                    .unwrap()
                    .success()
            );
            let hash = Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(p)
                .output()
                .expect("rev-parse")
                .stdout;
            let hash = String::from_utf8(hash).unwrap().trim().to_string();
            (dir, hash)
        })
    }

    #[test]
    fn test_locs_diff_default() {
        let diff = LocsDiff::new();
        assert_eq!(diff.added.code, 0);
        assert_eq!(diff.removed.code, 0);
        assert_eq!(diff.net_code(), 0);
    }

    #[test]
    fn test_locs_diff_net() {
        let diff = LocsDiff {
            added: Locs {
                code: 100,
                tests: 50,
                examples: 20,
                docs: 10,
                comments: 5,
                blanks: 15,
                total: 200,
            },
            removed: Locs {
                code: 30,
                tests: 20,
                examples: 10,
                docs: 2,
                comments: 1,
                blanks: 5,
                total: 68,
            },
        };

        assert_eq!(diff.net_code(), 70);
        assert_eq!(diff.net_tests(), 30);
        assert_eq!(diff.net_examples(), 10);
        assert_eq!(diff.net_docs(), 8);
        assert_eq!(diff.net_comments(), 4);
        assert_eq!(diff.net_blanks(), 10);
        assert_eq!(diff.net_total(), 132); // 200 - 68
    }

    #[test]
    fn test_locs_diff_net_preserves_complete_unsigned_range() {
        // Signed report/query values must preserve every unsigned count.
        let diff = LocsDiff {
            added: Locs {
                code: u64::MAX,
                tests: 0,
                examples: 0,
                docs: 0,
                comments: 0,
                blanks: 0,
                total: u64::MAX,
            },
            removed: Locs::new(),
        };
        assert_eq!(diff.net_code(), i128::from(u64::MAX));
        assert_eq!(diff.net_total(), i128::from(u64::MAX));
        assert!(diff.net_code() > 0, "must not sign-flip into negative");
    }

    #[test]
    fn test_locs_diff_add() {
        let a = LocsDiff {
            added: Locs {
                code: 10,
                tests: 5,
                examples: 2,
                docs: 1,
                comments: 1,
                blanks: 1,
                total: 20,
            },
            removed: Locs {
                code: 5,
                tests: 2,
                examples: 1,
                docs: 0,
                comments: 0,
                blanks: 0,
                total: 8,
            },
        };
        let b = LocsDiff {
            added: Locs {
                code: 20,
                tests: 10,
                examples: 4,
                docs: 2,
                comments: 2,
                blanks: 2,
                total: 40,
            },
            removed: Locs {
                code: 10,
                tests: 5,
                examples: 2,
                docs: 1,
                comments: 1,
                blanks: 1,
                total: 20,
            },
        };

        let sum = a + b;
        assert_eq!(sum.added.code, 30);
        assert_eq!(sum.removed.code, 15);
        assert_eq!(sum.net_code(), 15);
    }

    #[test]
    fn test_diff_options_builder() {
        let options = DiffOptions::new()
            .crates(vec!["my-crate".to_string()])
            .aggregation(Aggregation::ByFile);

        assert_eq!(options.crate_filter, vec!["my-crate"]);
        assert_eq!(options.aggregation, Aggregation::ByFile);
    }

    #[test]
    fn test_compute_locs_diff_added_file() {
        let old = Locs::new();
        let new = Locs {
            code: 100,
            tests: 0,
            examples: 0,
            docs: 10,
            comments: 5,
            blanks: 20,
            total: 135,
        };

        let diff = compute_locs_diff(&old, &new);
        assert_eq!(diff.added.code, 100);
        assert_eq!(diff.removed.code, 0);
        assert_eq!(diff.added.docs, 10);
        assert_eq!(diff.removed.docs, 0);
    }

    #[test]
    fn test_compute_locs_diff_deleted_file() {
        let old = Locs {
            code: 0,
            tests: 50,
            examples: 0,
            docs: 5,
            comments: 2,
            blanks: 10,
            total: 67,
        };
        let new = Locs::new();

        let diff = compute_locs_diff(&old, &new);
        assert_eq!(diff.added.tests, 0);
        assert_eq!(diff.removed.tests, 50);
    }

    #[test]
    fn test_compute_locs_diff_modified_file() {
        let old = Locs {
            code: 100,
            tests: 0,
            examples: 0,
            docs: 10,
            comments: 5,
            blanks: 20,
            total: 135,
        };
        let new = Locs {
            code: 120,
            tests: 0,
            examples: 0,
            docs: 8,
            comments: 5,
            blanks: 25,
            total: 158,
        };

        let diff = compute_locs_diff(&old, &new);
        assert_eq!(diff.added.code, 20);
        assert_eq!(diff.removed.code, 0);
        assert_eq!(diff.added.docs, 0);
        assert_eq!(diff.removed.docs, 2);
    }

    #[test]
    fn test_modified_diff_preserves_categories_when_braces_match_across_test_contexts() {
        let old = "fn production() {\n    work();\n}\n";
        let new = "fn production() {\n    updated_work();\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn added_test() {\n        check();\n    }\n}\n";
        let delta = compute_modified_locs_diff(
            Path::new("example.rs"),
            old,
            new,
            &file_local(),
            &file_local(),
        )
        .unwrap();

        // The production function still has three lines. The appended test
        // module has seven logic lines, regardless of which braces match.
        assert_eq!(delta.net_code(), 0);
        assert_eq!(delta.net_tests(), 7);
        assert_eq!(delta.net_blanks(), 1);
        assert_eq!(delta.net_total(), 8);
    }

    #[test]
    fn test_modified_diff_transfers_unchanged_function_lines_into_tests() {
        let delta = compute_modified_locs_diff(
            Path::new("example.rs"),
            "fn helper() {\n    work();\n}\n",
            "#[cfg(test)]\nfn helper() {\n    work();\n}\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(delta.removed.code, 3);
        assert_eq!(delta.added.tests, 4);
        assert_eq!(delta.net_code(), -3);
        assert_eq!(delta.net_tests(), 4);
        assert_eq!(delta.net_total(), 1);
    }

    #[test]
    fn test_modified_diff_transfers_unchanged_function_lines_out_of_tests() {
        let delta = compute_modified_locs_diff(
            Path::new("example.rs"),
            "#[cfg(test)]\nfn helper() {\n    work();\n}\n",
            "fn helper() {\n    work();\n}\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(delta.removed.tests, 4);
        assert_eq!(delta.added.code, 3);
        assert_eq!(delta.net_code(), 3);
        assert_eq!(delta.net_tests(), -4);
        assert_eq!(delta.net_total(), -1);
    }

    #[test]
    fn test_modified_diff_transfers_unchanged_python_body_into_tests() {
        let delta = compute_modified_locs_diff(
            Path::new("example.py"),
            "def helper():\n    value = 1\n    assert value == 1\n",
            "def test_helper():\n    value = 1\n    assert value == 1\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(delta.removed.code, 3);
        assert_eq!(delta.added.tests, 3);
        assert_eq!(delta.net_total(), 0);
    }

    #[test]
    fn test_modified_diff_transfers_unchanged_comment_lines_into_docs() {
        let delta = compute_modified_locs_diff(
            Path::new("example.ts"),
            "/*\n * details\n */\n",
            "/**\n * details\n */\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(delta.removed.comments, 3);
        assert_eq!(delta.added.docs, 3);
        assert_eq!(delta.net_total(), 0);
    }

    #[test]
    fn test_compute_modified_locs_diff_counts_replaced_lines() {
        let diff = compute_modified_locs_diff(
            Path::new("a.rs"),
            "fn old() {}\n",
            "fn new() {}\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(diff.added.code, 1);
        assert_eq!(diff.removed.code, 1);
        assert_eq!(diff.net_code(), 0);
        assert_eq!(diff.net_total(), 0);
    }

    #[test]
    fn test_compute_modified_locs_diff_ignores_unchanged_lines() {
        let diff = compute_modified_locs_diff(
            Path::new("a.rs"),
            "/// docs\nfn a() {}\n",
            "/// docs\nfn a() {}\nfn b() {}\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(diff.added.docs, 0);
        assert_eq!(diff.removed.docs, 0);
        assert_eq!(diff.added.code, 1);
        assert_eq!(diff.removed.code, 0);
    }

    #[test]
    fn test_compute_modified_locs_diff_uses_python_backend_classes() {
        let diff = compute_modified_locs_diff(
            Path::new("tests/test_app.py"),
            "# old comment\ndef test_old():\n    assert False\n",
            "\"\"\"Module docs.\"\"\"\n# new comment\ndef test_new():\n    assert True\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(diff.removed.comments, 1);
        assert_eq!(diff.removed.tests, 2);
        assert_eq!(diff.added.docs, 1);
        assert_eq!(diff.added.comments, 1);
        assert_eq!(diff.added.tests, 2);
        assert_eq!(diff.added.code, 0);
    }

    #[test]
    fn test_compute_modified_locs_diff_uses_typescript_backend_classes() {
        let diff = compute_modified_locs_diff(
            Path::new("src/app.test.ts"),
            "// old comment\nconst oldValue = 1;\n",
            "/** public docs */\n// new comment\nconst newValue = 2;\n",
            &file_local(),
            &file_local(),
        )
        .unwrap();

        assert_eq!(diff.removed.comments, 1);
        assert_eq!(diff.removed.tests, 1);
        assert_eq!(diff.added.docs, 1);
        assert_eq!(diff.added.comments, 1);
        assert_eq!(diff.added.tests, 1);
        assert_eq!(diff.added.code, 0);
    }

    #[test]
    fn test_workdir_diff_mode_default() {
        assert_eq!(WorkdirDiffMode::default(), WorkdirDiffMode::All);
    }

    #[test]
    fn test_workdir_diff_tracks_unsupported_file_summary() {
        let dir = tempfile::Builder::new()
            .prefix("pisct_loc-unsupported-diff-")
            .tempdir()
            .expect("tempdir");
        let p = dir.path();
        for args in [
            vec!["init", "--quiet", "--initial-branch=main"],
            vec!["config", "user.email", "pisct_loc-tests@example.invalid"],
            vec!["config", "user.name", "pisct_loc tests"],
            vec!["config", "commit.gpgsign", "false"],
        ] {
            let out = Command::new("git")
                .args(&args)
                .current_dir(p)
                .output()
                .expect("git spawn");
            assert!(out.status.success(), "git {:?} failed", args);
        }

        std::fs::write(p.join("README.md"), "one\ntwo\n").unwrap();
        assert!(
            Command::new("git")
                .args(["add", "README.md"])
                .current_dir(p)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("git")
                .args(["commit", "--quiet", "-m", "init"])
                .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00Z")
                .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00Z")
                .current_dir(p)
                .status()
                .unwrap()
                .success()
        );

        std::fs::write(p.join("README.md"), "one\ntwo\nthree\n").unwrap();

        let diff = diff_workdir(p, WorkdirDiffMode::All, DiffOptions::new()).unwrap();
        assert_eq!(diff.total.net_total(), 0);
        assert_eq!(diff.non_rust_added, 1);
        assert_eq!(diff.non_rust_removed, 0);
    }

    #[test]
    fn test_diff_revspec_same_commit_range() {
        // Use the hermetic fixture's known commit hash rather than a real
        // rustloc commit — the latter doesn't exist in CI's shallow checkout.
        let (dir, hash) = fixture_repo();
        let range = format!("{hash}..{hash}");
        let result = diff_revspec(dir.path(), &range, DiffOptions::new());
        assert!(result.is_ok(), "got: {:?}", result.err());
        let diff = result.unwrap();
        assert_eq!(diff.total.net_total(), 0);
    }

    #[test]
    fn test_diff_revspec_invalid() {
        let (dir, _) = fixture_repo();
        let result = diff_revspec(
            dir.path(),
            "definitely_not_a_real_ref_xyz",
            DiffOptions::new(),
        );
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("Could not resolve revision 'definitely_not_a_real_ref_xyz'"),
            "wrapper line missing: {err}"
        );
        assert!(
            err.contains("definitely_not_a_real_ref_xyz"),
            "resolution detail missing: {err}"
        );
    }

    #[test]
    fn test_diff_revspec_single_rev_against_head() {
        // Single rev resolves to <rev>..HEAD; using HEAD itself is a no-op diff.
        let (dir, _) = fixture_repo();
        let result = diff_revspec(dir.path(), "HEAD", DiffOptions::new());
        assert!(result.is_ok());
        let diff = result.unwrap();
        assert_eq!(diff.total.net_total(), 0);
        assert_eq!(diff.from_commit, "HEAD");
        assert_eq!(diff.to_commit, "HEAD");
    }

    #[test]
    fn test_diff_revspec_range_labels() {
        let (dir, _) = fixture_repo();
        let result = diff_revspec(dir.path(), "HEAD..HEAD", DiffOptions::new());
        assert!(result.is_ok());
        let diff = result.unwrap();
        assert_eq!(diff.from_commit, "HEAD");
        assert_eq!(diff.to_commit, "HEAD");
    }

    #[test]
    fn test_diff_revspec_merge_base_syntax() {
        // a...b should resolve via merge-base; with a == b, merge-base is a.
        let (dir, _) = fixture_repo();
        let result = diff_revspec(dir.path(), "HEAD...HEAD", DiffOptions::new());
        assert!(result.is_ok());
        let diff = result.unwrap();
        assert_eq!(diff.total.net_total(), 0);
        assert!(diff.from_commit.starts_with("merge-base("));
        assert_eq!(diff.to_commit, "HEAD");
    }

    #[test]
    fn test_diff_revspec_short_hash() {
        // Short hashes (7-char prefix) should resolve. Use the fixture's
        // actual hash so this is independent of the host repo's history.
        let (dir, hash) = fixture_repo();
        let short = &hash[..7];
        let result = diff_revspec(dir.path(), short, DiffOptions::new());
        assert!(result.is_ok(), "got: {:?}", result.err());
    }

    #[test]
    fn test_diff_revspec_unsupported_form() {
        // ^a (Exclude) is parseable but not a meaningful diff endpoint.
        let (dir, _) = fixture_repo();
        let result = diff_revspec(dir.path(), "^HEAD", DiffOptions::new());
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("unsupported"), "got: {}", err);
    }

    /// Two commits on `main`: `a.rs` grows from one code line to two.
    /// `HEAD~1` is a real ancestor, unlike the one-commit [`fixture_repo`].
    fn two_commit_repo() -> TempDir {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        git_add(dir.path(), "a.rs");
        git_commit(dir.path(), "second");
        dir
    }

    /// Diverged `main` and `feature` from a shared base.
    ///
    /// Base: `base.rs`. Feature adds `feat.rs` (1 code line). Main then adds
    /// `main_only.rs` (2 code lines). `main...feature` is merge-base → feature
    /// (feat.rs only); `main..feature` is main → feature (feat.rs added and
    /// main_only.rs deleted).
    fn diverged_repo() -> TempDir {
        let dir = workdir_repo(&[("base.rs", "fn base() {}\n")]);
        let p = dir.path();
        run_git(p, &["checkout", "-b", "feature", "--quiet"]);
        std::fs::write(p.join("feat.rs"), "fn feat() {}\n").unwrap();
        git_add(p, "feat.rs");
        git_commit(p, "feature");
        run_git(p, &["checkout", "main", "--quiet"]);
        std::fs::write(p.join("main_only.rs"), "fn main_only() {}\nfn also() {}\n").unwrap();
        git_add(p, "main_only.rs");
        git_commit(p, "main-only");
        dir
    }

    fn git_commit(dir: &Path, message: &str) {
        let out = Command::new("git")
            .args(["commit", "--quiet", "-m", message])
            .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00Z")
            .current_dir(dir)
            .output()
            .expect("git spawn");
        assert!(
            out.status.success(),
            "git commit {message:?} failed (status={:?})\nstdout: {}\nstderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
    }

    #[test]
    fn test_diff_revspec_head_tilde_one() {
        let dir = two_commit_repo();
        let diff = diff_revspec(dir.path(), "HEAD~1", DiffOptions::new()).unwrap();
        assert_eq!(diff.from_commit, "HEAD~1");
        assert_eq!(diff.to_commit, "HEAD");
        assert_eq!(diff.total.added.code, 1);
        assert_eq!(diff.total.removed.code, 0);
    }

    #[test]
    fn test_diff_revspec_head_tilde_one_range() {
        let dir = two_commit_repo();
        let diff = diff_revspec(dir.path(), "HEAD~1..HEAD", DiffOptions::new()).unwrap();
        assert_eq!(diff.from_commit, "HEAD~1");
        assert_eq!(diff.to_commit, "HEAD");
        assert_eq!(diff.total.added.code, 1);
        assert_eq!(diff.total.removed.code, 0);
    }

    #[test]
    fn test_diff_revspec_three_dot_uses_merge_base_not_left_tip() {
        let dir = diverged_repo();
        let three = diff_revspec(dir.path(), "main...feature", DiffOptions::new()).unwrap();
        assert!(
            three.from_commit.starts_with("merge-base("),
            "three-dot must label the merge-base, got {}",
            three.from_commit
        );
        assert_eq!(three.to_commit, "feature");
        // merge-base → feature is feat.rs only (+1 code). main → feature would
        // also delete main_only.rs (−2 code).
        assert_eq!(three.total.added.code, 1);
        assert_eq!(three.total.removed.code, 0);

        let two = diff_revspec(dir.path(), "main..feature", DiffOptions::new()).unwrap();
        assert_eq!(two.from_commit, "main");
        assert_eq!(two.to_commit, "feature");
        assert_eq!(two.total.added.code, 1);
        assert_eq!(two.total.removed.code, 2);
    }

    #[test]
    fn test_diff_revspec_omitted_range_ends() {
        let dir = two_commit_repo();
        for spec in ["..HEAD", "HEAD.."] {
            let diff = diff_revspec(dir.path(), spec, DiffOptions::new())
                .unwrap_or_else(|e| panic!("{spec} should resolve: {e}"));
            assert_eq!(diff.total.net_total(), 0, "{spec} is HEAD..HEAD");
        }
    }

    #[test]
    fn test_diff_revspec_at_alias() {
        let dir = two_commit_repo();
        let diff = diff_revspec(dir.path(), "@", DiffOptions::new()).unwrap();
        assert_eq!(diff.from_commit, "@");
        assert_eq!(diff.to_commit, "HEAD");
        assert_eq!(diff.total.net_total(), 0);
    }

    #[test]
    fn test_diff_revspec_from_subdirectory() {
        let dir = two_commit_repo();
        let sub = dir.path().join("nested");
        std::fs::create_dir(&sub).unwrap();
        let diff = diff_revspec(&sub, "HEAD~1", DiffOptions::new()).unwrap();
        assert_eq!(diff.from_commit, "HEAD~1");
        assert_eq!(diff.to_commit, "HEAD");
        assert_eq!(diff.total.added.code, 1);
    }

    #[test]
    fn test_diff_revspec_not_a_repository() {
        let dir = tempfile::Builder::new()
            .prefix("pisct_loc-not-a-repo-")
            .tempdir()
            .expect("tempdir");
        let err = diff_revspec(dir.path(), "HEAD", DiffOptions::new())
            .unwrap_err()
            .to_string();
        assert!(
            err.to_lowercase().contains("repository"),
            "expected a not-a-repository error, got {err}"
        );
    }

    // ---------------------------------------------------------------------
    // diff_workdir + filter() helpers — exercising the working-directory
    // diff path that the revspec fixture above doesn't touch.
    // ---------------------------------------------------------------------

    /// Build a fresh repo, write the listed files, stage and commit them.
    /// Returned `TempDir` is per-test (not shared via OnceLock) because
    /// every workdir test mutates the working tree.
    fn workdir_repo(initial: &[(&str, &str)]) -> TempDir {
        let dir = tempfile::Builder::new()
            .prefix("pisct_loc-workdir-")
            .tempdir()
            .expect("tempdir");
        let p = dir.path();
        for args in [
            vec!["init", "--quiet", "--initial-branch=main"],
            vec!["config", "user.email", "pisct_loc-tests@example.invalid"],
            vec!["config", "user.name", "pisct_loc tests"],
            vec!["config", "commit.gpgsign", "false"],
        ] {
            run_git(p, &args);
        }
        for (name, content) in initial {
            let full = p.join(name);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&full, content).unwrap();
            run_git(p, &["add", name]);
        }
        let out = Command::new("git")
            .args(["commit", "--quiet", "-m", "init"])
            .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00Z")
            .current_dir(p)
            .output()
            .expect("git spawn");
        assert!(
            out.status.success(),
            "git commit failed (status={:?})\nstdout: {}\nstderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        dir
    }

    /// Run `git <args>` in `dir`, capturing both streams and surfacing them
    /// on failure. Hides nothing from CI logs — a missing-git or unexpected-
    /// git-version regression is diagnosable from the assertion text alone.
    fn run_git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git spawn");
        assert!(
            out.status.success(),
            "git {:?} failed (status={:?})\nstdout: {}\nstderr: {}",
            args,
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
    }

    fn git_add(dir: &Path, name: &str) {
        run_git(dir, &["add", name]);
    }

    fn language_options(language: crate::data::LanguageName) -> DiffOptions {
        DiffOptions::new()
            .filter(FilterConfig::new().languages(crate::data::LanguageSelection::new(&[language])))
    }

    fn python_options() -> DiffOptions {
        language_options(crate::data::LanguageName::Python)
    }

    #[test]
    fn test_locs_diff_filter_zeros_unselected_types() {
        let diff = LocsDiff {
            added: Locs {
                code: 10,
                tests: 5,
                examples: 3,
                docs: 2,
                comments: 1,
                blanks: 4,
                total: 25,
            },
            removed: Locs {
                code: 1,
                tests: 1,
                examples: 1,
                docs: 1,
                comments: 1,
                blanks: 1,
                total: 6,
            },
        };
        let only_code = diff.filter(LineTypes::code_only());
        assert_eq!(only_code.added.code, 10);
        assert_eq!(only_code.added.tests, 0);
        assert_eq!(only_code.added.docs, 0);
        assert_eq!(only_code.removed.code, 1);
        assert_eq!(only_code.removed.tests, 0);
        // total is preserved by Locs::filter
        assert_eq!(only_code.added.total, 25);
        assert_eq!(only_code.removed.total, 6);
    }

    #[test]
    fn test_locs_diff_add_assign() {
        let mut a = LocsDiff {
            added: Locs {
                code: 5,
                total: 5,
                ..Locs::default()
            },
            removed: Locs {
                code: 2,
                total: 2,
                ..Locs::default()
            },
        };
        let b = LocsDiff {
            added: Locs {
                code: 3,
                total: 3,
                ..Locs::default()
            },
            removed: Locs {
                code: 1,
                total: 1,
                ..Locs::default()
            },
        };
        a += b;
        assert_eq!(a.added.code, 8);
        assert_eq!(a.removed.code, 3);
        assert_eq!(a.net_code(), 5);
    }

    #[test]
    fn test_file_diff_stats_filter_preserves_path_and_change_type() {
        let stats = FileDiffStats {
            language: Default::default(),
            path: PathBuf::from("src/a.rs"),
            change_type: FileChangeType::Modified,
            diff: LocsDiff {
                added: Locs {
                    code: 10,
                    tests: 5,
                    ..Locs::default()
                },
                removed: Locs::default(),
            },
        };
        let filtered = stats.filter(LineTypes::tests_only());
        assert_eq!(filtered.path, PathBuf::from("src/a.rs"));
        assert_eq!(filtered.change_type, FileChangeType::Modified);
        assert_eq!(filtered.diff.added.code, 0);
        assert_eq!(filtered.diff.added.tests, 5);
    }

    #[test]
    fn test_crate_diff_stats_new_is_empty() {
        let c = CrateDiffStats::new("foo".to_string(), PathBuf::from("/tmp/foo"));
        assert_eq!(c.name, "foo");
        assert_eq!(c.path, PathBuf::from("/tmp/foo"));
        assert_eq!(c.files.len(), 0);
        assert_eq!(c.diff.net_total(), 0);
    }

    #[test]
    fn test_crate_diff_stats_add_file_accumulates_diff() {
        let mut c = CrateDiffStats::new("foo".to_string(), PathBuf::from("/tmp/foo"));
        c.add_file(FileDiffStats {
            language: Default::default(),
            path: PathBuf::from("a.rs"),
            change_type: FileChangeType::Added,
            diff: LocsDiff {
                added: Locs {
                    code: 10,
                    total: 10,
                    ..Locs::default()
                },
                removed: Locs::default(),
            },
        });
        c.add_file(FileDiffStats {
            language: Default::default(),
            path: PathBuf::from("b.rs"),
            change_type: FileChangeType::Modified,
            diff: LocsDiff {
                added: Locs {
                    code: 5,
                    total: 5,
                    ..Locs::default()
                },
                removed: Locs {
                    code: 2,
                    total: 2,
                    ..Locs::default()
                },
            },
        });
        assert_eq!(c.files.len(), 2);
        assert_eq!(c.diff.added.code, 15);
        assert_eq!(c.diff.removed.code, 2);
        assert_eq!(c.diff.net_code(), 13);
    }

    #[test]
    fn test_crate_diff_stats_filter_recurses_into_files() {
        let mut c = CrateDiffStats::new("foo".to_string(), PathBuf::from("/tmp/foo"));
        c.add_file(FileDiffStats {
            language: Default::default(),
            path: PathBuf::from("a.rs"),
            change_type: FileChangeType::Added,
            diff: LocsDiff {
                added: Locs {
                    code: 10,
                    docs: 4,
                    total: 14,
                    ..Locs::default()
                },
                removed: Locs::default(),
            },
        });
        let filtered = c.filter(LineTypes::code_only());
        assert_eq!(filtered.files.len(), 1);
        assert_eq!(filtered.files[0].diff.added.code, 10);
        assert_eq!(filtered.files[0].diff.added.docs, 0);
        assert_eq!(filtered.diff.added.docs, 0);
    }

    #[test]
    fn test_diff_result_filter_recurses_and_preserves_metadata() {
        let result = DiffResult {
            root: PathBuf::from("/r"),
            from_commit: "a".to_string(),
            to_commit: "b".to_string(),
            total: LocsDiff {
                added: Locs {
                    code: 10,
                    docs: 4,
                    total: 14,
                    ..Locs::default()
                },
                removed: Locs::default(),
            },
            file_count: 1,
            crates: vec![CrateDiffStats::new(
                "foo".to_string(),
                PathBuf::from("/r/foo"),
            )],
            files: vec![FileDiffStats {
                language: Default::default(),
                path: PathBuf::from("a.rs"),
                change_type: FileChangeType::Added,
                diff: LocsDiff {
                    added: Locs {
                        code: 10,
                        docs: 4,
                        total: 14,
                        ..Locs::default()
                    },
                    removed: Locs::default(),
                },
            }],
            commits: vec![CommitDiffStats {
                files: Vec::new(),
                hash: "0123abcd".to_string(),
                subject: "add docs".to_string(),
                diff: LocsDiff {
                    added: Locs {
                        code: 10,
                        docs: 4,
                        total: 14,
                        ..Locs::default()
                    },
                    removed: Locs::default(),
                },
            }],
            non_rust_added: 7,
            non_rust_removed: 3,
            unmatched_globs: Vec::new(),
            warnings: Vec::new(),
        };
        let filtered = result.filter(LineTypes::code_only());
        // Metadata preserved
        assert_eq!(filtered.root, PathBuf::from("/r"));
        assert_eq!(filtered.from_commit, "a");
        assert_eq!(filtered.to_commit, "b");
        assert_eq!(filtered.non_rust_added, 7);
        assert_eq!(filtered.non_rust_removed, 3);
        // Filter applied recursively
        assert_eq!(filtered.total.added.code, 10);
        assert_eq!(filtered.total.added.docs, 0);
        assert_eq!(filtered.files[0].diff.added.docs, 0);
        assert_eq!(filtered.crates.len(), 1);
        // Commit records filter like every other breakdown, keeping identity.
        assert_eq!(filtered.commits[0].hash, "0123abcd");
        assert_eq!(filtered.commits[0].subject, "add docs");
        assert_eq!(filtered.commits[0].diff.added.code, 10);
        assert_eq!(filtered.commits[0].diff.added.docs, 0);
    }

    #[test]
    fn test_diff_options_default_matches_new() {
        let a = DiffOptions::default();
        let b = DiffOptions::new();
        assert_eq!(a.crate_filter, b.crate_filter);
        assert_eq!(a.aggregation, b.aggregation);
        assert_eq!(a.line_types, b.line_types);
    }

    #[test]
    fn test_diff_options_line_types_setter() {
        let opts = DiffOptions::new().line_types(LineTypes::everything());
        assert!(opts.line_types.code);
        assert!(opts.line_types.tests);
        assert!(opts.line_types.examples);
        assert!(opts.line_types.blanks);
    }

    #[test]
    fn test_diff_options_filter_setter() {
        let cfg = FilterConfig::new();
        let _opts = DiffOptions::new().filter(cfg);
        // Just exercising the builder; FilterConfig has no PartialEq.
    }

    #[test]
    fn commit_subject_takes_the_first_paragraph_and_normalizes_line_breaks() {
        // One-line subject, body ignored.
        assert_eq!(commit_subject("Add feature\n\nBody text.\n"), "Add feature");
        // A wrapped title (no blank line yet) folds onto one line, like %s.
        assert_eq!(
            commit_subject("Add a very\nlong feature\n\nBody.\n"),
            "Add a very long feature"
        );
        // CRLF line breaks normalize the same way.
        assert_eq!(
            commit_subject("Add\r\nfeature\r\n\r\nBody\r\n"),
            "Add feature"
        );
        // Leading blank lines are skipped, not treated as an empty subject.
        assert_eq!(commit_subject("\n\nLate subject\n"), "Late subject");
    }

    #[test]
    fn commit_subject_falls_back_for_missing_subjects() {
        assert_eq!(commit_subject(""), "(no subject)");
        assert_eq!(commit_subject("\n\n \n"), "(no subject)");
    }

    #[test]
    fn commit_subject_keeps_markup_lookalikes_verbatim() {
        // Escaping is the renderer's job; the library records plain data.
        assert_eq!(commit_subject("[bold] not markup\n"), "[bold] not markup");
    }

    #[test]
    fn test_diff_workdir_clean_tree_returns_zero_diff() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();
        assert_eq!(result.from_commit, "HEAD");
        assert_eq!(result.to_commit, "working tree");
        assert_eq!(result.total.net_total(), 0);
        assert_eq!(result.non_rust_added, 0);
        assert_eq!(result.non_rust_removed, 0);
    }

    #[test]
    fn test_diff_workdir_staged_label() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        let result = diff_workdir(dir.path(), WorkdirDiffMode::Staged, DiffOptions::new()).unwrap();
        assert_eq!(result.from_commit, "HEAD");
        assert_eq!(result.to_commit, "index");
    }

    #[test]
    fn test_diff_workdir_all_modified_rs_file() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        // Add a new line of code in the working tree (uncommitted, unstaged).
        std::fs::write(
            dir.path().join("a.rs"),
            "fn a() {}\nfn b() { println!(\"hi\"); }\n",
        )
        .unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();
        // Should see code added but not removed.
        assert!(
            result.total.added.code > 0,
            "expected code lines added, got {:?}",
            result.total
        );
        assert_eq!(result.total.removed.code, 0);
    }

    #[test]
    fn test_diff_workdir_all_deleted_rs_file() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\nfn b() {}\n")]);
        std::fs::remove_file(dir.path().join("a.rs")).unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();
        // Should see code removed but not added.
        assert!(
            result.total.removed.code > 0,
            "expected code lines removed, got {:?}",
            result.total
        );
        assert_eq!(result.total.added.code, 0);
    }

    #[test]
    fn test_diff_workdir_staged_added_rs_file() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(dir.path().join("b.rs"), "fn b() { let x = 1; }\n").unwrap();
        git_add(dir.path(), "b.rs");
        let result = diff_workdir(dir.path(), WorkdirDiffMode::Staged, DiffOptions::new()).unwrap();
        assert!(result.total.added.code > 0);
        assert_eq!(result.total.removed.code, 0);
    }

    #[test]
    fn test_diff_workdir_staged_modified_rs_file() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        git_add(dir.path(), "a.rs");
        let result = diff_workdir(dir.path(), WorkdirDiffMode::Staged, DiffOptions::new()).unwrap();
        assert!(result.total.added.code > 0);
    }

    #[test]
    fn test_diff_workdir_staged_deleted_rs_file() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\nfn b() {}\n")]);
        // Stage the deletion (git rm).
        run_git(dir.path(), &["rm", "--quiet", "a.rs"]);
        let result = diff_workdir(dir.path(), WorkdirDiffMode::Staged, DiffOptions::new()).unwrap();
        assert!(result.total.removed.code > 0);
        assert_eq!(result.total.added.code, 0);
    }

    #[test]
    fn test_diff_workdir_all_modified_python_file() {
        let dir = workdir_repo(&[("app.py", "print('old')\n")]);
        std::fs::write(
            dir.path().join("app.py"),
            "# comment\nprint('old')\nprint('new')\nprint('again')\n",
        )
        .unwrap();
        let result = diff_workdir(
            dir.path(),
            WorkdirDiffMode::All,
            python_options().line_types(LineTypes::everything()),
        )
        .unwrap();

        assert_eq!(result.non_rust_added, 0);
        assert_eq!(result.non_rust_removed, 0);
        assert_eq!(result.total.added.comments, 1);
        assert_eq!(result.total.added.code, 2);
    }

    #[test]
    fn test_diff_workdir_all_modified_python_replacement_counts_both_sides() {
        let dir = workdir_repo(&[("app.py", "print('old')\n")]);
        std::fs::write(dir.path().join("app.py"), "print('new')\n").unwrap();
        let result = diff_workdir(
            dir.path(),
            WorkdirDiffMode::All,
            python_options().line_types(LineTypes::everything()),
        )
        .unwrap();

        assert_eq!(result.total.added.code, 1);
        assert_eq!(result.total.removed.code, 1);
        assert_eq!(result.total.net_code(), 0);
    }

    #[test]
    fn test_diff_workdir_all_modified_python_file_with_same_file_tests() {
        let dir = workdir_repo(&[("app.py", "def build():\n    return 1\n")]);
        std::fs::write(
            dir.path().join("app.py"),
            "def build():\n    return 1\n\n\ndef test_build():\n    assert build() == 1\n",
        )
        .unwrap();
        let result = diff_workdir(
            dir.path(),
            WorkdirDiffMode::All,
            python_options().line_types(LineTypes::everything()),
        )
        .unwrap();

        assert_eq!(result.non_rust_added, 0);
        assert_eq!(result.non_rust_removed, 0);
        assert_eq!(result.total.added.blanks, 2);
        assert_eq!(result.total.added.tests, 2);
        assert_eq!(result.total.added.code, 0);
    }

    #[test]
    fn test_diff_workdir_staged_added_python_test_file() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::create_dir_all(dir.path().join("tests")).unwrap();
        std::fs::write(
            dir.path().join("tests/test_app.py"),
            "def test_app():\n    assert True\n",
        )
        .unwrap();
        git_add(dir.path(), "tests/test_app.py");
        let result = diff_workdir(dir.path(), WorkdirDiffMode::Staged, python_options()).unwrap();

        assert_eq!(result.non_rust_added, 0);
        assert_eq!(result.non_rust_removed, 0);
        assert_eq!(result.total.added.tests, 2);
        assert_eq!(result.total.added.code, 0);
    }

    #[test]
    fn test_diff_workdir_all_modified_typescript_file() {
        let dir = workdir_repo(&[("app.ts", "export const oldValue: number = 1;\n")]);
        std::fs::write(
            dir.path().join("app.ts"),
            "/** public value */\nexport const oldValue: number = 1;\nexport const newValue = 2;\n",
        )
        .unwrap();
        let result = diff_workdir(
            dir.path(),
            WorkdirDiffMode::All,
            language_options(crate::data::LanguageName::TypeScript)
                .line_types(LineTypes::everything()),
        )
        .unwrap();

        assert_eq!(result.non_rust_added, 0);
        assert_eq!(result.non_rust_removed, 0);
        assert_eq!(result.total.added.docs, 1);
        assert_eq!(result.total.added.code, 1);
    }

    #[test]
    fn test_diff_workdir_typescript_change_is_skipped_by_default_language_selection() {
        let dir = workdir_repo(&[("app.ts", "export const value = 1;\n")]);
        std::fs::write(
            dir.path().join("app.ts"),
            "export const value = 1;\nexport const next = 2;\n",
        )
        .unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();

        assert_eq!(result.total.net_total(), 0);
    }

    #[test]
    fn test_diff_workdir_python_change_is_skipped_by_default_language_selection() {
        let dir = workdir_repo(&[("app.py", "print('old')\n")]);
        std::fs::write(dir.path().join("app.py"), "print('old')\nprint('new')\n").unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();

        assert_eq!(result.total.net_total(), 0);
        assert_eq!(result.non_rust_added, 1);
        assert_eq!(result.non_rust_removed, 0);
    }

    #[test]
    fn test_diff_workdir_all_non_rust_modified() {
        let dir = workdir_repo(&[("README.md", "old\nlines\n")]);
        std::fs::write(dir.path().join("README.md"), "old\nlines\nnew\nlines\n").unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();
        // Two new lines added, zero removed (saturating_sub clamps at zero).
        assert_eq!(result.non_rust_added, 2);
        assert_eq!(result.non_rust_removed, 0);
        // Skipped changes never count as code.
        assert_eq!(result.total.net_total(), 0);
    }

    #[test]
    fn test_diff_workdir_all_non_rust_deleted() {
        let dir = workdir_repo(&[("README.md", "line one\nline two\nline three\n")]);
        std::fs::remove_file(dir.path().join("README.md")).unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();
        // `count_lines()` is `content.lines().count()` and the input is
        // fully controlled (three lines, trailing newline), so this is
        // deterministic — assert exact to catch off-by-ones the way the
        // other `non_rust_*` assertions in this module do.
        assert_eq!(result.non_rust_added, 0);
        assert_eq!(result.non_rust_removed, 3);
    }

    #[test]
    fn test_diff_workdir_staged_non_rust_added() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(dir.path().join("notes.txt"), "alpha\nbeta\ngamma\n").unwrap();
        git_add(dir.path(), "notes.txt");
        let result = diff_workdir(dir.path(), WorkdirDiffMode::Staged, DiffOptions::new()).unwrap();
        assert_eq!(result.non_rust_added, 3);
        assert_eq!(result.non_rust_removed, 0);
    }

    #[test]
    fn test_diff_workdir_staged_non_rust_deleted() {
        let dir = workdir_repo(&[("notes.txt", "one\ntwo\nthree\n")]);
        run_git(dir.path(), &["rm", "--quiet", "notes.txt"]);
        let result = diff_workdir(dir.path(), WorkdirDiffMode::Staged, DiffOptions::new()).unwrap();
        assert_eq!(result.non_rust_added, 0);
        assert_eq!(result.non_rust_removed, 3);
    }

    #[test]
    fn test_diff_workdir_all_by_file_aggregation_populates_files() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        let opts = DiffOptions::new().aggregation(Aggregation::ByFile);
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, opts).unwrap();
        assert!(
            !result.files.is_empty(),
            "expected per-file breakdown, got none"
        );
        assert_eq!(result.files[0].path, PathBuf::from("a.rs"));
    }

    #[test]
    fn test_diff_workdir_total_aggregation_omits_files() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();
        assert!(result.files.is_empty());
        assert!(result.crates.is_empty());
    }

    #[test]
    fn test_diff_workdir_crate_filter_requires_resolvable_membership() {
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        // An unresolved selector must not silently erase the result.
        let opts = DiffOptions::new().crates(vec!["does-not-exist".to_string()]);
        let error = diff_workdir(dir.path(), WorkdirDiffMode::All, opts).unwrap_err();
        assert!(
            error.to_string().contains("cannot resolve crate selection"),
            "{error}"
        );
    }

    #[test]
    fn test_diff_workdir_non_git_path_errors() {
        let dir = tempfile::Builder::new()
            .prefix("pisct_loc-not-a-repo-")
            .tempdir()
            .unwrap();
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, DiffOptions::new());
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("git") || err.contains("Git"),
            "expected git-related error, got: {}",
            err
        );
    }

    #[test]
    fn test_diff_workdir_respects_line_type_filter() {
        // Add a doc comment in the working tree; with code_only() the doc
        // addition should be zeroed in the returned totals.
        let dir = workdir_repo(&[("a.rs", "fn a() {}\n")]);
        std::fs::write(
            dir.path().join("a.rs"),
            "/// doc line\nfn a() {}\nfn b() {}\n",
        )
        .unwrap();
        let opts = DiffOptions::new().line_types(LineTypes::code_only());
        let result = diff_workdir(dir.path(), WorkdirDiffMode::All, opts).unwrap();
        assert_eq!(result.total.added.docs, 0);
        assert!(result.total.added.code > 0);
    }
}
