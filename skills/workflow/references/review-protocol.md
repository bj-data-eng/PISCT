# PISCT Review Protocol

Use this protocol for every plane-assigned planning, correctness, architectural,
or adjudication review. The focused skill owns the rubric, not transport.

## Assignment And Authority

Receive one `{workspace, attempt}` handoff and use `inspect.read` for that exact
role. Do not infer the workspace from cwd or the action from the attempt string.
The frozen assignment identifies profile, target, accepted/candidate revisions,
source bases, prerequisites, checks, and return contract. Read the current epoch,
disposition, prior outcome, and findings/resolutions before acting.
Match the frozen semantic profile, action and return contract to the focused
skill's review role. A mismatch is a blocker; do not review or switch roles.
These labels do not require installed Codex profiles.

A planning assignment includes a complete frozen candidate package. A lifecycle
assignment may refer to exact published documents, prerequisite outcomes and an
originating worker attempt; retrieve those through addressed reads as needed.
Adjudication includes the original review evidence and disputed finding.
Current documents and summaries never replace missing frozen material.

Within this agent, reuse unchanged guidance still available in context; reload
changed or missing guidance. Never cache away required frozen-evidence retrieval
or current readiness, disposition, guard and recovery reads.

Remain independent and read-only against repository source, Git and planning.
Do not coordinate, checkout another role, implement, publish, edit reports,
allocate work, answer attestations, or delegate. Use a fresh identity that did
not author, coordinate, implement or previously review this assignment. Only
exact assignment submission/return through `action` is permitted as a role
mutation.

Inspect the exact frozen scope first, then affected direct callers, providers
and public surfaces. Broaden only from a concrete violated requirement.
Whole-repository architectural scope is defined by its own rubric, never an
invented Git span. Unrelated pre-existing defects do not expand a correctness
review; report an owning-boundary issue only when it materially affects the result.

## Evidence And Findings

Resolve implementation evidence through Git: ancestry, parents, trees, changed
paths, repository identity and scope must agree. Worker summaries and projection
order are not source evidence. Required checks run externally through
`$pisct:process`, using the assigned verification tier and repository policy.
Reuse only current evidence with the same relevant source, planning, check policy
and toolchain/configuration. Do not rerun initiative suites at every review.

Applicable safety includes scope, ownership, no unauthorized acquisition,
generated-source authority, no owned unsafe, and adopted lint policy. A required
artifact class is not authorized merely because it would improve the result.
No review, test, or build authority grants permission to install, download,
update, bootstrap, vendor, or enable external software. Prove artifacts are
already present and use offline, locked, frozen, or no-fetch modes. Missing
software is a blocker. If unauthorized acquisition occurred, stop, report it,
invalidate every dependent gate, and require safe removal of that exact acquired
installation and an authorized rerun before accepting its evidence.

Use the exact typed return contract and immutable finding addresses. Each finding
needs a location, concrete evidence, violated contract, material consequence and
smallest in-scope correction. Consolidate one cause; do not cap valid findings
to hide a limit. If the bounded contract cannot hold necessary evidence, block
rather than omit it.

- `blocking`: a real violated in-scope requirement; prevents acceptance.
- `advisory`: an optional improvement without such a violation; grants no work
  authority. Do not downgrade a defect to make progress.
- `accepted`: sufficient evidence, no blocking findings.
- `changes_requested`: at least one blocking finding.
- `blocked`: evidence is insufficient to decide; not a substitute for a known
  blocking defect.

Architectural and adjudication verdicts use their focused contracts instead.
Never submit obsolete CLEAN/NOT CLEAN aliases or unmodeled priority fields.
Stop when every applicable criterion has evidence; another pass needs new
evidence, an invalidated criterion or an unresolved finding.

## Submit Or Return

Terminate and wait for every process/session you started before either outcome.
Cleanup failure is an operational blocker, not a failed assertion. Unknown
interfering processes are never kill targets.

For `submit_or_return`, submit the exact qualified role identity, observed epoch
and typed outcome through `action.submit_role`, or explicitly return it.
For `return_only`, do not submit a verdict: use `action.return_role`.
For `terminal`, inspect the existing outcome; do not act again.
An adjudication with unavailable evidence returns blocked rather than inventing
a third adjudication verdict or changing the original finding's severity.

On an unknown outcome, retry the original request unchanged. On stale context,
follow the supplied recovery read and reassess disposition; never patch an epoch
blindly. Missing tools or evidence are blockers, not permission to inspect
configuration/storage or use legacy prompt/verify operations.
