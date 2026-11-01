# pisct-loc

A Rust-aware lines-of-code counter library. Unlike generic LOC tools, pisct_loc understands that Rust tests live alongside production code and correctly separates them — even in the same file.


## Line types

Every line is classified into one of six types:

- **code** — production logic lines
- **tests** — test logic lines (`#[test]`, `#[cfg(test)]`, `tests/`, whole files a parent module declares only under `cfg(test)`, and every file of a crate whose manifest declares `role = "tests"`)
- **examples** — example logic lines (`examples/`)
- **docs** — doc comments (`///`, `//!`, `/** */`, `/*! */`)
- **comments** — regular comments (`//`, `/* */`)
- **blanks** — whitespace-only lines

## Quick start

```toml
[dependencies]
pisct-loc = { path = "../pisct-loc" }
```

### Count a workspace

```rust,ignore
use pisct_loc::{count_workspace, CountOptions};

let result = count_workspace(".", CountOptions::new())?;
println!("Code: {}, Tests: {}, Docs: {}", result.total.code, result.total.tests, result.total.docs);
```

Counting a workspace also reads its Cargo module graph, because a Rust file's
own contents do not say whether it is production code. When `archive.rs`
declares `#[cfg(all(test, unix))] #[path = "archive_tests.rs"] mod tests;`,
every line of `archive_tests.rs` belongs to the test build on Unix, and pisct_loc
counts them as tests there. Project reachability uses the current host's platform
configuration: on Windows this Unix-only declaration is inactive, so a source file
that neither configuration reaches keeps its file-local classification. Cargo
test targets and the modules only they reach are test code for the same reason.

Discovery scans eligible source throughout the requested directory, including
tooling outside conventional Cargo target directories. Cargo membership supplies
grouping and classification, rather than limiting discovery. Files outside members
form the `Unassigned` crate query group; module groups use relative directory
names without a repository prefix. `--crate` selections exclude these files. Nested
members own their files, and workspace-root counts retain external members.
The library's default filter selects Rust; the `pisct loc` CLI defaults to all
available language backends and accepts `--lang` to narrow them.

The CLI displays separate language tables for counts and Git comparisons.
`CountResult::split_by_language` partitions retained file/module statistics;
`DiffResult::split_by_language` partitions classified changes, including deleted
files and per-commit churn, without rereading source. Collect counts with
`ByModule` and endpoint diffs with `ByFile` to retain the necessary detail.

A crate whose whole purpose is testing other crates — a published test
harness, a shared fixture crate, an unpublished tooling crate — compiles as an
ordinary library, so the module graph cannot tell. Such a crate declares its
role in its own manifest:

```toml
[package.metadata.rustloc]
role = "tests"
```

Analyzed files belonging to that package count their production logic as
tests. Nested workspace member packages keep their own roles. `role = "tests"` is the only value that reclassifies;
`role = "code"` is the default stated explicitly, and any other value is
ignored. Diffs read the declaration from each revision they compare, so a
commit that adds the role shows the crate's lines leaving code and entering
tests.

`count_directory` loads project classification when the requested directory
contains `Cargo.toml`; it does not search parent directories for a manifest.
`count_file` classifies the selected file using its own syntax.

### Count a single file

```rust,ignore
use pisct_loc::count_file;

let stats = count_file("src/lib.rs")?;
println!("Code: {}, Tests: {}", stats.code, stats.tests);
```

### Filter by crate or glob

```rust,ignore
use pisct_loc::{count_workspace, CountOptions, FilterConfig};

let filter = FilterConfig::new().exclude("**/generated/**")?;
let result = count_workspace(".", CountOptions::new()
    .crates(vec!["my-lib".into()])
    .filter(filter))?;
```

### Diff between commits

```rust,ignore
use pisct_loc::{diff_revspec, DiffOptions};

// Revision resolution uses gix, without Git on PATH. Accepts endpoints
// (`a..b`), merge bases (`a...b`), tags, branches, short hashes, HEAD~N.
// A single revision compares with HEAD.
let diff = diff_revspec(".", "HEAD~5..HEAD", DiffOptions::new())?;
println!("Code: +{}/-{}", diff.total.added.code, diff.total.removed.code);
```

### Working directory diff

```rust,ignore
use pisct_loc::{diff_workdir, DiffOptions, WorkdirDiffMode};

let diff = diff_workdir(".", WorkdirDiffMode::Staged, DiffOptions::new())?;
```

## Data pipeline

The library is organized into three stages:

```text
source  →  data  →  query
Find       Parse    Filter
files      & count  & sort
```

The pipeline ends at typed query data. Presentation — tables, headers, display
widths, colors, footer wording — is the caller's job: this library returns
numbers, never display-ready strings.

### Full pipeline example

```rust,ignore
use pisct_loc::{
    count_workspace, CountOptions, CountQuerySet,
    Aggregation, LineTypes, Ordering,
};

// Stages 1–2: discover and count
let result = count_workspace(".", CountOptions::new())?;

// Stage 3: query (aggregate, sort; `LineTypes` records which types the
// caller wants to *see* — it never zeroes the underlying counts)
let queryset = CountQuerySet::from_result(
    &result,
    Aggregation::ByCrate,
    LineTypes::everything(),
    Ordering::by_code(),
);

// The query set is the canonical, output-mode-independent response and the
// end of the library: serialize it, or render it however you like.
for item in &queryset.items {
    println!("{}: {} code lines", item.label, item.stats.code);
}
```

## Key types

| Type | Description |
| ------ | ------------- |
| `Locs` | Counts for a single item: `code`, `tests`, `examples`, `docs`, `comments`, `blanks`, `total` |
| `CountResult` | Result from counting: `total`, `crates`, `modules`, `files` |
| `DiffResult` | Result from diffing: `total`, `crates`, `files` (each with `LocsDiff`) |
| `LocsDiff` | Added/removed `Locs` with `net_*()` helpers |
| `CountOptions` | Builder for counting: `.crates()`, `.filter()`, `.aggregation()`, `.line_types()` |
| `DiffOptions` | Builder for diffing: same API as `CountOptions` |
| `Aggregation` | `Total`, `ByCrate`, `ByModule`, `ByFile` |
| `LineTypes` | Which columns to include: `default()`, `everything()`, `code_only()`, etc. |
| `Ordering` | Sort control: `by_code()`, `by_tests()`, `by_total()`, `by_label()` |
| `FilterConfig` | Glob-based file filtering: `.include()`, `.exclude()` |

Count and query results support typed serialization; collection options are Rust builders.

## Provenance

Copied from rustloc 0.29.0; see [UPSTREAM.md](UPSTREAM.md) for the exact source
commit and port boundaries. Presentation lives in the PISCT CLI. Cargo probes
run offline and locked without dependency resolution, build scripts, or
procedural macro execution. Classification fallback is reported explicitly.

## License

[MIT License](LICENSE)
