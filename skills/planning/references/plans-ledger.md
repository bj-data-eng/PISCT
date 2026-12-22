# Plans Ledger Storage

Load this reference only when the task selects a Plans ledger for plan storage.
It does not require a ledger for other planning destinations.

Use [ledger guidance](../../coordination/references/ledger.md) for CLI discovery,
workspace selection, schemas, revision guards, and atomic writes. Inspect the
selected executable's help before relying on a command. Run
`pisct markdown validate --path PATH --json` directly on the owned draft file,
with `--base DIR` naming the folder from which its relative links resolve when
the draft is not in that folder itself; validation requires the command to be present
and return a valid result.

## Select The Ledger

Use an ordinary ledger titled **Plans** in the user-selected workspace. Inspect
the workspace's ledger directory, following pagination, and candidate definitions
before creating anything. Reuse a compatible Plans ledger. Resolve ambiguous
duplicates or incompatible definitions with the user rather than silently
creating another. Reserve no ledger number and assume no registry path or
workspace name. Create the ledger on first use with these required fields:

| Key | Type | Contents |
| --- | --- | --- |
| `title` | Text | Short plan title. |
| `status` | Choice | `proposed`, `accepted`, `completed`, `withdrawn`. |
| `body` | Text | Complete Markdown document. |

A reusable schema must accept all four status choices and these text fields,
with no extra required fields whose values are unresolved. Preserve additional
existing fields and choices. Inspect existing rows before adding a new plan;
revisions of a plan replace its own row, not a duplicate plan record.

## Store A Complete Candidate

1. Finish the temporary Markdown document and validate it. Correct reported
   content errors in that file and validate again. A missing validator, rejected
   document, or incomplete validation prevents saving the new body. Validation
   checks Markdown content, not engineering completeness or the encoded row's
   storage size.
2. Read the current definition, workspace revision guard, and exact current row
   revision when replacing a plan. Preserve unrelated row fields.
3. Read the validated file as UTF-8 without newline translation and serialize its
   contents into the `body` cell using a structured JSON encoder. Keep the exact
   Markdown bytes, including LF line breaks and the final newline; exclude
   app-specific plan wrapper tags. Do not interpolate Markdown into shell command
   text or hand-escape it into JSON. If the file changes after validation,
   revalidate before saving.
4. Use the existing ledger create/apply-batch commands with their observed guards
   and sorted typed cells. Save a new candidate or a revision requiring a new
   acceptance decision as `proposed`. Routine in-scope revisions preserve the
   existing disposition. Replace obsolete body sections, keeping one row identity
   across revisions.
5. Read back the returned exact row revision with `--json` and compare its decoded
   UTF-8 body to the validated file byte for byte. Report the exact workspace/ledger/row/
   revision address only after verification. Keep the draft if readback fails.

On a stale guard, reread and reconcile the intended change with the latest row;
do not replace the guard mechanically or overwrite another writer's changes.
On an uncertain result, inspect current rows and history before retrying so a
successful write is not duplicated. Retain the input and unsaved draft until the
outcome is resolved. Do not purge plan history as cleanup.

## Record Disposition

Record `accepted` only under the task's acceptance authority; a clean review
alone does not establish acceptance.
Coordination may record `completed` from actual completion evidence or
`withdrawn` from user direction. Use guarded field updates that preserve the
body and other cells, then read back the result. These values describe the plan;
they do not authorize work or enforce transitions. Immutable revisions retain
earlier proposals and dispositions.
