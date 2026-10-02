//! Synchronous source analysis, independent of ledger storage and the GUI.

use clap::{Args, Subcommand, ValueEnum};
use pisct_loc::{
    Aggregation, CountOptions, CountQuerySet, DiffOptions, DiffQuerySet, Field, FilterConfig,
    LanguageName, LanguageSelection, LineTypes, LocError, Locs, LocsDiff, Op, OrderBy,
    OrderDirection, Ordering, Predicate, ReportQuerySet, WorkdirDiffMode,
};
use serde::Serialize;
use std::{io::Write, path::PathBuf, process::ExitCode};

#[derive(Debug, Args)]
#[command(
    after_help = "All language backends are enabled by default; --lang narrows the selection. Counts discover eligible source throughout the requested tree. Cargo membership groups files; files outside members appear under Repository. --crate restricts counts to selected members. Cargo probes are offline, locked, and read-only: no build scripts, compilation, or procedural macro execution. Git comparisons use gix and do not require Git on PATH. Include/exclude globs are relative to the reported root. JSON retains complete statistics; --types selects text columns. Filters and --top reduce result rows without changing totals. For bounded analysis, use pisct run --timeout-seconds 900 -- pisct loc ...\nExit: 0 successful report (including warned classification fallback), 2 invalid invocation, 1 operational/output failure."
)]
pub(super) struct Command {
    /// Workspace, member, directory, or source file; defaults to the current directory.
    path: Option<PathBuf>,
    #[command(flatten)]
    report: Options,
    #[command(subcommand)]
    operation: Option<Operation>,
}

#[derive(Debug, Subcommand)]
enum Operation {
    /// Compare HEAD with the working tree, index, or selected revisions.
    #[command(
        after_help = "With no revisions: HEAD -> working tree (or HEAD -> index with --staged). One revision: REV -> HEAD. Two revisions: FROM -> TO. A..B compares endpoints; A...B compares their merge base with B. --group commit measures accumulated first-parent churn in date/topological history order, not the endpoint difference."
    )]
    Diff {
        from: Option<String>,
        to: Option<String>,
        /// Select a Git repository; defaults to the current directory.
        #[arg(long)]
        path: Option<PathBuf>,
        /// Compare HEAD with the index; cannot be combined with revisions.
        #[arg(long, conflicts_with_all = ["from", "to"])]
        staged: bool,
    },
    /// Compare one commit with its first parent; root commits use an empty tree.
    Commit {
        rev: String,
        /// Select a Git repository; defaults to the current directory.
        #[arg(long)]
        path: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, Args)]
