# Explanation

## A workspace is the storage boundary

PISCT keeps a small registry that maps explicit workspace names to ledger
databases. Selecting a workspace selects one store with its own data, revision
guard, and history. The current directory has no part in that selection, so an
agent can work on several repositories without silently changing its destination.

A project adds a group above workspaces in navigation. Membership belongs to
the registry; it does not move databases or rename addresses. Projects have no
separate database or empty-project record. Moving a workspace between projects
therefore preserves its ledger history and guard, while changing the registry
guard. Grouping also does not make writes across workspaces atomic.

## Typed records and revisions

A ledger defines typed columns and contains rows. Column keys identify values;
labels and ordering describe their presentation. Choice options come from the
schema, so a field such as `state` can use whatever values its author needs.
Neither that name nor its choices establish an execution lifecycle.

Definitions and rows retain immutable revisions. A current address follows the
latest record; an exact revision address identifies a fixed version. Workspace
guards detect intervening ledger writes, and exact row revisions prevent field
updates from replacing a newer row. Atomic batches allow a schema and several
rows to change together within one ledger.

These records can hold findings, inventories, or plans. An explicitly invoked
planning skill guides an external agent through investigation, clarification,
and authoring. The proposal is presented in the conversation or saved in the
task's authorized destination when requested. An ordinary Plans ledger is one
optional destination: its statuses are informational, and revisions supply
history without a special planning storage model. PISCT itself does not run
agents, track an execution lifecycle, generate project artifacts, or coordinate
delivery.

## Presentation preserves the original text

The dashboard reads ledger snapshots and leaves writes to the CLI. Compact table
and row-detail views support browsing. Opening an exact row revision provides a
full view that renders immutable Text cells as Markdown, with Source and copy
controls exposing the original text. Rendering never changes the stored value
or interprets it through today's schema.

Markdown validation checks source before storage and checks repository
documents. It catches invalid ledger text, unfinished fences, unresolved explicit
reference links, local links and anchors that do not resolve, and forms outside
its strict Markdown subset, such as raw HTML. It cannot establish engineering
completeness or decide whether a plan is sound.

## Local tools have separate owners

The ledger and database crates own records and startup admission. The host
composes workspace access, while the CLI exposes administration and utilities.
The dashboard is a library linked into the same executable. Its normal launcher
starts another instance as an independent desktop application; foreground mode
keeps that viewer attached to the terminal. Session readiness is an acknowledgement
from the child, not evidence that a window rendered.

Process supervision serves a different purpose. `pisct run` owns a finite
external command's process group and cleanup. LOC analysis can probe Cargo and
Rust tooling, so it uses that wrapper too. Ordinary PISCT commands and both
dashboard forms run directly. The wrapper manages lifetime, not permissions or
isolation from a hostile process.

Source counting has a separate library owner. `pisct loc` classifies lines using
language parsers and, for Cargo projects, module reachability. Git comparisons
read revisions and the index through `gix`; no Git executable is needed. Cargo
analysis may require the inspected repository's installed toolchain, but never
compiles its code or executes its build scripts or procedural macros. A failed
Cargo analysis produces a warning and less precise syntax-based classification.
Counts and reports do not become ledger records automatically.

## Installation keeps ownership explicit

Fresh ledger storage has its own contract. Retired product databases are left
untouched and rejected rather than automatically converted. A local tool update
does not replay historical workflows or migrate user data.

Fresh plugin installation requires manual removal of an existing PISCT
registration. An explicit update instead replaces a recognized managed
installation from a validated release. Both use the shared Rust package owner;
no Codex startup hook installs software. Ownership receipts and retained recovery
state help an interrupted operation resume without overwriting unrelated or
modified files. Ledger storage remains separate from that installation state.

For procedures, use [How-to](how-to.md). Exact guards, compatibility rules, and
installation checks are collected in [Reference](reference.md).
