# PISCT CLI

`pisct` 0.2 is the short-lived application entry point for local planning,
assignments, ledgers, repository observations and generated documents. It also
retains process supervision, commit-message validation and paired installation.
There is no MCP transport, leader election or background coordination service.

The CLI owns syntax, focused input files and terminal presentation. `pisct-host`
owns workspace registration and direct application composition; core and ledger
retain planning/lifecycle/storage invariants. Commands do not independently
calculate readiness, refresh stale guards or grant implementation authority.

## Discover and address work

```sh
pisct --help
pisct workspace --help
pisct plan create --help
pisct workspace list
pisct --workspace demo workspace create
pisct --workspace demo plan create P01 --title 'Improve parser'
pisct --workspace demo status P01 --source draft
pisct --workspace demo read document P01 --draft
```

Read `workspace list` before changing registrations. Omit `--revision` only for
an absent registry; otherwise use its exact returned revision. Every
workspace-scoped operation requires `--workspace NAME`; cwd never selects it.
Names such as `demo` are portable logical names, not display titles or paths.

Registry selection is `--registry /absolute/registry.db`, then absolute
`PISCT_REGISTRY`, then the application's user-data default. One registry maps
names to independently opened workspace databases. An absent directory read
creates no files. A missing registered database is unavailable, never permission
to initialize a replacement. Relocation changes registration only; unregistration
preserves database files. Concurrent commands can return explicit contention.

| Family | Purpose |
| --- | --- |
| `workspace` | Create, register, list, inspect, relocate, unregister |
| `status` | Selected planning status, children, actions, owners, relationships |
| `read` | Exact documents, candidates, W/R assignments/evidence, ledger data, repositories |
| `plan` | Incremental drafting, review/confirmation, basis, findings, archive, generation |
| `action` | Checkout, exact role submission/return, Boolean attestation |
| `ledger` | Typed table creation, status and atomic batches |
| `repository` | Passive preview to a file, then separate confirmation |
| `purge` | Preview and explicitly erase a planning or ledger subtree |
| `dashboard` | Launch the validated native sibling in an independent session |

Use family and leaf `--help` for flags, choices, examples, focused file formats
and related reads. Ordinary identifiers/edges use arguments; Markdown bodies
and genuinely structured material use bounded regular files. Explicit `-`
supplies one file through stdin. Inputs reject invalid UTF-8, oversized data,
unknown fields and repeated stdin consumers. They are not full internal command
envelopes or a generic query gateway.

Default output is concise text. `--json` returns typed owner projections and
compact mutation acknowledgements; exact reads return complete evidence.
Returned `commands` are argument vectors, with observed identities/guards, not
reservations. Multiple eligible choices remain coordinator decisions. Navigation
pages default to 32 entries, at most 128; save a returned continuation unchanged
and pass it to the same scoped read. Exact document/row/assignment reads retain
their domain bounds rather than being silently truncated to a navigation page.

## Planning and recovery

Manual P/I/S/C/T codes may contain gaps. A draft can be incomplete across
invocations; publication checks full consistency and freezes a candidate.
Review acceptance records evidence. `plan preview-candidate` and explicit
`plan confirm-candidate` are separate from review submission.

```sh
pisct --workspace demo read role P01/V01/R01
pisct --workspace demo action submit P01/V01/R01 --epoch 4 --outcome review.json
pisct --workspace demo plan preview-candidate P01 --candidate 1
```

The example review file is:

```json
{"kind":"review","value":{"verdict":"accepted","findings":[]}}
```

Use the actual role/epoch and return contract from the read, not these illustrative
numbers. A role handoff needs only workspace plus exact W/R address. Terminal or
return-only disposition prevents new work; `read role-evidence` retrieves the
original complete submitted evidence without substituting today's Git state.
Workers submit focused verification, reviewers submit typed verdict/findings,
and core derives applicable Git spans through its passive observer.

An attestation offers a question, centrally mapped skill guidance and exact
submission identity. `no` records nothing. `yes` performs only the declared
passive Git observation and records **attested**, not independently verified,
completion. No command invokes a skill, runs checks, pushes Git or cleans a
target repository on the caller's behalf.

Retries are fresh, noninteractive invocations with original arguments and
unchanged files. A failed write may be proven uncommitted, stale or uncertain;
never replace its epoch, return a live owner or confirm planning automatically.

