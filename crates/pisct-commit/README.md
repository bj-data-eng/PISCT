# pisct-commit

`pisct-commit` owns standalone PISCT commit message syntax validation. Its library
uses only the Rust standard library and is exposed through `pisct commit validate`
by the separate `pisct-cli` package; it ships no separate executable. The package is
version `0.1.0`, uses Rust edition 2024, requires Rust 1.97, is MIT licensed, and
is not published to a registry.

The crate validates authored text without repository context. It does not read
Git state, resolve object IDs or issue references, decide whether prose is
imperative, create commits, invoke Git, or operate the coordination runtime. The
root package's validator is frozen legacy code, not another maintained validator
or compatibility target. This crate adds no adapter or root dependency.

## Library

```rust
use pisct_commit::{CommitType, validate_commit_message};

let report = validate_commit_message("fix(parser): reject empty input");
assert!(report.is_valid());
assert_eq!(report.commit_type(), Some(CommitType::Fix));
assert_eq!(report.scope(), Some("parser"));
```

`validate_commit_message(&str)` returns a `CommitMessageValidationResult`.
`validate_commit_message_bytes(&[u8])` first enforces the input byte limit, then
decodes UTF-8 and delegates to the string validator. In-limit decoding errors
return `std::str::Utf8Error`; oversized bytes produce a syntax report without
decoding. This order supports bounded readers that stop inside a multibyte
character beyond the limit.

Reports, parsed trailers, and diagnostics have private fields and immutable
getters. Only validation constructs them. Reports expose validity, the authored
subject, a parsed type and scope when available, a breaking marker, trailers,
and typed violations. Validity derives from the absence of violations. Invalid
reports can include successfully parsed fields; those fields alone do not imply
a valid message. Oversized input produces an empty subject and no parsed fields.

Each diagnostic exposes a typed code, an optional one-based line, and fixed
single-line ASCII prose. `code().as_str()` returns its snake-case identifier.
The public type, trailer-kind, and diagnostic-code enums are non-exhaustive for
future additions. There are no public result constructors, setters, request
types, serialization formats, or dependencies on MCP, schema, database, Git, or
runtime types.

## Accepted syntax

The subject has the form `type(scope)!: summary`; `!` is optional. A scope is
required and contains nonempty lowercase ASCII letter/digit segments separated
by hyphens. Types are `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`,
`ci`, `chore`, and `revert`. The summary starts with a lowercase ASCII letter and
must not end with a period. Subjects allow at most 72 Unicode scalar values.

The complete message allows at most 65,536 UTF-8 bytes, including final
newlines. LF endings are required; final LF bytes are accepted. Body text and
trailers require blank-line separation. Trailer-like lines form one contiguous
final block and use exact `Token: value` syntax with a nonempty value. Allowed
tokens are `BREAKING-CHANGE`, `Refs`, `Closes`, `Reverts`, `Co-authored-by`,
`Signed-off-by`, and `Reviewed-by`. `BREAKING CHANGE` is not an accepted alias.
Authored trailer values are preserved without trimming.

A subject `!` and exactly one `BREAKING-CHANGE` trailer must appear together.
A `revert` requires a nonempty explanatory body and exactly one `Reverts`
trailer containing a full 40- or 64-character hexadecimal object ID. Uppercase,
lowercase, and mixed-case hexadecimal digits are accepted. `Reverts` is forbidden
on other types. At most 64 diagnostics are retained in validation order.

## Command line

```text
pisct commit validate --file PATH
pisct commit --help
pisct --version
```

Package the unified executable with `checks/build-cli` and follow the
[CLI setup guide](../../docs/getting-started.md#install-the-native-cli). The commit
skill resolves the supported `pisct 0.1.x` executable from PATH and validates both
the exact proposed message and the exact Git readback for an authorized commit.
Skill use never builds, downloads, or installs tooling.

The command checks that the input is a regular file, opens it read-only,
rechecks the opened handle, and reads at most 65,537 bytes. Native filesystem
paths are accepted without requiring UTF-8 argument decoding. No stdin input is
required, so the executable works under the process wrapper's closed stdin.
The file's bytes are never rewritten or normalized.

Valid syntax writes `valid` followed by LF. Invalid syntax writes `invalid`,
then one row per diagnostic: the code, a one-based line number or `-`, and a
quoted message, separated by spaces. Every row ends with LF. For example:

```text
invalid
summary_case 1 "commit summary must begin with a lowercase ASCII letter"
```

Output never echoes submitted messages, paths, arguments, or trailer values.
Invocation, read, encoding, and output errors use fixed single-line stderr
diagnostics. Output errors are handled without panicking.

| Exit | Meaning |
| --- | --- |
| `0` | Valid syntax, help, or version |
| `1` | Invalid syntax, including an oversized message |
| `2` | Invocation, input I/O, UTF-8 decoding, or output failure |

The compact output is owned by the unified CLI; it is not the legacy
coordination transport's wire format.

## Verification

The owning tests cover subject and trailer grammar, breaking/revert contracts,
Unicode and byte boundaries, diagnostic limits and provenance, output-only
results, closed stdin, command options and statuses, nonregular/missing files,
encoding and output failures, and preservation of unrelated filesystem state.

Use the already-installed process wrapper for these scoped commands:

```text
cargo test --offline --locked -p pisct-commit -p pisct-cli
cargo clippy --offline --locked -p pisct-commit -p pisct-cli --all-targets -- -F unsafe-code -D warnings
cargo fmt --package pisct-commit -- --check
```
