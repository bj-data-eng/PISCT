# Architecture And Boundaries

## One Authority Per Concern

Core combines compiled rules, immutable storage, and passive Git evidence.
Ledger owns typed tables over the same database. Runtime elects one local owner
and routes authenticated followers; MCP owns typed protocol transport. The host
composes these owners. The dashboard uses host reads, never direct SQL or copied
readiness rules.

Stored facts and immutable documents are authoritative. Readiness, blockers,
closure, and presentation are derived, not separately persisted authorities.

## Planning Is Not Implementation

Coordinators choose P/I/S/C/T identities and edit drafts. Publication freezes a
candidate; reviewer acceptance supplies evidence, and separate confirmation
selects it. Exact W/R identities constrain roles. Scoped guards and immutable
packages stop late callers silently changing what was reviewed. Ledger rows
organize observations, not implementation authority.

Skills perform authorized repository work externally. The plane observes Git and
records Boolean attestations; it does not claim to have executed tests, published,
or cleaned processes. `plan.generate` writes one deterministic document, not
arbitrary effects.

## Local Ownership And Presentation

One process owns each database/runtime authority. Followers do not promote
themselves after leader loss; a later process can become a replacement. Discovery
handles changing loopback endpoints. Dashboard disconnection retains a visibly
stale view and reconnects through fresh reads.

Standalone coordination needs no plane. Explicit plane coordination uses the
plane-protocols adapter to add assignment mechanics to independent engineering
skills. Custom Codex role profiles are unnecessary.

## Distribution Is Separate From State

A release bundles prebuilt executables and skills. An installer registers a local
catalog through Codex; a separately trusted startup hook installs the CLI on PATH.
Neither update rebuilds dependencies or silently resets planning. The database
lives outside the plugin and cache.

The legacy application and database family are retired without migration.
Historical code remains in Git, not an alternate runtime. The initial release is
an Apple Silicon developer package. Signing/notarization, other-platform native
validation, automatic updates, and cloud synchronization are not supplied.