struct Options {
    /// Group rows (commit is available only for revision diffs).
    #[arg(long, global = true, value_enum)]
    group: Option<Group>,
    /// Comma-separated language backends: rust, python, typescript, generic, all.
    #[arg(long, global = true, default_value = "all", value_parser = parse_languages)]
    lang: LanguageSelection,
    /// Select a Cargo workspace member; repeat for multiple members.
    #[arg(long = "crate", global = true)]
    crates: Vec<String>,
    /// Include a root-relative source glob; repeat to include alternatives.
    #[arg(long, global = true)]
    include: Vec<String>,
    /// Exclude a root-relative source glob; repeat to exclude alternatives.
    #[arg(long, global = true)]
    exclude: Vec<String>,
    /// Comma-separated text columns; collection and JSON always retain all counts.
    #[arg(long, global = true, default_value = "code,tests,examples,docs,comments,blanks,total", value_parser = parse_types)]
    types: LineTypes,
    /// label or a count field, optionally :asc or :desc; default label:asc.
    #[arg(long, global = true, value_parser = parse_ordering)]
    sort: Option<Ordering>,
    /// Limit result rows after sorting and filtering; totals remain complete.
    #[arg(long, global = true)]
    top: Option<usize>,
    /// AND-combined numeric comparisons, for example code>=100 or tests<-5.
    #[arg(long, global = true, value_parser = parse_predicate)]
    filter: Vec<Predicate>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Group {
    Crate,
    Module,
    File,
    Total,
    Commit,
}

impl Group {
    fn aggregation(self) -> Aggregation {
        match self {
            Self::Crate => Aggregation::ByCrate,
            Self::Module => Aggregation::ByModule,
            Self::File => Aggregation::ByFile,
            Self::Total => Aggregation::Total,
            Self::Commit => Aggregation::ByCommit,
        }
    }
}

fn parse_languages(value: &str) -> Result<LanguageSelection, String> {
    let mut languages = Vec::new();
    for name in value.split(',') {
        if name == "all" {
            languages.extend_from_slice(pisct_loc::available_languages());
        } else {
            languages.push(match name {
                "rust" => LanguageName::Rust,
                "python" => LanguageName::Python,
                "typescript" => LanguageName::TypeScript,
                "generic" => LanguageName::Generic,
                _ => {
                    return Err(format!(
                        "unknown language '{name}'; use rust, python, typescript, generic, or all"
                    ));
                }
            });
        }
    }
    Ok(LanguageSelection::new(&languages))
}

fn parse_types(value: &str) -> Result<LineTypes, String> {
    let mut types = LineTypes::none();
    for field in value.split(',') {
        match field {
            "code" => types.code = true,
            "tests" => types.tests = true,
            "examples" => types.examples = true,
            "docs" => types.docs = true,
            "comments" => types.comments = true,
            "blanks" => types.blanks = true,
            "total" => types.total = true,
            _ => {
                return Err(format!(
                    "unknown line type '{field}'; use code, tests, examples, docs, comments, blanks, or total"
                ));
            }
        }
    }
    Ok(types)
}

fn parse_ordering(value: &str) -> Result<Ordering, String> {
    let (field, direction) = value.split_once(':').unwrap_or((value, "asc"));
    let by = match field {
        "label" => OrderBy::Label,
        "code" => OrderBy::Code,
        "tests" => OrderBy::Tests,
        "examples" => OrderBy::Examples,
        "docs" => OrderBy::Docs,
        "comments" => OrderBy::Comments,
        "blanks" => OrderBy::Blanks,
        "total" => OrderBy::Total,
        _ => return Err(format!("unknown sort field '{field}'")),
    };
    let direction = match direction {
        "asc" => OrderDirection::Ascending,
        "desc" => OrderDirection::Descending,
        _ => return Err("sort direction must be asc or desc".into()),
    };
    Ok(Ordering { by, direction })
}

fn parse_predicate(value: &str) -> Result<Predicate, String> {
    for (operator, op) in [
        (">=", Op::Gte),
        ("<=", Op::Lte),
        ("==", Op::Eq),
        ("!=", Op::Ne),
        (">", Op::Gt),
        ("<", Op::Lt),
    ] {
        if let Some((name, threshold)) = value.split_once(operator) {
            let field = *Field::all()
                .iter()
                .find(|field| field.name() == name)
                .ok_or_else(|| format!("unknown filter field '{name}'"))?;
            let threshold: i128 = threshold
                .parse()
                .map_err(|_| "filter threshold must be an integer".to_string())?;
            return Ok(Predicate::new(field, op, threshold));
        }
    }
    Err("filter must contain >, >=, ==, !=, <, or <=, for example code>=100".into())
}

#[derive(Serialize)]
struct Report<T, M> {
    schema_version: u32,
    operation: &'static str,
    root: PathBuf,
    languages: Vec<String>,
    filter_applied: bool,
    ordering: Option<Ordering>,
    #[serde(flatten)]
    query: ReportQuerySet<T, M>,
}

enum Collected {
    Count(Report<Locs, pisct_loc::CountReportMetadata>),
    Diff(Report<LocsDiff, pisct_loc::DiffReportMetadata>),
}

#[derive(Debug)]
struct Failure {
    exit: u8,
    message: String,
}

impl From<LocError> for Failure {
    fn from(error: LocError) -> Self {
        let exit = if matches!(
            error,
            LocError::InvalidGlob { .. }
                | LocError::UnknownCrate(_)
                | LocError::UnsupportedSourceFile(_)
                | LocError::FilteredSourceFile(_)
        ) {
            2
        } else {
            1
        };
        Self {
            exit,
            message: error.to_string(),
        }
    }
}

fn invalid(message: impl Into<String>) -> Failure {
    Failure {
        exit: 2,
        message: message.into(),
    }
}
fn selected_path(path: Option<&PathBuf>) -> Result<PathBuf, Failure> {
    path.cloned()
        .map_or_else(std::env::current_dir, Ok)
        .and_then(std::fs::canonicalize)
        .map_err(|error| Failure {
            exit: 1,
            message: format!("cannot resolve analysis path: {error}"),
        })
}

fn collect(command: &Command) -> Result<Collected, Failure> {
    let options = &command.report;
    if command.path.is_some() && command.operation.is_some() {
        return Err(invalid(
            "use --path with loc diff or loc commit, not the count PATH argument",
        ));
    }
    let mut filter = FilterConfig::new().languages(options.lang.clone());
    for glob in &options.include {
        filter = filter.include(glob)?;
    }
    for glob in &options.exclude {
        filter = filter.exclude(glob)?;
    }
    let languages = pisct_loc::available_languages()
        .iter()
        .filter(|&&language| options.lang.contains(language))
        .map(|language| language.name().to_owned())
        .collect();
    match &command.operation {
        None => {
            if matches!(options.group, Some(Group::Commit)) {
                return Err(invalid("--group commit requires loc diff with revisions"));
            }
            let path = selected_path(command.path.as_ref())?;
            let aggregation = options
                .group
                .map(Group::aggregation)
                .unwrap_or(Aggregation::ByCrate);
            let count_options = CountOptions::new()
                .crates(options.crates.clone())
                .filter(filter)
                .aggregation(aggregation)
                .line_types(LineTypes::everything());
            let result =
                if path.is_file() && path.file_name().is_none_or(|name| name != "Cargo.toml") {
                    if !options.crates.is_empty() {
                        return Err(invalid(
                            "--crate requires resolvable Cargo workspace membership",
                        ));
                    }
                    let root = path.parent().unwrap_or(&path).to_path_buf();
                    let stats = pisct_loc::count_file_with_filter(
                        &path,
                        &count_options.file_filter.clone().relative_to(&root),
                    )?;
                    let files = vec![pisct_loc::FileStats::new(path.clone(), stats)];
                    pisct_loc::CountResult {
                        root,
                        file_count: 1,
                        total: stats,
                        files,
                        modules: vec![pisct_loc::ModuleStats {
                            name: path
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                            stats,
                            files: vec![path],
                        }],
                        ..Default::default()
                    }
                } else {
                    match pisct_loc::count_workspace(&path, count_options.clone()) {
                        Ok(result) => result,
                        Err(LocError::CargoTomlNotFound(_)) => {
                            if !options.crates.is_empty() {
                                return Err(invalid(
                                    "--crate requires resolvable Cargo workspace membership",
                                ));
                            }
                            pisct_loc::count_directory_with_options(&path, count_options)?
                        }
                        Err(error) => return Err(error.into()),
                    }
                };
            let aggregation = if options.group.is_none() && result.crates.is_empty() {
                Aggregation::Total
            } else {
                aggregation
            };
            let ordering = options.sort.unwrap_or_default();
            let mut query =
                CountQuerySet::from_result(&result, aggregation, options.types, ordering)
                    .filter(&options.filter);
            if let Some(top) = options.top {
                query = query.top(top);
            }
            Ok(Collected::Count(Report {
                schema_version: 1,
                operation: "count",
                root: result.root,
                languages,
                filter_applied: !options.filter.is_empty(),
                ordering: Some(ordering),
                query,
            }))
        }
        operation => {
            let (path, group_commit) = match operation {
                Some(Operation::Diff {
                    path, from, staged, ..
                }) => {
                    let history = matches!(options.group, Some(Group::Commit));
                    if history && (from.is_none() || *staged) {
                        return Err(invalid("--group commit requires a revision diff"));
                    }
                    (selected_path(path.as_ref())?, history)
                }
                Some(Operation::Commit { path, .. }) => {
                    if matches!(options.group, Some(Group::Commit)) {
                        return Err(invalid(
                            "--group commit is only available for revision diffs",
                        ));
                    }
                    (selected_path(path.as_ref())?, false)
                }
                None => unreachable!(),
            };
            let aggregation = options
                .group
                .map(Group::aggregation)
                .unwrap_or(Aggregation::ByCrate);
            let diff_options = DiffOptions::new()
                .crates(options.crates.clone())
                .filter(filter)
                .aggregation(aggregation)
                .line_types(LineTypes::everything());
            let (result, kind) = match operation {
                Some(Operation::Diff {
                    from, to, staged, ..
                }) => {
                    if let Some(from) = from {
                        if to.is_some() && from.contains("..") {
                            return Err(invalid("a revision range cannot be combined with TO"));
                        }
                        let revision = to
                            .as_ref()
                            .map_or_else(|| from.clone(), |to| format!("{from}..{to}"));
                        let result = if group_commit {
                            pisct_loc::diff_by_commit(&path, &revision, diff_options)?
                        } else {
                            pisct_loc::diff_revspec(&path, &revision, diff_options)?
                        };
                        (result, if group_commit { "history" } else { "diff" })
                    } else {
                        (
                            pisct_loc::diff_workdir(
                                &path,
                                if *staged {
                                    WorkdirDiffMode::Staged
                                } else {
                                    WorkdirDiffMode::All
                                },
                                diff_options,
                            )?,
                            "diff",
                        )
                    }
                }
                Some(Operation::Commit { rev, .. }) => {
                    (pisct_loc::diff_commit(&path, rev, diff_options)?, "commit")
                }
                None => unreachable!(),
            };
            let aggregation = if options.group.is_none() && result.crates.is_empty() {
                Aggregation::Total
            } else {
                aggregation
            };
            let ordering = options
                .sort
                .or_else(|| (!group_commit).then(Ordering::default));
            let mut query =
                DiffQuerySet::from_result(&result, aggregation, options.types, ordering)
                    .filter(&options.filter);
            if let Some(top) = options.top {
                query = query.top(top);
            }
            Ok(Collected::Diff(Report {
                schema_version: 1,
                operation: kind,
                root: result.root,
                languages,
                filter_applied: !options.filter.is_empty(),
                ordering,
                query,
            }))
        }
    }
}

pub(super) fn execute(command: &Command, json: bool) -> ExitCode {
    let result = collect(command).and_then(|report| {
        let output = if json {
            let mut stdout = std::io::stdout().lock();
            match &report {
                Collected::Count(report) => serde_json::to_writer_pretty(&mut stdout, report),
                Collected::Diff(report) => serde_json::to_writer_pretty(&mut stdout, report),
            }
            .map_err(std::io::Error::other)
            .and_then(|()| writeln!(stdout))
            .and_then(|()| stdout.flush())
        } else {
            write_text(
                &report,
                &mut std::io::stdout().lock(),
                &mut std::io::stderr().lock(),
            )
        };
        output.map_err(|error| Failure {
            exit: 1,
            message: format!("cannot write LOC output: {error}"),
        })
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            if json {
                let _ = serde_json::to_writer(
                    std::io::stderr().lock(),
                    &serde_json::json!({ "error": "loc_failed", "message": failure.message }),
                );
                let _ = writeln!(std::io::stderr().lock());
            } else {
                let _ = writeln!(std::io::stderr().lock(), "pisct loc: {}", failure.message);
            }
            ExitCode::from(failure.exit)
        }
    }
}

fn value(stats: &Locs, field: Field) -> u64 {
    match field {
        Field::Code => stats.code,
        Field::Tests => stats.tests,
        Field::Examples => stats.examples,
        Field::Docs => stats.docs,
        Field::Comments => stats.comments,
        Field::Blanks => stats.blanks,
        Field::Total => stats.total,
    }
}
fn displayed(types: LineTypes) -> Vec<Field> {
    Field::all()
        .iter()
        .copied()
        .filter(|field| match field {
            Field::Code => types.code,
            Field::Tests => types.tests,
            Field::Examples => types.examples,
            Field::Docs => types.docs,
            Field::Comments => types.comments,
            Field::Blanks => types.blanks,
            Field::Total => types.total,
        })
        .collect()
}

fn write_table(rows: Vec<Vec<String>>, stdout: &mut impl Write) -> std::io::Result<()> {
    let mut widths = vec![0; rows.first().map_or(0, Vec::len)];
    for row in &rows {
        for (cell, width) in row.iter().zip(&mut widths) {
            *width = (*width).max(cell.chars().count());
        }
    }
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i > 0 {
                write!(stdout, "  ")?;
            }
            let padding = " ".repeat(widths[i] - cell.chars().count());
            if i == 0 {
                write!(stdout, "{cell}{padding}")?;
            } else {
                write!(stdout, "{padding}{cell}")?;
            }
        }
        writeln!(stdout)?;
    }
    Ok(())
}

