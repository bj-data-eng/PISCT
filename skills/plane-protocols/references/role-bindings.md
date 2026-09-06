# Plane Role Bindings

This is the sole owner of plane profile-to-discipline bindings and launch policy.
Both plane entry points read it directly, not through each other. These labels
are semantic contracts, not installed Codex custom profiles.

| Frozen profile | Action | Discipline | Model |
| --- | --- | --- | --- |
| `pisct-worker` | `task_implementation` | `$pisct:worker` | `gpt-5.6-sol` |
| `pisct-planning-reviewer` | `planning_review` | `$pisct:planning-review` | `gpt-5.6-terra` |
| `pisct-task-reviewer` | `task_review` | `$pisct:task-review` | `gpt-5.6-terra` |
| `pisct-holistic-reviewer` | `cycle_review`, `initiative_review`, `project_review` | `$pisct:holistic-review` | `gpt-5.6-terra` |
| `pisct-architectural-reviewer` | `architectural_review` | `$pisct:architectural-review` | `gpt-5.6-terra` |
| `pisct-adjudicator` | `adjudication` | `$pisct:adjudication` | `gpt-5.6-terra` |

Launch every assignment with `agent_type: "default"`, a unique `task_name`,
`fork_turns: "none"`, the bound `model`, and `reasoning_effort: "high"`. Independent
reviews use a fresh agent uninvolved in authorship, coordination, implementation,
or prior review of that assignment. Only `$pisct:architectural-review` permits
bounded evidence helpers; the assignment and verdict remain with its reviewer.
Missing required
models, effort, tools, or skills are blockers; do not substitute or install.

The handoff is only `$pisct:plane-protocols` and `{workspace, attempt}`. Load only
the row's discipline after assignment validation and permission to execute.
