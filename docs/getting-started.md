# Getting started

This guide creates a workspace named `demo`, defines a **Notes** ledger with
title and state fields, and stores one row. By the end, you can read the row from
the CLI and find it in the dashboard.

You need the Apple Silicon macOS or x64 Windows distribution with `pisct` on PATH. If it is not
installed, follow [Install a package](how-to.md#install-a-package) first. From an
extracted release, you can instead use `./bin/pisct` wherever this guide says
`pisct`; on Windows PowerShell use `.\bin\pisct.exe`. The same executable provides both the CLI and the dashboard.

Choose an unused workspace name. The examples assume `demo` does not exist and
that no one else changes its ledger while you follow the guide. Workspace names
are explicit: running a command inside a repository does not select one.

## Create a workspace

First inspect the registry, which is the directory of registered workspaces:

```sh
pisct workspace list
```

If it reports `Registry revision: absent`, create the workspace without a guard:

```sh
pisct --workspace demo workspace create
```

If a registry already exists, add `--revision N` to that command, replacing `N`
with the registry revision from the list. Do not use an old revision or reuse an
existing workspace name. Creation reports the new registry revision and the
database path for `demo`.

A registry guard protects workspace administration. Ledger commands use a
different guard belonging to the selected workspace. Read its initial value:

```sh
pisct --workspace demo ledger status
```

For a new workspace, the result is:

```text
Workspace: demo
Guard: 0
No ledgers.
```

Creation initializes fresh storage. Retired database formats are rejected rather
than migrated; keep those databases as archives instead of using their paths here.

## Define the first ledger

Save this column array as `schema.json` in your working directory:

```json
[
  {"key":"title","label":"Title","column_type":{"kind":"text"},"required":true},
  {"key":"state","label":"State","column_type":{"kind":"choice","options":["open","closed"]},"required":true}
]
```

The keys identify cells in writes and filters. Labels and column order control
presentation. Both fields are required; `state` accepts only `open` or `closed`.

Create the ledger using the workspace guard you just read:

```sh
pisct --workspace demo ledger create --revision 0 --title Notes --schema schema.json
```

The new ledger is `L01`, its first schema revision is `V01`, and the write
advances the workspace guard:

```text
Created ledger L01/V01
Workspace: demo
Guard: 1
```

## Store a row

Save the following as `batch.json`. Cells in a row are ordered by key, so `state`
comes before `title` even though the table displays Title first:

```json
{
  "definition": null,
  "mutations": [
    {
      "op": "create",
      "row": [
        {"key":"state","value":{"kind":"choice","value":"open"}},
        {"key":"title","value":{"kind":"text","value":"Write the first guide"}}
      ]
    }
  ]
}
```

`definition: null` keeps the schema unchanged. The mutation creates a row whose
typed values match that schema. Apply it to the exact schema revision using the
guard returned by ledger creation:

```sh
pisct --workspace demo ledger apply-batch L01/V01 --revision 1 --batch batch.json
```

The result identifies the row and its immutable first revision:

```text
Applied batch to L01/V01 (1 rows)
Workspace: demo
Guard: 2
  L01/R01/V01
```

## Prove first success

Read the current table:

```sh
pisct --workspace demo ledger table L01
```

It reports one row titled `Write the first guide`, with state `open` and workspace
guard `2`. Table output is a compact preview. Read the exact row to get complete
values:

```sh
pisct --workspace demo ledger row L01/R01/V01
```

```text
Workspace: demo
Row L01/R01/V01
  state: open
  title: Write the first guide
```

You have stored and read a typed record. Its full address is
`demo/L01/R01/V01`; CLI commands already selecting `demo` can use the shorter
address shown above. Use `--json` when you need complete structured values.

To see the record visually, run `pisct dashboard`, select **demo → L01 Notes**,
and open the row. The viewer is read-only; changes go through the CLI. See
[Open the dashboard](how-to.md#open-the-dashboard) for exact-revision Markdown.

Continue with [Work with a named ledger](how-to.md#work-with-a-named-ledger) to
filter or update this row. If a write reports a stale guard, read the current
state and reconsider the write rather than substituting a new number blindly.
