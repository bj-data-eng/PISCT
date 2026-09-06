# Plane Publication And Cycle Cleanup

Load for a ready cycle/project publication or cycle cleanup action. For external
landing, publication, exact remote readback, and uncertain Git outcomes, read
`../../coordination/references/publication.md` directly. The plane does not execute
those operations. A ready prompt grants no publication authority.

Require current accepted task and containing-boundary reviews and their exact
source evidence. Run the applicable landing checks or establish valid reuse for
the candidate, selected planning, command, and toolchain/configuration. Changes
to source or conflict resolution require all invalidated checks and reviews.

After the authorized candidate is published and remote readback proves it is
fetchable, answer the exact `cycle_publication` or `project_publication` prompt.
These contracts require unchanged accepted source; any necessary landing change
must first follow the current planning/repository and review paths. A fresh epoch
is not permission to attest stale evidence. A receipt records the answer, not
independent remote verification.

An uncertain external operation requires inspecting exact local/remote state
before another mutation. Plane `retry_original_unchanged` repeats only the
original plane request, never a push, merge, or other external effect.

## Cycle Cleanup

After successful cycle publication and remote readback, account for coordinator-
and role-owned processes and await their cleanup. Resolve each affected Rust
repository/workspace authority root from current evidence, run applicable
`cargo clean` there through `$pisct:process`, and retain the result. For non-Rust
work, use an equivalent cleanup only when repository policy defines one;
otherwise record process closure and Cargo inapplicability.

Only complete cleanup permits `yes` for `cycle_cleanup`. Failure preserves the
published result but blocks handoff and the next transition. Resolve or retry
only the exact authorized cleanup; never rewrite published history. Cleanup is
not correctness evidence. Remove only proven-owned unneeded resources with no
unique work; unknown ownership is a blocker, not a kill/delete target.
