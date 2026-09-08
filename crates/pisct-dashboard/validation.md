# Dashboard validation

Focused dashboard tests use isolated registry and ledger fixtures. They cover
workspace directory selection, ledger table pages, exact definition and row
revisions, LF multiline text, stale continuation rejection, refresh generation
protection, query-only errors, and owned reader shutdown.

Native smoke uses the packaged Apple Silicon dashboard against an explicit
fixture registry. It verifies prompt launcher return, selected-registry reading,
survival after launcher exit, visible ledger usability, and clean close. A
successful launcher acknowledgement is process readiness, not rendered-window
readiness.
