# pisct-core

`pisct-core` is the domain authority for portable PISCT planning and lifecycle
state. It combines compiled rules from `pisct-state-machine`, authoritative
facts and immutable documents from `pisct-db`, and passive repository evidence
from `pisct-git`.

The crate owns canonical P/I/S/C/T planning, reviewed candidate confirmation,
role attempts, findings, lifecycle eligibility, closure, and repository-basis
reconciliation. Derived facts are rebuilt in memory and are never persisted as
a second authority.

It does not execute agents, commands, tests, Git mutations, generation,
publication, process cleanup, MCP transport, dashboards, or leader election.
Those effects remain the responsibility of an application host.
