# P03/I02/S01/C01/T01 Generic Namespace And Tool Help

## 01. Objective

Remove permanent project-code naming and make every MCP operation
self-describing from one finalized typed registration.

## 02. Work

- Rename source layout, Rust types, schema objects, runtime identifiers,
  database path, MCP identity, UI labels, documentation, skills, profiles, and
  non-fixture tests to coordination-owned names.
- Preserve project codes only as canonical hierarchy data and fixtures.
- Use a fresh generic schema with no migration or alias machinery.
- Add a typed exhaustive operation-name model and registry parity check.
- Add context-free `tool_help` with compact and complete typed modes.
- Add pure `<operation> --help` development CLI output from the same finalized
  router without opening Turso or the dashboard.
- Reject operation names as executable CLI commands.

## 03. Acceptance

1. The source tree has no project-named implementation module or non-fixture
   filename.
2. Public Rust exports and runtime configuration use generic names only.
3. The fresh schema contains no project-code table, trigger, identity, or error
   namespace.
4. Every declared operation exists exactly once in the finalized router.
5. Complete help equals the finalized typed descriptor.
6. Compact help exposes nested tagged parameters without raw schema inspection.
7. CLI help is pure and strict.
8. Existing genuine project packets regenerate under generic renderer framing.

## 04. Evidence

Use exact inventory, public-export, schema, generated-manifest, help parity,
strict CLI, and full compilation tests.
