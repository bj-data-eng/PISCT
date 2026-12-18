# Suggested Labels

Labels are the user's choice. Present this list as a starting point, grouped as
below, and create only the labels the user accepts. It is the scheme two
repositories using this convention share. Leave existing labels unchanged,
including the GitHub defaults (`bug`, `documentation`, `duplicate`,
`enhancement`, `help wanted`, `invalid`, `question`, `wontfix`); point out that
`wontfix` overlaps `not-planned` when both would exist.

## Review And Scope

| Label | Colour | Description |
| --- | --- | --- |
| `review-clean` | `0e8a16` | Required review accepted as clean for the issue's scope. |
| `not-planned` | `cfd3d7` | Considered explicitly and excluded from the supported product scope. |

## Priority

At most one per issue.

| Label | Colour | Description |
| --- | --- | --- |
| `P0` | `b60205` | Scheduling priority P0 (highest). |
| `P1` | `d93f0b` | Scheduling priority P1. |
| `P2` | `fbca04` | Scheduling priority P2. |
| `P3` | `c5def5` | Scheduling priority P3 (lowest). |

## Kind

| Label | Colour | Description |
| --- | --- | --- |
| `requirement` | `1d76db` | A product or engineering requirement to specify, implement or verify. |
| `source question` | `d4c5f9` | A standards, provenance or source interpretation question awaiting resolution. |

## Ownership

For a repository of several packages: exactly one per issue once the owner is
known.

| Label | Colour | Description |
| --- | --- | --- |
| `crate-owned` | `5319e7` | Changes owned by a single crate, including its direct integrations. |
| `cross-crate` | `abc3d0` | Changes requiring coordinated work across multiple crate boundaries. |
| `root-owned` | `5319e7` | Changes owned by workspace wiring, shared root tooling or the root package. |

Use "package" for "crate" outside a Rust workspace.

## Components

One label per package, named exactly as its manifest names it, colour `b60205`,
with a one-line description of what the package is responsible for. Tag an
issue with every package that has work in scope. Offer the labels for the
packages that exist now; the guide can authorize creating a label for each new
package as it is added.