fn write_text(
    report: &Collected,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> std::io::Result<()> {
    match report {
        Collected::Count(report) => {
            writeln!(stdout, "Source counts: {}", report.root.display())?;
            let fields = displayed(report.query.line_types);
            let mut rows = vec![
                std::iter::once("Label".to_owned())
                    .chain(fields.iter().map(|f| f.name().to_owned()))
                    .collect(),
            ];
            rows.extend(report.query.items.iter().map(|item| {
                std::iter::once(item.label.escape_default().to_string())
                    .chain(fields.iter().map(|&f| value(&item.stats, f).to_string()))
                    .collect()
            }));
            rows.push(
                std::iter::once("Total".to_owned())
                    .chain(
                        fields
                            .iter()
                            .map(|&f| value(&report.query.total, f).to_string()),
                    )
                    .collect(),
            );
            write_table(rows, stdout)?;
            write_footer(&report.query, report.filter_applied, stdout, stderr)?;
        }
        Collected::Diff(report) => {
            writeln!(
                stdout,
                "Source {}: {}",
                report.operation,
                report.root.display()
            )?;
            writeln!(
                stdout,
                "{} -> {}",
                report.query.metadata.from_commit.escape_default(),
                report.query.metadata.to_commit.escape_default()
            )?;
            if report.operation == "history" {
                writeln!(stdout, "Totals measure accumulated first-parent churn.")?;
            }
            let fields = displayed(report.query.line_types);
            let mut rows = vec![
                std::iter::once("Label".to_owned())
                    .chain(fields.iter().flat_map(|f| {
                        [
                            format!("{}+", f.name()),
                            format!("{}-", f.name()),
                            format!("{} net", f.name()),
                        ]
                    }))
                    .collect(),
            ];
            let cells = |stats: &LocsDiff| {
                fields
                    .iter()
                    .flat_map(|&f| {
                        let added = value(&stats.added, f);
                        let removed = value(&stats.removed, f);
                        [
                            added.to_string(),
                            removed.to_string(),
                            format!("{:+}", i128::from(added) - i128::from(removed)),
                        ]
                    })
                    .collect::<Vec<_>>()
            };
            rows.extend(report.query.items.iter().map(|item| {
                std::iter::once(item.label.escape_default().to_string())
                    .chain(cells(&item.stats))
                    .collect()
            }));
            rows.push(
                std::iter::once("Total".to_owned())
                    .chain(cells(&report.query.total))
                    .collect(),
            );
            write_table(rows, stdout)?;
            write_footer(&report.query, report.filter_applied, stdout, stderr)?;
            if report.query.metadata.non_rust_added != 0
                || report.query.metadata.non_rust_removed != 0
            {
                writeln!(
                    stdout,
                    "Unselected-language lines: +{} / -{}",
                    report.query.metadata.non_rust_added, report.query.metadata.non_rust_removed
                )?;
            }
        }
    }
    stdout.flush()?;
    stderr.flush()
}

fn write_footer<T, M>(
    query: &ReportQuerySet<T, M>,
    filtered: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> std::io::Result<()> {
    if query.aggregation == Aggregation::Total {
        writeln!(stdout, "{} files", query.file_count)?;
    } else {
        writeln!(
            stdout,
            "{} files; {} of {} result rows{}{}",
            query.file_count,
            query.items.len(),
            query.total_items,
            if filtered { "; filtered" } else { "" },
            if query.top_applied { "; limited" } else { "" }
        )?;
    }
    for warning in &query.warnings {
        writeln!(stderr, "warning [{}]: {}", warning.code, warning.message)?;
    }
    for glob in &query.unmatched_globs {
        writeln!(
            stderr,
            "warning [unmatched_glob]: {}",
            glob.escape_default()
        )?;
    }
    Ok(())
}
