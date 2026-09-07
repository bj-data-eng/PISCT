Example: pisct --workspace demo plan rebase-draft P01 --epoch 8 --draft 3 --accepted 2 --plan draft.json

The file contains only a draft plan, not a command envelope:
{"project":"P01","entities":[{"path":"P01","document":{"title":"Objective","sections":[{"heading":"Scope","body":"Markdown body","children":[]}]},"git_scopes":[]}],"dependencies":[],"references":[],"lineage":[]}

Entities are path-sorted. Dependencies are {"predecessor":"P01/I01/S01/C01","dependent":"P01/I01/S01/C02"}; named references are {"name":"objective","target":"P01","clause":"1"}; lineage is {"kind":"split_from","source":"P01/I01","target":"P01/I02"}. Collections remain canonical, unique and project-local. Missing targets, parent documents and other whole-plan checks are deferred to publication; rebase does not accept planning.

Read: status P01 --source draft; read document P01 --draft. Use the current epoch/draft and the exact accepted revision from status. '-' reads one UTF-8 JSON value from stdin.
