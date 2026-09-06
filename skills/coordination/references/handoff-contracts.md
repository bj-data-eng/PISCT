# Cross-Repository Transfer Evidence

Use when the caller authorizes more than one repository or a durable transfer to
another owner. Do not create a transfer artifact for an ordinary same-agent task.
The recipient validates mutable facts against its current repository; placement
inside a parent workspace grants no write authority elsewhere.

Provide a self-contained directive without duplicating entire plans or source
trees. Use the caller's existing authorized artifact and identity, not an invented
handoff registry. Include only the applicable evidence below.

| Transfer | Required information |
| --- | --- |
| Work directive | Objective; exact source and owning repositories/revisions; permitted write/read scope; relevant requirements; acceptance; checks; non-goals; commit/publication authority; stop condition. |
| Source candidate | Exact immutable reviewed commit; named repository/remote/branch; publication/readback and fetchability when required; covered requirements; reviews and unresolved findings; verification and source/configuration basis; compatibility effects and receiving-owner work. |
| Integration promotion | Exact source candidates and integration commit; owned pointer/adapter/generated changes; composition/failure checks; required reviews; authorized publication/readback; unrelated state preserved. |
| Blocker | Owning repository and target; observed state; exact failed precondition and evidence; preserved work/residue; authority or evidence needed for the smallest resolving action. |

Use full Git object IDs where source identity matters, exact artifact revisions
and named checks. Resolve physical paths only when the recipient can use them.
Do not transmit credentials, secrets, transient unresolvable paths, unbounded
logs, or copied source trees. Summaries do not replace original review evidence.

Git owns source provenance. The caller's selected planning authority owns work
status; the transfer is evidence, not a second lifecycle ledger. Required reviews,
checks, and publication are those of the authorized transfer, not a new mandatory
protocol introduced by its formatting. Advice creates no implementation scope.

Validate contradictions and stale bases before work. A source owner never edits
another owner's pins, adapters, generated output, or implementation by inference.
For an established integration repository, candidates must be published/read back
and fetchable at their exact reviewed identity before promotion. Never substitute
a newer descendant merely because it is available. Missing ownership, invalid
candidate provenance, or an unresolved required check/review blocks acceptance;
routine timing and preferences do not create additional gates.
