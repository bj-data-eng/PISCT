# Ledger Use During Coordination

The coordinator may create or use ledgers as needed for durable issues,
observations, and other typed records within the task. Reuse a suitable ledger
and honor user-specified tracking constraints. Rows record evidence and
disposition; they do not authorize work or establish review acceptance.

## Select And Read

Use `$pisct:process` for CLI preflight and direct-versus-supervised invocation.
Ledger operations require `pisct 0.3.x` or `pisct 0.4.x`.
Use family and leaf help for the selected executable's exact input formats.

Select the workspace by name. Inspect `pisct workspace list` and
`pisct --workspace NAME ledger status` before choosing or creating a ledger.
Preserve any database rejected as an unsupported storage format; use fresh
storage instead of overwriting it.

Before changing an existing ledger, read its definition and affected rows:

```sh
pisct --workspace NAME ledger definition L01
pisct --workspace NAME ledger table L01
pisct --workspace NAME ledger row L01/D01/V01
```

Follow returned pagination cursors to inspect the needed rows. `--continuation`
reads JSON from a file: save only the returned `next` object (`value.next` in
`--json` output) unchanged, without the enclosing response or a `next` wrapper.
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

## Record And Update

Use the selected ledger's existing schema and choices. Check for an existing
issue before adding a duplicate. Record a concrete observation, relevant source
or reproduction evidence, and its disposition in the available columns. When
workers are asked to report issues, have them return enough evidence for the
coordinator to update that ledger; do not invent another tracking system.

Use `ledger create` for a new definition and `ledger apply-batch`
for atomic row or schema changes. Take the workspace revision guard from the
read, the exact `Lnn/Vnn` definition revision, and `Lnn/Dnn/Vnn` for replacements.
Cells must be sorted by unique key and match the schema. Text supports LF line
breaks; other control characters are invalid. Inspect the resulting rows after
writing. Exact older revisions remain available until purge.

For contention or an uncertain outcome, preserve the original command and input
for an unchanged retry. For stale guards, reread and reconsider the intended
change; do not silently substitute new guards. Purge requires authority for the
specific target, a `ledger purge preview`, and the observed revision for
`ledger purge confirm`. It removes semantic history, not all underlying bytes.
