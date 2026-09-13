# Ledger Use During Coordination

The coordinator may create or use ledgers as needed for durable issues,
observations, completion tracking, and other typed records within the task.
Reuse a suitable ledger and honor user-specified tracking constraints. Rows record
evidence and disposition; they do not authorize work or establish review acceptance.

## Select And Read

Use `$pisct:process` for CLI preflight and direct-versus-supervised invocation.
Use family and leaf help for the selected executable's exact input formats.

Select the workspace by name. Inspect `pisct workspace list` and
`pisct --workspace NAME ledger status` before choosing or creating a ledger.
Preserve any database rejected as an unsupported storage format; use fresh
storage instead of overwriting it.

Before changing an existing ledger, read its definition and affected rows:

```sh
pisct --workspace NAME ledger definition L01
pisct --workspace NAME ledger table L01
pisct --workspace NAME ledger row L01/R01/V01
```

Ordinary ledger output is concise text. Use `--json` when consuming structured
results, including exact field values and pagination cursors. JSON uses `row`,
`rows`, and `row_revisions` names. Row addresses use `Lnn/Rnn/Vnn` for exact
revisions; old `D` row addresses remain accepted as input without rewriting
stored references or history.

Follow returned pagination cursors to inspect the needed rows. `--continuation`
reads JSON from a file: request `--json` and save only `value.next` unchanged,
without the enclosing response or a `next` wrapper.
For example, in workspace `demo` and ledger `L01`:

```sh
pisct --workspace demo --json ledger table L01 --limit 32
# If next is an object, save that object as next.json before continuing.
pisct --workspace demo --json ledger table L01 --limit 32 --continuation next.json
```

Repeat with each page's new `next` object; stop when `next` is `null`. The same
procedure applies to directory pagination with `ledger status` and no ledger
argument, using that directory response's cursor. A stale cursor requires a
fresh read.

Use table filters and selected columns when only part of the ledger is needed.
For a ledger with these keys and choices:

```sh
pisct --workspace demo --json ledger table L01 --filter state=open --columns title,state,evidence
```

Filters match typed values across the ledger before pagination. The selection's
continuation retains its filters and columns. Progress counts still describe
the whole ledger. Use leaf help for combining filters and resuming a selection.

## Lightweight Completion Tracking

When completion tracking helps, a row can describe one independently completable
outcome. For example, these are illustrative contents, not required columns:

| Detail | Example |
| --- | --- |
| Outcome | Reject an empty configuration name. |
| Completion condition | The command rejects an empty name with the documented input error. |
| Current state and evidence | In progress: the focused rejection check passes; verification through the command remains. |

Add a group, owner, source, or related-record reference only when it helps the
task. Fit these details to the selected ledger's schema.
Grouping or linking rows does not make one row's completion prove another's.

## Record And Update

Use the selected ledger's existing schema and choices. Check for an existing
issue before adding a duplicate. Record a concrete observation, relevant source
or reproduction evidence, and its disposition in the available columns. When
workers are asked to report issues, have them return enough evidence for the
coordinator to update that ledger; do not invent another tracking system.

Keep current rows focused on present evidence and remaining action. When those
change, replace obsolete narrative; immutable revisions retain the earlier
account until purge. Reference shared verification or review evidence from the
relevant rows instead of copying the same narrative into each one.

Use `ledger update` for selected fields of one row, retaining its exact revision
and the observed workspace guard. Repeat `--set KEY=VALUE` as needed; `--unset KEY`
removes an optional cell. Unmentioned cells remain unchanged. For example, after
reading row `L01/R01/V01` at workspace revision `3` in a ledger with these choices:

```sh
pisct --workspace demo ledger update L01/R01/V01 --revision 3 --set state=verified --set 'evidence=Focused checks passed'
```

Use `ledger create` for a new definition and `ledger apply-batch`
for atomic multi-row or schema changes. Take the workspace revision guard from the
read, the exact `Lnn/Vnn` definition revision, and `Lnn/Rnn/Vnn` for replacements.
Cells must be sorted by unique key and match the schema. Text supports LF line
breaks; other control characters are invalid. Inspect the resulting rows after
writing. Exact older revisions remain available until purge.

For contention or an uncertain outcome, preserve the original command and input
for an unchanged retry. For stale guards, reread and reconsider the intended
change; do not silently substitute new guards. Purge requires authority for the
specific target, a `ledger purge preview`, and the observed revision for
`ledger purge confirm`. It removes semantic history, not all underlying bytes.
