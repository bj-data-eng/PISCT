# P03/I02 Generic Agent Contract

## 01. Objective

Make the coordination plane project-independent, self-describing, review-safe,
and sufficient for deterministic coordinator, worker, and reviewer decisions.

## 02. Generic Namespace

Project codes such as `P02` identify data inside the plane. They do not identify
the server, runtime, schema, protocol, Rust module, database, UI, skill, profile,
or documentation system. Replace every permanent project-code namespace with a
coordination-owned name. Genuine project paths and test fixtures remain valid
data.

Use one fresh exact schema and one generic local database path. Do not add
aliases, migration code, fallback environment variables, or duplicate public
types.

## 03. Reviewed Planning Promotion

Publishing a candidate snapshot during active execution creates a planning
review without replacing the current accepted snapshot. Existing assignments
remain bound to the accepted basis while the project is interrupted from
selecting new execution.

A returned candidate review discards the candidate and resumes the prior stage
without invalidation. Acceptance atomically promotes the candidate, compares
action-specific planning inputs, invalidates only changed work and its dependent
closure, releases affected reservations, seeds new actions, and resumes the
interrupted stage. Replay must reconstruct the same accepted and candidate
state.

## 04. Agent Observability

Expose only bounded agent-useful reads:

1. reviewer prompts and a typed Git evidence read distinguish direct commits at
   the requested path from recursive descendant aggregation;
2. coordinator status includes assignment reservations, findings, latest
   persisted required-gate evidence, accepted and candidate planning basis, and
   publication recovery state where applicable;
3. status without a project path reports non-creating caller-workspace
   registration, incarnation, cursor, and project paths;
4. bounded planning reads expose dependency edges and selected snapshot basis;
   and
5. dashboard opening accepts an optional canonical focus and reports ambiguity
   instead of selecting the first of several projects.

Compact text remains the default. Complete typed JSON is explicit.

## 05. Operation Help

The finalized RMCP router is the operation schema and annotation authority.
Expose `tool_help` for one declared operation without opening Turso or requiring
workspace metadata. Compact help must state parameters, accepted path kinds,
preconditions, effects, next action, recovery, and one minimal example. JSON
returns the complete finalized typed descriptor.

The development binary exposes the same help through
`surgeist-agent-mcp <operation> --help`. An operation name without `--help`
cannot start or invoke another runtime path.

## 06. Runtime Authority

Normal users run only the installed Codex plugin. Direct binary startup remains
development instrumentation for this crate. Only the coordinator may install or
update the plugin or request a Codex restart. Workers and reviewers return that
need as a blocker. A required restart is the final remaining action after
reviewed publication.

## 07. Scope

Change the public Rust names, source layout, schema identity and table names,
runtime environment and database names, MCP registration, request and result
models, prompt evidence, status projections, dashboard selection, docs, skills,
profiles, tests, and generated manifest metadata required by this contract.

Remove any public lifecycle operation branch that has no legal transition.
Lifecycle progression remains derived from accepted assignment outcomes.

## 08. Acceptance

1. Only genuine project data and fixtures retain project codes.
2. Fresh startup creates exactly the generic schema at the generic database
   path.
3. Candidate planning cannot invalidate execution before review acceptance.
4. Returning a candidate review preserves every prior action and Git span.
5. Accepting a candidate performs one failure-atomic selective reconciliation.
6. Task and holistic reviewers receive typed bounded Git spans at the correct
   hierarchy scope.
7. Lost verification, correction, import, purge, generation, or publication
   responses can be resolved from public non-creating reads.
8. A repository with multiple projects requires an exact dashboard focus.
9. Every registered operation is discoverable without reading source.
10. Tool inventory, schemas, descriptions, annotations, help, and CLI help
    remain mechanically consistent.
11. Skills and profiles enforce immediate review and coordinator-only
    installation and restart.
12. All owned Rust remains free of `unsafe`.