| Coordination exit | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Operational failure |
| 2 | Invalid invocation or input |
| 3 | Domain rejection or stale authority |
| 4 | Retryable contention; retry the original request |
| 5 | Uncertain outcome; reconcile through the unchanged request/history |

Purge previews expose exact impact and workspace-wide live owners. Confirmation
erases the authorized subtree's semantic history, not Git or immutable orphan
bytes. Codes become reusable at V01. Only the immediately repeated unchanged
purge can recover a lost acknowledgement; later mutation makes that retry stale.

## Repositories and generation

Repository names identify explicitly attached roots within a workspace. Preview
is a passive read saved in a bounded file; confirmation in a later invocation
reobserves source and validates that file, current guards and live owners. The
file grants no authority and is not a persisted reservation.

```sh
pisct --workspace demo repository preview source --root /absolute/repo --output preview.json
pisct --workspace demo repository confirm --preview preview.json
pisct --workspace demo read repository source
pisct --workspace demo plan generate P01 --epoch 8 --repository source --attachment-revision 1
```

Generation captures accepted planning and writes only
`plans/<workspace>/Pnn.md` beneath the selected attached root. It deliberately
overwrites local edits to this generator-owned file; identical bytes are a no-op.
It commits nothing and does not mutate planning, source authority or lifecycle.
The result identifies the captured revisions. Later planning changes do not
invalidate that export; the caller may explicitly regenerate. Unsafe path
redirection and hard-linked destinations are rejected.

`pisct dashboard` and direct `pisct-dashboard` use the same registry selection.
The launcher requires the validated compatible sibling next to its executable;
it never searches caches or downloads a companion. Compatibility uses one bounded
launcher-protocol revision rather than either component's display version. The
command returns after the child validates its registry and creates an independent
session; window rendering happens afterward. Direct `pisct-dashboard` invocation
remains foreground. The dashboard reads workspace snapshots directly and remains
read-only.

## Engineering utilities and installation

```sh
pisct run --timeout-seconds 900 -- cargo test --offline --locked -p package
pisct commit validate --file message.txt
pisct self install
pisct self uninstall
```

Help, version, supervision and commit validation do not open coordination
databases. `pisct-process` owns cleanup, native arguments, signals, parent loss
and child status. `pisct-commit` owns pure grammar; validation reads bounded UTF-8
without creating commits or establishing semantic truth. Their existing exit
statuses remain independent of coordination statuses. Process hygiene is not a
sandbox against deliberate process-group escapes, SIGKILL or kernel-stuck work.

The private installer copies the complete bundled pair directly to
`~/.local/bin/pisct` and `~/.local/bin/pisct-dashboard`. A stable lock and bounded
ownership journal live beneath `${XDG_STATE_HOME:-~/.local/state}/pisct`.
Existing single-CLI ownership records remain recognizable. Unknown, modified,
linked or externally replaced files are preserved as collisions.

Both sources are validated and staged before publication. Each replacement is
atomic, but two renames are **not pair-atomic**; interrupted partial publication
is recovered through exact owned identities on an unchanged retry. Identical
bytes are a no-op. The trusted session-start hook manages the pair; installation
does not grant trust, edit shell profiles or download software. Missing/shadowed
PATH entries produce actionable notices.

Uninstall removes only managed executables and ownership metadata, preserving
databases and the tiny stable lock. Disable/remove the plugin first to prevent
a future trusted hook from reinstalling it. Running commands are not interrupted
by replacing/removing their pathname. These safeguards cover cooperating
installers and detected external replacements, not hostile same-user races.

## Validation boundaries

Raw CLI acceptance tests use handwritten JSON and returned commands/guards,
without domain constructors as an oracle. Installer tests retain the actual CLI
but serialize heavyweight debug fixtures: application linkage made the
unoptimized executable about 117 MiB. Debug fixture deadlines account for that
measured resource cost; they do not establish the shipped 10-second hook's
performance. The explicit concurrent-hook case preserves bounded contention and
unchanged recovery. Optimized package smoke tests own release latency evidence.

MacOS/Linux utilities are supported; native claims require platform execution.
All PISCT-owned Rust forbids unsafe code. Historical utility validation is in
[VALIDATION.md](VALIDATION.md); it is not a claim that old artifact sizes or
utility-only topology describe this 0.2 application.
