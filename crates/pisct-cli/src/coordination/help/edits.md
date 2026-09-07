Example: pisct --workspace demo plan patch P01 --epoch 2 --draft 1 --edits edits.json

The file is a nonempty JSON array of ordered edits, not a command envelope. All edits apply atomically and advance the draft once. '-' reads stdin once. Prefer individual plan commands when only one edit is needed.

Each line below is one complete edit shape, not a sequence to apply together:
{"edit":"create_entity","value":{"path":"P01/I02","document":{"title":"Objective","sections":[]},"git_scopes":[]}}
{"edit":"replace_document","value":{"path":"P01","document":{"title":"Revised project","sections":[]}}}
{"edit":"edit_document","value":{"path":"P01","edits":[{"operation":"insert","parent":null,"position":1,"section":{"heading":"Scope","body":"Markdown","children":[]}}]}}
{"edit":"remove_subtree","value":{"root":"P01/I02"}}
{"edit":"move_subtree","value":{"source":"P01/I02","destination":"P01/I07"}}
{"edit":"set_git_scopes","value":{"path":"P01/I01/S01/C01/T01","scopes":[{"repository":"source","selector":{"exact":"src/lib.rs"}}]}}
{"edit":"add_dependency","value":{"predecessor":"P01/I01/S01/C01","dependent":"P01/I01/S01/C02"}}
{"edit":"remove_dependency","value":{"predecessor":"P01/I01/S01/C01","dependent":"P01/I01/S01/C02"}}
{"edit":"add_reference","value":{"name":"objective","target":"P01","clause":"1"}}
{"edit":"remove_reference","value":"objective"}
{"edit":"add_lineage","value":{"kind":"split_from","source":"P01/I01","target":"P01/I02"}}
{"edit":"remove_lineage","value":{"kind":"split_from","source":"P01/I01","target":"P01/I02"}}

Other entries in edit_document.edits:
{"operation":"replace_content","clause":"1","heading":"Scope","body":"Revised Markdown"}
{"operation":"remove","clause":"1.2"}
{"operation":"move","clause":"2","parent":"1","position":1}

Positions are one-based; parent=null means below the document title. Clauses refer to the document after preceding edits in the list. Every path stays in the selected project. Scopes are a nonoverlapping project-wide ownership partition, not duplicated on ancestors. Canonical identities, bounds and issued-prefix restrictions still apply during editing; complete hierarchy/reference/dependency/scope consistency is required at publication. Related: status P01 --source draft; read document P01 --draft; plan set-scopes --help; plan add-lineage --help.
