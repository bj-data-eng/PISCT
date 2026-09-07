Example: pisct --workspace demo action submit P01/V01/R01 --epoch 4 --outcome outcome.json
Read that exact role first; use its epoch, disposition, return contract and frozen evidence. Workspace and attempt occur only in command arguments.

Planning/task/holistic review:
{"kind":"review","value":{"verdict":"accepted","findings":[]}}
Other verdicts: changes_requested, blocked. Changes requested require blocking findings. Each finding is:
{"number":1,"kind":"correctness","severity":"blocking","subject":"P01/V01","text":"Concrete defect, consequence, evidence and requested correction."}
Kinds: scope, correctness, safety, verification, architecture, planning, process. Severity: advisory or blocking. Number and subject must belong to the exact reviewed authority; findings are canonical and unique.

Worker:
{"kind":"implementation","value":{"status":"blocked","verification":null}}
A completed worker requires verification={"profile":"task","basis":BASIS,"identity":"external focused RED/GREEN identity"}. For assignment.evidence.kind="lifecycle", replace BASIS with the complete, unchanged assignment.evidence.value.basis object from the role read, not an invented or refreshed basis. Core derives applicable Git spans; the input does not contain repository_spans.

Architectural review:
{"kind":"architectural_review","value":{"verdict":"clean","findings":[]}}
Other verdicts: report, report_with_escalations, blocked. Each finding is {"change_kind":"consolidation","finding":FINDING}; decomposition is the other direction. FINDING has the shape above. Severity, not direction, controls blocking.

Adjudication:
{"kind":"adjudication","value":{"finding":{"review":"P01/V01/R01","number":1},"verdict":"uphold"}}
The alternative is dismiss. Read the exact adjudication assignment; it freezes the original finding/evidence.

These are focused files, not command envelopes. '-' reads stdin once. Related reads: read role ATTEMPT; read role-evidence ATTEMPT. Use action return for return-only work. Never substitute a new epoch in a failed original request.
